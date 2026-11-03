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
    controller: Option<ControllerKind>,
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
            controller: None,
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
    pub(super) fn select_plan(
        &mut self,
        ctx: &Context<'_>,
        profile: &config::Profile,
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
        let default_power = config::Power::default();
        let power_settings = profile
            .goals
            .iter()
            .find_map(|g| match g {
                Goal::Power(settings) => Some(settings),
                _ => None,
            })
            .unwrap_or(&default_power);
        self.power.observe(ctx, power_settings);
        for (config, state) in profile.goals.iter().zip(&mut self.goals) {
            match (config, state) {
                (Goal::Repair(config), GoalState::Repair(state)) => state.observe(ctx, config),

                (Goal::Combat(_), GoalState::Combat(state)) => state.observe(),
                (Goal::Ambush(_), GoalState::Ambush(state)) => state.observe(),
                _ => {}
            }
        }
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
        let mut preserving_car = false;
        for (config, state) in profile.goals.iter().zip(&mut self.goals) {
            let goal = match (config, &mut *state) {
                (Goal::Race(_), GoalState::Race) => Some(route.goal),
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
    pub(super) fn control(
        &mut self,
        ctx: &Context<'_>,
        profile: &config::Profile,
        plan: Option<super::TaskPlan>,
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
                    let task_config = plan
                        .and_then(|p| p.power_target)
                        .filter(|target| *target > config.power_below)
                        .map(|target| config::Stunts {
                            power_below: target,
                            ..config.clone()
                        });
                    (
                        ControllerKind::Stunts,
                        state.control(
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
                        ),
                    )
                }
                (Controller::Drive(config), ControlState::Drive(state)) => (
                    ControllerKind::Driving,
                    goal.map(|goal| super::driving::control(ctx, config, state, goal)),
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
