use super::{
    Context, ControllerKind, GoalKind,
    ambush::AmbushMemory,
    combat::CombatMemory,
    config::{self, Controller, Goal},
    driving::DrivingMemory,
    power::PowerMemory,
    recovery::RecoveryMemory,
    repair::RepairMemory,
    stunts::StuntMemory,
};
use crate::{digest::Digest, input::Input};
use bevy_ecs::prelude::Component;
#[derive(Clone, Debug, PartialEq, Eq)]
enum GoalState {
    Race,
    Repair(RepairMemory),
    Power,
    Combat(CombatMemory),
    Ambush(AmbushMemory),
}
#[derive(Clone, Debug, PartialEq, Eq)]
enum ControlState {
    Recover(RecoveryMemory),
    Stunts(StuntMemory),
    Drive(DrivingMemory),
}
/// Per-behavior memory, including inactive behaviors. No transient intent or perception is saved.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct AiState {
    power: PowerMemory,
    goals: Vec<GoalState>,
    controllers: Vec<ControlState>,
    goal: Option<GoalKind>,
    objective: Option<GoalKind>,
    /// Profile slot owning the cached task, including repeated combat behaviors.
    goal_owner: Option<usize>,
    controller: Option<ControllerKind>,
    active_plan: Option<super::TaskPlan>,
    plan_leg: Option<(u8, usize)>,
}
impl AiState {
    pub(crate) fn new(profile: &config::Profile) -> Self {
        Self {
            power: PowerMemory::default(),
            goals: profile
                .goals
                .iter()
                .map(|goal| match goal {
                    Goal::Race(_) => GoalState::Race,
                    Goal::Repair(_) => GoalState::Repair(RepairMemory::default()),
                    Goal::Power(_) => GoalState::Power,
                    Goal::Combat(_) => GoalState::Combat(CombatMemory::default()),
                    Goal::Ambush(_) => GoalState::Ambush(AmbushMemory::default()),
                })
                .collect(),
            controllers: profile
                .controllers
                .iter()
                .map(|controller| match controller {
                    Controller::Recover(_) => ControlState::Recover(RecoveryMemory::default()),
                    Controller::Stunts(_) => ControlState::Stunts(StuntMemory::default()),
                    Controller::Drive(config) => ControlState::Drive(DrivingMemory::new(config)),
                })
                .collect(),
            goal: None,
            objective: None,
            goal_owner: None,
            controller: None,
            active_plan: None,
            plan_leg: None,
        }
    }
    /// Remaining checked flight commands for read-only simulation diagnostics.
    /// An observation change may invalidate them at the next tick; this does
    /// not admit or execute inputs, and adds no diagnostic rollback state.
    #[must_use]
    pub fn planned_flight(&self) -> Option<super::PlannedFlight<'_>> {
        self.controllers
            .iter()
            .find_map(|controller| match controller {
                ControlState::Stunts(memory) => memory.planned_flight(),
                _ => None,
            })
    }
    #[must_use]
    pub fn goal(&self) -> Option<GoalKind> {
        self.goal
    }
    #[must_use]
    pub fn controller(&self) -> Option<ControllerKind> {
        self.controller
    }
    /// Objective ownership, distinct from a power-building movement task.
    #[must_use]
    pub fn objective(&self) -> Option<GoalKind> {
        self.objective
    }
    /// First tick this driver considered repair important, including strategic waiting.
    #[must_use]
    pub fn repair_requested_at(&self) -> Option<u32> {
        self.goals
            .iter()
            .filter_map(|s| {
                if let GoalState::Repair(memory) = s {
                    memory.requested_at()
                } else {
                    None
                }
            })
            .min()
    }
    pub(super) fn select_plan_after(
        &mut self,
        ctx: &Context<'_>,
        profile: &config::Profile,
        observations: u32,
    ) -> Option<super::TaskPlan> {
        let _span = tracing::trace_span!(target: super::diagnostics::TARGET,
            "goal_selection", tick=ctx.progress.elapsed_ticks, player=ctx.me.id.0)
        .entered();
        self.goal = None;
        self.objective = None;
        let default_racing = config::Racing::default();
        let racing = profile
            .goals
            .iter()
            .find_map(|g| {
                if let Goal::Race(settings) = g {
                    Some(settings)
                } else {
                    None
                }
            })
            .unwrap_or(&default_racing);
        let route = super::navigation::RoutePlan {
            goal: super::navigation::goal(ctx, racing),
            corridor: racing.corridor_width,
        };
        self.observe_goals(ctx, profile, observations);
        self.goal_owner = None;
        if !ctx.active() {
            return None;
        }
        let stunts = profile.controllers.iter().find_map(|c| {
            if let Controller::Stunts(settings) = c {
                Some(settings)
            } else {
                None
            }
        });
        // A waiting repair may need the current racing line for its run-up.
        let awaiting_repair = self.repair_requested_at().is_some();
        let mut preserving_car = false;
        for (owner, (config, state)) in profile.goals.iter().zip(&mut self.goals).enumerate() {
            let goal = match (config, &mut *state) {
                (Goal::Race(_), GoalState::Race) => {
                    let predictive = profile.controllers.iter().any(|controller| {
                        matches!(controller, Controller::Drive(drive) if drive.prediction.is_some())
                    });
                    Some(
                        if !awaiting_repair
                            && predictive
                            && racing.lookahead_ms > 0
                            && ctx.grounded()
                        {
                            super::navigation::prepare(ctx, route)
                        } else {
                            route.goal
                        },
                    )
                }
                (Goal::Repair(config), GoalState::Repair(state)) => {
                    // No route or a retry cooldown is not permission to fight.
                    // Preserve this higher-priority survival request while
                    // allowing lower-priority racing/power tasks to move us.
                    preserving_car |= config.strategy == config::ResourceStrategy::Survival
                        && state.requested_at().is_some();
                    state.plan(ctx, config, route, &mut self.power, stunts)
                }
                (Goal::Power(config), GoalState::Power) => {
                    self.power.goal(ctx, config, route, stunts)
                }
                (Goal::Combat(config), GoalState::Combat(state)) if !preserving_car => {
                    state.goal(ctx, config)
                }
                (Goal::Ambush(config), GoalState::Ambush(state)) if !preserving_car => {
                    state.goal(ctx, config)
                }
                (Goal::Combat(_), GoalState::Combat(_))
                | (Goal::Ambush(_), GoalState::Ambush(_)) => None,
                _ => unreachable!("validated behavior layout"),
            };
            if let Some(goal) = goal {
                let objective = match (config, &*state) {
                    (Goal::Repair(_), GoalState::Repair(memory)) => {
                        memory.objective().unwrap_or(goal.kind)
                    }
                    (Goal::Power(_), GoalState::Power) => {
                        self.power.objective().unwrap_or(goal.kind)
                    }
                    _ => goal.kind,
                };
                self.goal = Some(goal.kind);
                self.objective = Some(objective);
                self.goal_owner = Some(owner);
                let power_target = match (config, &*state) {
                    (Goal::Power(power), _) => Some(power.below),
                    (Goal::Repair(_), GoalState::Repair(memory)) if memory.building_power() => {
                        Some(98)
                    }
                    _ => None,
                };
                return Some(super::TaskPlan {
                    objective,
                    movement: goal,
                    power_target,
                });
            }
        }
        None
    }
    fn observe_goals(&mut self, ctx: &Context<'_>, profile: &config::Profile, observations: u32) {
        let default_power = config::Power::default();
        let power_settings = profile
            .goals
            .iter()
            .find_map(|g| match g {
                Goal::Power(settings) => Some(settings),
                _ => None,
            })
            .unwrap_or(&default_power);
        self.power
            .observe_elapsed(ctx, power_settings, observations);
        let navigation = self
            .active_plan
            .filter(|plan| matches!(plan.movement.kind, GoalKind::Repair(_)))
            .and_then(|plan| {
                let owner = self.goal_owner?;
                self.controllers
                    .iter()
                    .find_map(|controller| match controller {
                        ControlState::Drive(memory) => memory
                            .remaining_distance(ctx, plan.movement)
                            .map(|distance| (owner, distance)),
                        _ => None,
                    })
            });
        for (owner, (config, state)) in profile.goals.iter().zip(&mut self.goals).enumerate() {
            match (config, state) {
                (Goal::Repair(config), GoalState::Repair(state)) => {
                    let distance = navigation.and_then(|(previous_owner, distance)| {
                        (owner == previous_owner).then_some(distance)
                    });
                    state.observe_elapsed(ctx, config, observations, distance);
                }
                (Goal::Combat(_), GoalState::Combat(state)) => state.observe_elapsed(observations),
                (Goal::Ambush(_), GoalState::Ambush(state)) => state.observe_elapsed(observations),
                _ => {}
            }
        }
    }
    pub(super) fn control(
        &mut self,
        ctx: &Context<'_>,
        profile: &config::Profile,
        plan: Option<super::TaskPlan>,
    ) -> Input {
        self.control_impl(ctx, profile, plan, true)
    }
    pub(super) fn control_fast(
        &mut self,
        ctx: &Context<'_>,
        profile: &config::Profile,
        plan: Option<super::TaskPlan>,
    ) -> Input {
        self.control_impl(ctx, profile, plan, false)
    }
    fn control_impl(
        &mut self,
        ctx: &Context<'_>,
        profile: &config::Profile,
        plan: Option<super::TaskPlan>,
        planning: bool,
    ) -> Input {
        let _span = tracing::trace_span!(target: super::diagnostics::TARGET,
            "controller_selection", tick=ctx.progress.elapsed_ticks, player=ctx.me.id.0)
        .entered();
        let goal = plan.map(|p| p.movement);
        self.controller = None;
        let path_target = self.controllers.iter().find_map(|state| match state {
            ControlState::Drive(memory) => memory.target_for(ctx, goal),
            _ => None,
        });
        let recovery_goal = goal.map(|mut goal| {
            if let Some([x, z]) = path_target {
                goal.target[0] = x;
                goal.target[2] = z;
            }
            goal
        });
        for (config, state) in profile.controllers.iter().zip(&mut self.controllers) {
            match (config, state) {
                (Controller::Recover(config), ControlState::Recover(state)) => {
                    state.observe(ctx, config, recovery_goal);
                }
                (Controller::Stunts(_), ControlState::Stunts(state)) => state.observe(ctx),
                (Controller::Drive(config), ControlState::Drive(state)) => {
                    state.observe(ctx, config, goal);
                }
                _ => {}
            }
        }
        if !ctx.active() {
            return Input::NEUTRAL;
        }
        for (config, state) in profile.controllers.iter().zip(&mut self.controllers) {
            let (kind, input) = match (config, state) {
                (Controller::Recover(_), ControlState::Recover(state)) => {
                    (ControllerKind::Recovery, state.control(ctx, recovery_goal))
                }
                (Controller::Stunts(config), ControlState::Stunts(state)) => {
                    let task_config = task_stunts(config, plan);
                    (
                        ControllerKind::Stunts,
                        state.control_with_planning(
                            ctx,
                            task_config.as_ref().unwrap_or(config),
                            plan,
                            profile.goals.iter().find_map(|g| match g {
                                Goal::Race(racing) => Some(racing.corridor_width),
                                _ => None,
                            }),
                            profile
                                .goals
                                .iter()
                                .find_map(|g| match g {
                                    Goal::Race(racing) => Some(racing),
                                    _ => None,
                                })
                                .zip(profile.controllers.iter().find_map(|c| match c {
                                    Controller::Drive(driving) => Some(driving),
                                    _ => None,
                                }))
                                .map(|(racing, driving)| super::stunts::route::Controllers {
                                    racing,
                                    driving,
                                }),
                            planning,
                        ),
                    )
                }
                (Controller::Drive(config), ControlState::Drive(state)) => (
                    ControllerKind::Driving,
                    goal.map(|goal| {
                        if planning {
                            super::driving::control(ctx, config, state, goal)
                        } else {
                            super::driving::fast_control(ctx, config, state, goal)
                        }
                    }),
                ),
                _ => unreachable!("validated behavior layout"),
            };
            if let Some(input) = input {
                self.controller = Some(kind);
                return input;
            }
        }
        Input::NEUTRAL
    }
    pub(super) fn install_plan(
        &mut self,
        ctx: &Context<'_>,
        profile: &config::Profile,
        update: super::clock::Update,
    ) {
        if update.immediate.is_some() {
            *self = update.state;
            self.active_plan = update.task;
            self.plan_leg = Some(update.leg);
            return;
        }
        let source_state = &update.base;
        let planned = update.state;
        self.power = planned.power;
        self.goals = planned.goals;
        self.goal = planned.goal;
        self.objective = planned.objective;
        self.goal_owner = planned.goal_owner;
        self.active_plan = update.task;
        let leg = update.leg;
        self.plan_leg = Some(leg);
        if leg != source_leg(ctx)
            || ctx
                .prediction
                .is_some_and(|current| current.dynamics.hitmag != update.damage)
        {
            return;
        }
        let motion_matches = ctx
            .prediction
            .is_some_and(|motion| motion.key() == update.motion);
        for (((current, result), base), config) in self
            .controllers
            .iter_mut()
            .zip(&planned.controllers)
            .zip(&source_state.controllers)
            .zip(&profile.controllers)
        {
            match (current, result, base, config) {
                (
                    ControlState::Drive(current),
                    ControlState::Drive(planned),
                    _,
                    Controller::Drive(_),
                ) => current.install_plan(ctx, planned, motion_matches),
                (
                    ControlState::Stunts(current),
                    ControlState::Stunts(planned),
                    ControlState::Stunts(base),
                    Controller::Stunts(config),
                ) if motion_matches => current.install_plan(ctx, config, base, planned),
                _ => {}
            }
        }
    }
    pub(super) fn fast_plan(
        &mut self,
        ctx: &Context<'_>,
        profile: &config::Profile,
    ) -> Option<super::TaskPlan> {
        if !ctx.active() {
            return None;
        }
        let default_racing = config::Racing::default();
        let racing = profile
            .goals
            .iter()
            .find_map(|goal| match goal {
                Goal::Race(config) => Some(config),
                _ => None,
            })
            .unwrap_or(&default_racing);
        if self.plan_leg == Some(source_leg(ctx))
            && let Some(mut plan) = self.active_plan
        {
            let attack = self
                .goal_owner
                .and_then(|owner| profile.goals.get(owner))
                .and_then(|goal| match goal {
                    Goal::Combat(config) => Some(config),
                    Goal::Ambush(config) => Some(&config.attack),
                    _ => None,
                });
            let pursuit = if let GoalKind::Combat(id) = plan.movement.kind {
                attack.and_then(|config| {
                    ctx.cars
                        .iter()
                        .find(|car| car.id == id)
                        .and_then(|car| super::combat::follow(ctx, config, car))
                })
            } else {
                None
            };
            let valid = match plan.movement.kind {
                GoalKind::Repair(_) => ctx.me.damage > 0,
                GoalKind::Combat(_) => pursuit.is_some(),
                GoalKind::Ambush(id) => self.goal_owner.is_some_and(|owner| {
                    let (Goal::Ambush(config), GoalState::Ambush(memory)) =
                        (&profile.goals[owner], &self.goals[owner])
                    else {
                        return false;
                    };
                    super::targeting::available(ctx, &config.attack)
                        && ctx
                            .cars
                            .iter()
                            .any(|car| car.id == id && memory.valid_target(ctx, config, car))
                }),
                _ => true,
            };
            if valid {
                let route = super::navigation::goal(ctx, racing);
                let movement = match plan.movement.kind {
                    // Hold a qualified turn or launch only on its original approach.
                    // A new segment, departure or gate immediately restores live pursuit.
                    GoalKind::Race
                        if plan.movement.speed_limit.is_some()
                            && plan.movement.approach == route.approach
                            && ctx.grounded() =>
                    {
                        Some(plan.movement)
                    }
                    GoalKind::Race => Some(route),
                    GoalKind::Combat(_) => pursuit,
                    GoalKind::Power(_) => self.power.follow(ctx, route),
                    GoalKind::Repair(_) => self.goals.iter_mut().find_map(|state| match state {
                        GoalState::Repair(memory) => memory.follow(ctx),
                        _ => None,
                    }),
                    GoalKind::Ambush(_) => Some(plan.movement),
                };
                plan.movement = movement.unwrap_or(route);
                self.goal = Some(plan.movement.kind);
                self.objective = Some(plan.objective);
                return Some(plan);
            }
        }
        // Discard rejected intent so an old frozen result cannot keep an
        // unsafe attack alive between strategic planning updates.
        self.active_plan = None;
        self.goal_owner = None;
        if !profile
            .goals
            .iter()
            .any(|goal| matches!(goal, Goal::Race(_)))
        {
            self.goal = None;
            self.objective = None;
            return None;
        }
        let goal = super::navigation::goal(ctx, racing);
        self.goal = Some(GoalKind::Race);
        self.objective = Some(GoalKind::Race);
        Some(super::TaskPlan {
            objective: GoalKind::Race,
            movement: goal,
            power_target: None,
        })
    }

    pub(crate) fn compatible(&self, profile: &config::Profile) -> bool {
        self.goals.len() == profile.goals.len()
            && self.controllers.len() == profile.controllers.len()
            && self
                .goals
                .iter()
                .zip(&profile.goals)
                .all(|(state, config)| {
                    matches!(
                        (state, config),
                        (GoalState::Race, Goal::Race(_))
                            | (GoalState::Repair(_), Goal::Repair(_))
                            | (GoalState::Power, Goal::Power(_))
                            | (GoalState::Combat(_), Goal::Combat(_))
                            | (GoalState::Ambush(_), Goal::Ambush(_))
                    )
                })
            && self
                .controllers
                .iter()
                .zip(&profile.controllers)
                .all(|(state, config)| match (state, config) {
                    (ControlState::Drive(state), Controller::Drive(config)) => {
                        state.compatible(config)
                    }
                    (ControlState::Recover(_), Controller::Recover(_))
                    | (ControlState::Stunts(_), Controller::Stunts(_)) => true,
                    _ => false,
                })
    }
    pub(crate) fn digest(&self, d: &mut Digest) {
        d.flag(self.goal_owner.is_some());
        if let Some(owner) = self.goal_owner {
            d.u64(owner as u64);
        }
        d.flag(self.active_plan.is_some());
        if let Some(plan) = self.active_plan {
            plan.digest(d);
        }
        d.flag(self.plan_leg.is_some());
        if let Some((lap, checkpoint)) = self.plan_leg {
            d.byte(lap);
            d.u64(checkpoint as u64);
        }
        self.power.digest(d);
        d.u64(self.goals.len() as u64);
        for state in &self.goals {
            match state {
                GoalState::Race => d.byte(0),
                GoalState::Repair(s) => {
                    d.byte(1);
                    s.digest(d);
                }
                GoalState::Power => d.byte(4),
                GoalState::Combat(s) => {
                    d.byte(2);
                    s.digest(d);
                }
                GoalState::Ambush(s) => {
                    d.byte(3);
                    s.digest(d);
                }
            }
        }
        d.u64(self.controllers.len() as u64);
        for state in &self.controllers {
            match state {
                ControlState::Recover(s) => {
                    d.byte(0);
                    s.digest(d);
                }
                ControlState::Stunts(s) => {
                    d.byte(1);
                    s.digest(d);
                }
                ControlState::Drive(state) => {
                    d.byte(2);
                    state.digest(d);
                }
            }
        }
        d.flag(self.goal.is_some());
        if let Some(goal) = self.goal {
            goal.digest(d);
        }
        d.flag(self.objective.is_some());
        if let Some(objective) = self.objective {
            objective.digest(d);
        }
        d.byte(match self.controller {
            None => 0,
            Some(ControllerKind::Recovery) => 1,
            Some(ControllerKind::Stunts) => 2,
            Some(ControllerKind::Driving) => 3,
        });
    }
}

fn source_leg(ctx: &Context<'_>) -> (u8, usize) {
    (ctx.progress.completed_laps, ctx.progress.next_checkpoint)
}
/// Scalar task goals can strengthen a shared controller without mutating its profile.
fn task_stunts(config: &config::Stunts, plan: Option<super::TaskPlan>) -> Option<config::Stunts> {
    let power_target = plan
        .and_then(|p| p.power_target)
        .unwrap_or(config.power_below)
        .max(config.power_below);
    let reserve_target = if config.reserve_below_ms > 0
        && plan.is_some_and(|p| matches!(p.objective, GoalKind::Power(_)))
    {
        config
            .reserve_below_ms
            .max(super::stunts::normal_reserve_ms())
    } else {
        config.reserve_below_ms
    };
    (power_target != config.power_below || reserve_target != config.reserve_below_ms).then(|| {
        config::Stunts {
            power_below: power_target,
            reserve_below_ms: reserve_target,
            ..config.clone()
        }
    })
}
