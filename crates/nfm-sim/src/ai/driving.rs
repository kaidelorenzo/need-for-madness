//! Goal-independent control synthesis. Planners refine one intent before input arbitration.
use super::{Context, DriveGoal, config::Driving, input, planning};
use crate::input::Input;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DrivingMemory {
    policies: Vec<planning::PolicyMemory>,
    owner: Option<GoalEpoch>,
    last_target: Option<[i32; 2]>,
    predicted: Option<PredictedControl>,
    checked: Option<CheckedControl>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct CheckedControl {
    goal: DriveGoal,
    commands: super::execution::Execution,
}
impl CheckedControl {
    fn compatible(&self, goal: DriveGoal) -> bool {
        if self.goal.kind == super::GoalKind::Race && goal.kind == self.goal.kind {
            self.goal.approach == goal.approach
                && self.goal.next == goal.next
                && self.goal.speed_limit == goal.speed_limit
        } else {
            self.goal == goal
        }
    }
    fn digest(&self, d: &mut crate::digest::Digest) {
        self.goal.kind.digest(d);
        for point in [self.goal.approach, Some(self.goal.target), self.goal.next] {
            d.flag(point.is_some());
            if let Some(point) = point {
                for value in point {
                    d.i32(value);
                }
            }
        }
        d.flag(self.goal.speed_limit.is_some());
        d.u32(u32::from(self.goal.speed_limit.unwrap_or(0)));
        self.commands.digest(d);
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PredictedControl {
    path: Option<PathKey>,
    baseline: Input,
    refresh_at: u32,
    next_tick: u32,
    plan: super::lookahead::ControlPlan,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PathKey {
    Approach {
        origin: [i32; 2],
        corner: [i32; 2],
    },
    Detour([i32; 2]),
    Traffic {
        origin: [i32; 2],
        guidance: planning::TrafficGuidance,
    },
}
impl PathKey {
    fn new(goal: DriveGoal, plan: &planning::Plan) -> Option<Self> {
        if let Some(guidance) = plan.traffic {
            let origin = goal.approach.unwrap_or(goal.target);
            return Some(Self::Traffic {
                origin: [origin[0], origin[2]],
                guidance,
            });
        }
        if plan.arrival == [goal.target[0], goal.target[2]] {
            goal.approach.map(|origin| Self::Approach {
                origin: [origin[0], origin[2]],
                corner: plan.arrival,
            })
        } else {
            Some(Self::Detour(plan.arrival))
        }
    }
    fn urgent_change(previous: Option<Self>, next: Option<Self>) -> bool {
        // A moving pursuit point on one anchored segment is advisory. Switching
        // segments, entering/leaving a detour, or losing a path is not.
        previous != next
            && !matches!((previous, next),
            (Some(Self::Approach { origin: before, .. }), Some(Self::Approach { origin: after, .. })) if before == after)
    }
    fn digest(self, d: &mut crate::digest::Digest) {
        let corner = match self {
            Self::Approach { origin, corner } => {
                d.byte(0);
                for v in origin {
                    d.i32(v);
                }
                corner
            }
            Self::Detour(corner) => {
                d.byte(1);
                corner
            }
            Self::Traffic { origin, guidance } => {
                d.byte(2);
                match guidance.maneuver {
                    planning::TrafficManeuver::Parallel => d.byte(0),
                    planning::TrafficManeuver::Avoid(player) => {
                        d.byte(1);
                        d.byte(player.0);
                    }
                }
                d.flag(guidance.obstacle_corner.is_some());
                if let Some(corner) = guidance.obstacle_corner {
                    for value in corner {
                        d.i32(value);
                    }
                }
                origin
            }
        };
        for v in corner {
            d.i32(v);
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GoalEpoch {
    kind: super::GoalKind,
    checkpoint: usize,
    lap: u8,
}
impl DrivingMemory {
    pub fn new(config: &Driving) -> Self {
        Self {
            owner: None,
            predicted: None,
            checked: None,
            last_target: None,
            policies: config
                .policies
                .iter()
                .map(planning::PolicyMemory::new)
                .collect(),
        }
    }
    pub fn observe(&mut self, ctx: &Context<'_>, config: &Driving, goal: Option<DriveGoal>) {
        if !ctx.grounded() {
            if self.checked.is_some() {
                super::diagnostics::decision(ctx, "ground_prefix", "unsupported");
            }
            self.owner = None;
            self.last_target = None;
            self.predicted = None;
            self.checked = None;
            return;
        }
        let owner = goal.map(|g| GoalEpoch {
            kind: g.kind,
            checkpoint: ctx.progress.next_checkpoint,
            lap: ctx.progress.completed_laps,
        });
        if owner != self.owner {
            if self.checked.is_some() {
                super::diagnostics::decision(ctx, "ground_prefix", "objective_changed");
            }
            self.owner = owner;
            self.last_target = None;
            self.predicted = None;
            self.checked = None;
            for (state, policy) in self.policies.iter_mut().zip(&config.policies) {
                *state = planning::PolicyMemory::new(policy);
            }
        }
    }
    pub fn target_for(&self, ctx: &Context<'_>, goal: Option<DriveGoal>) -> Option<[i32; 2]> {
        let goal = goal?;
        (self.owner
            == Some(GoalEpoch {
                kind: goal.kind,
                checkpoint: ctx.progress.next_checkpoint,
                lap: ctx.progress.completed_laps,
            }))
        .then_some(self.last_target)
        .flatten()
    }
    /// Remaining length of the currently owned static route. This reuses the
    /// selected obstacle corners; it neither searches nor counts route changes
    /// as progress. Temporary traffic aims do not replace the underlying route.
    pub fn remaining_distance(&self, ctx: &Context<'_>, goal: DriveGoal) -> Option<f64> {
        self.target_for(ctx, Some(goal))?;
        let end = [f64::from(goal.target[0]), f64::from(goal.target[2])];
        let start = [f64::from(ctx.me.position[0]), f64::from(ctx.me.position[2])];
        let detour = self.policies.iter().rev().find_map(|policy| match policy {
            planning::PolicyMemory::Obstacles { waypoint, .. } => *waypoint,
            planning::PolicyMemory::Stateless => None,
        });
        Some(detour.map_or_else(
            || libm::hypot(end[0] - start[0], end[1] - start[1]),
            |segment| {
                [
                    start,
                    segment.corners[0].map(f64::from),
                    segment.corners[1].map(f64::from),
                    end,
                ]
                .array_windows::<2>()
                .map(|[a, b]| libm::hypot(b[0] - a[0], b[1] - a[1]))
                .sum()
            },
        ))
    }
    pub fn compatible(&self, config: &Driving) -> bool {
        self.policies.len() == config.policies.len()
            && self
                .policies
                .iter()
                .zip(&config.policies)
                .all(|(memory, policy)| {
                    std::mem::discriminant(memory)
                        == std::mem::discriminant(&planning::PolicyMemory::new(policy))
                })
    }
    pub fn digest(&self, d: &mut crate::digest::Digest) {
        d.flag(self.checked.is_some());
        if let Some(checked) = &self.checked {
            checked.digest(d);
        }
        d.flag(self.predicted.is_some());
        if let Some(plan) = self.predicted {
            d.flag(plan.path.is_some());
            if let Some(path) = plan.path {
                path.digest(d);
            }
            d.byte(plan.baseline.bits());
            d.u32(plan.refresh_at);
            d.u32(plan.next_tick);
            plan.plan.digest(d);
        }

        d.flag(self.last_target.is_some());
        if let Some(target) = self.last_target {
            d.i32(target[0]);
            d.i32(target[1]);
        }
        d.flag(self.owner.is_some());
        if let Some(owner) = self.owner {
            owner.kind.digest(d);
            d.u64(owner.checkpoint as u64);
            d.byte(owner.lap);
        }
        d.u64(self.policies.len() as u64);
        for memory in &self.policies {
            match memory {
                planning::PolicyMemory::Stateless => d.byte(0),
                planning::PolicyMemory::Obstacles { blocked, waypoint } => {
                    d.byte(1);
                    d.flag(*blocked);
                    d.flag(waypoint.is_some());
                    if let Some(point) = waypoint {
                        d.i32(point.origin[0]);
                        d.i32(point.origin[1]);
                        for corner in &point.corners {
                            d.i32(corner[0]);
                            d.i32(corner[1]);
                        }
                        d.u32(u32::from(point.clearance));
                    }
                }
            }
        }
    }
}
pub(super) fn control(
    ctx: &Context<'_>,
    config: &Driving,
    memory: &mut DrivingMemory,
    goal: DriveGoal,
) -> Input {
    ground_control(ctx, config, memory, goal, planning::Evaluation::Live)
}

/// Per-tick feedback follows retained geometry and makes only cheap live checks.
pub(super) fn fast_control(
    ctx: &Context<'_>,
    config: &Driving,
    memory: &mut DrivingMemory,
    goal: DriveGoal,
) -> Input {
    ground_control(ctx, config, memory, goal, planning::Evaluation::Follow)
}

fn ground_control(
    ctx: &Context<'_>,
    config: &Driving,
    memory: &mut DrivingMemory,
    goal: DriveGoal,
    evaluation: planning::Evaluation,
) -> Input {
    memory.observe(ctx, config, Some(goal));
    if let Some(control) = checked_control(ctx, config, memory, goal) {
        return control;
    }
    memory.checked = None;
    let Some((mut plan, baseline)) = refine(ctx, config, memory, goal, evaluation) else {
        return Input::NEUTRAL;
    };
    if goal.speed_limit == Some(0) && ctx.me.speed.abs() <= 3.0 {
        return baseline;
    }
    let qualify = evaluation == planning::Evaluation::Live;
    if qualify && let Some(mut commands) = plan.checked.take() {
        match commands.next(ctx) {
            Ok(control) if control == baseline => {
                super::diagnostics::decision(ctx, "ground_prefix", "retained");
                memory.predicted = None;
                memory.checked = Some(CheckedControl { goal, commands });
                return control;
            }
            Ok(_) => {
                // Traffic or another policy may change the initial input after
                // terrain qualification. Recheck that actual command rather
                // than discarding the whole route proof until the next plan.
                let retry = config.policies.iter().find_map(|policy| match policy {
                    super::config::DrivingPolicy::Obstacles(obstacles) => {
                        planning::obstacles::requalify(ctx, config, obstacles, &plan, baseline)
                    }
                    _ => None,
                });
                if let Some(mut retry) = retry
                    && retry.next(ctx) == Ok(baseline)
                {
                    memory.predicted = None;
                    memory.checked = Some(CheckedControl {
                        goal,
                        commands: retry,
                    });
                    super::diagnostics::decision(ctx, "ground_prefix", "requalified");
                    return baseline;
                }
                super::diagnostics::decision(ctx, "ground_prefix", "initial_input_changed");
            }
            Err(reason) => super::diagnostics::decision(ctx, "ground_prefix", reason.reason()),
        }
    }
    steer(ctx, config, memory, goal, &plan, baseline, qualify)
}

fn steer(
    ctx: &Context<'_>,
    config: &Driving,
    memory: &mut DrivingMemory,
    goal: DriveGoal,
    plan: &planning::Plan,
    baseline: Input,
    qualify: bool,
) -> Input {
    let Some(prediction) = &config.prediction else {
        memory.predicted = None;
        return baseline;
    };
    let path = PathKey::new(goal, plan);
    let changed = qualify
        || memory.predicted.is_none_or(|previous| {
            previous.next_tick != ctx.progress.elapsed_ticks
                || PathKey::urgent_change(previous.path, path)
                || previous.path != path
                    && matches!(
                        goal.kind,
                        super::GoalKind::Power(_) | super::GoalKind::Repair(_)
                    )
                || previous.baseline != baseline
                || ctx.me.contact.wall
                || ctx.progress.elapsed_ticks >= previous.refresh_at
        });
    if changed && (qualify || prediction.model == super::config::GroundModel::Planar) {
        let selected = if qualify {
            super::diagnostics::started(ctx, super::diagnostics::Check::Driving);
            super::lookahead::control(ctx, prediction, plan, goal.kind, baseline)
        } else {
            super::lookahead::feedback(ctx, prediction, plan, goal.kind, baseline)
        };
        memory.predicted = selected.map(|plan| PredictedControl {
            path,
            baseline,
            refresh_at: ctx
                .progress
                .elapsed_ticks
                .saturating_add(super::ticks(prediction.replan_ms, ctx.hz)),
            next_tick: ctx.progress.elapsed_ticks,
            plan,
        });
    } else if changed {
        memory.predicted = None;
    }
    memory.predicted.as_mut().map_or(baseline, |p| {
        p.next_tick = ctx.progress.elapsed_ticks.saturating_add(1);
        p.plan.take(ctx.me.speed, plan.speed)
    })
}

impl DrivingMemory {
    pub(super) fn install_plan(&mut self, ctx: &Context<'_>, planned: &Self, motion_matches: bool) {
        let same_owner = self.owner == planned.owner;
        self.policies.clone_from(&planned.policies);
        self.owner = planned.owner;
        self.last_target = planned.last_target;
        if motion_matches {
            // Matching our predicted pose says nothing about where the other
            // cars are now. Let live feedback reconsider a traffic-only stop.
            self.predicted = planned
                .predicted
                .filter(|prediction| !prediction.plan.brakes_for_traffic())
                .map(|mut prediction| {
                    prediction.plan.rewind();
                    prediction.next_tick = ctx.progress.elapsed_ticks;
                    prediction
                });
        } else if !same_owner {
            self.predicted = None;
        }
        self.checked = planned.checked.as_ref().and_then(|checked| {
            checked
                .commands
                .clone()
                .for_application(ctx)
                .map(|commands| CheckedControl {
                    goal: checked.goal,
                    commands,
                })
        });
    }
}

/// Reuse terrain proof, while evaluating cheap live traffic/stability policies.
fn checked_control(
    ctx: &Context<'_>,
    config: &Driving,
    memory: &mut DrivingMemory,
    goal: DriveGoal,
) -> Option<Input> {
    let outcome = || -> Result<Input, &'static str> {
        let checked = memory.checked.as_ref().ok_or("unavailable")?;
        if !checked.compatible(goal) {
            return Err("goal_changed");
        }
        let input = memory
            .checked
            .as_mut()
            .ok_or("unsupported")?
            .commands
            .next(ctx)
            .map_err(super::execution::Rejection::reason)?;
        let (_, desired) = refine(
            ctx,
            config,
            memory,
            goal,
            planning::Evaluation::FollowQualified,
        )
        .ok_or("unsupported")?;
        if input != desired {
            return Err("input_changed");
        }
        Ok(input)
    }();
    super::diagnostics::decision(
        ctx,
        "ground_control",
        outcome.as_ref().map_or_else(|r| *r, |_| "reused"),
    );
    outcome.ok()
}

/// Cheap candidate-local input proposal. The enclosing route validates physics.
pub(super) struct Proposal {
    memory: DrivingMemory,
    evaluation: planning::Evaluation,
}
impl Proposal {
    pub fn new(config: &Driving, detour: bool) -> Self {
        Self {
            memory: DrivingMemory::new(config),
            evaluation: if detour {
                planning::Evaluation::Detour
            } else {
                planning::Evaluation::Direct
            },
        }
    }
    pub fn control(&mut self, ctx: &Context<'_>, config: &Driving, goal: DriveGoal) -> Input {
        refine(ctx, config, &mut self.memory, goal, self.evaluation)
            .map_or(Input::NEUTRAL, |(_, control)| control)
    }
}

fn refine(
    ctx: &Context<'_>,
    config: &Driving,
    memory: &mut DrivingMemory,
    goal: DriveGoal,
    evaluation: planning::Evaluation,
) -> Option<(planning::Plan, Input)> {
    memory.observe(ctx, config, Some(goal));
    if !ctx.can_drive() {
        return None;
    }
    let mut plan = planning::Plan::new(ctx, config, goal);
    planning::preview_run_up(ctx, goal, &mut plan);
    for (policy, state) in config.policies.iter().zip(&mut memory.policies) {
        planning::apply(ctx, config, goal, policy, state, evaluation, &mut plan);
    }
    memory.last_target = Some(plan.arrival);

    let control = if goal.speed_limit == Some(0) && ctx.me.speed.abs() <= 3.0 {
        input(Input::HANDBRAKE)
    } else {
        super::motion::drive(
            ctx.me,
            plan.target,
            plan.speed,
            config.steering_deadzone,
            plan.handbrake,
        )
    };
    Some((plan, control))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ai::{
            GoalKind, Observation,
            config::{Controller, Profile},
        },
        legacy_physics::Tracker,
        race::{PlayerId, Simulation, Track},
        world::WorldPose,
    };

    #[test]
    #[allow(clippy::too_many_lines)]
    fn checked_ground_prefix_requires_the_same_goal_and_motion() {
        use crate::ai::{
            config::Lookahead,
            execution::{Command, Execution},
        };
        use crate::forecast::MotionSource;
        let mut sim = Simulation::default();
        sim.step([Input::NEUTRAL; 2]);
        let state = sim.snapshot();
        let track = Track::default();
        let index = super::super::perception::TrackIndex::new(&track);
        let me = observation();
        let cars = [me.clone()];
        let car = &state.cars[0];
        let source = MotionSource {
            body: &car.body,
            dynamics: &car.physics,
            integration: &car.integration,
            random: &state.random,
            timing: sim.motion_timing(),
        };
        let mut progress = car.progress.clone();
        progress.elapsed_ticks = 0; // Bot 1's regular replan is tick 1.
        let ctx = Context {
            planning_lead: 0,
            prediction: Some(source),
            me: &me,
            cars: &cars,
            track: &track,
            index: &index,
            hz: 120,
            progress: &progress,
            race: &state.race,
        };
        let config = Driving {
            prediction: Some(Lookahead::default()),
            ..Driving::default()
        };
        let goal = race_goal();
        let (_, desired) = refine(
            &ctx,
            &config,
            &mut DrivingMemory::new(&config),
            goal,
            planning::Evaluation::Direct,
        )
        .unwrap();
        let commands = Execution::new(vec![Command {
            input: desired,
            motion: source.key(),
            checkpoint: progress.next_checkpoint,
            lap: progress.completed_laps,
        }])
        .unwrap();
        let mut memory = DrivingMemory::new(&config);
        memory.observe(&ctx, &config, Some(goal));
        memory.checked = Some(CheckedControl { goal, commands });
        let mut reused = memory.clone();
        assert_eq!(control(&ctx, &config, &mut reused, goal), desired);
        assert!(
            reused.checked.is_some(),
            "matching commands should be retained"
        );
        let mut incoming = me.clone();
        incoming.id = PlayerId(2);
        incoming.position = [0.0, 0.0, -1000.0];
        incoming.velocity = [0.0, 0.0, 250.0];
        let traffic = [me.clone(), incoming];
        let conflict = Context {
            cars: &traffic,
            ..ctx
        };
        assert!(
            checked_control(&conflict, &config, &mut memory.clone(), goal).is_none(),
            "new oncoming traffic must interrupt unchanged-motion commands"
        );
        let mut body = car.body.clone();
        body.x += 1.0;
        let displaced = Context {
            prediction: Some(MotionSource {
                body: &body,
                ..source
            }),
            ..ctx
        };
        let mut interrupted = memory.clone();
        control(&displaced, &config, &mut interrupted, goal);
        assert!(
            interrupted.checked.is_none(),
            "motion changes must discard the prefix"
        );
        let mut next_progress = progress.clone();
        next_progress.elapsed_ticks = 1;
        let due = Context {
            progress: &next_progress,
            ..ctx
        };
        control(&due, &config, &mut memory, goal);
        assert!(
            memory.checked.is_some(),
            "a valid prefix remains usable until its scheduled replacement"
        );
    }

    #[test]
    fn checked_ground_goal_cannot_ignore_a_changed_speed_cap() {
        use crate::ai::execution::{Command, Execution};
        let goal = race_goal();
        let checked = CheckedControl {
            goal,
            commands: Execution::new(vec![Command {
                input: Input::NEUTRAL,
                motion: 0,
                checkpoint: 0,
                lap: 0,
            }])
            .unwrap(),
        };
        assert!(!checked.compatible(DriveGoal {
            speed_limit: Some(100),
            ..goal
        }));
    }

    #[test]
    fn deferred_traffic_braking_uses_current_peer_motion() {
        use crate::ai::config::{Lookahead, Traffic};
        use crate::forecast::MotionSource;

        let sim = Simulation::default();
        let state = sim.snapshot();
        let car = &state.cars[0];
        let track = Track::default();
        let index = super::super::perception::TrackIndex::new(&track);
        let mut me = observation();
        me.position = [0.0, 44.0, 0.0];
        me.pose.position = me.position;
        me.speed = 150.0;
        me.velocity = [0.0, 0.0, -150.0];
        let mut peer = me.clone();
        peer.id = PlayerId(2);
        peer.position = [0.0, 44.0, -900.0];
        peer.velocity = [0.0; 3];
        peer.active = false;
        let frozen = [me.clone(), peer.clone()];
        let ctx = Context {
            planning_lead: 0,
            prediction: Some(MotionSource {
                body: &car.body,
                dynamics: &car.physics,
                integration: &car.integration,
                random: &state.random,
                timing: sim.motion_timing(),
            }),
            me: &me,
            cars: &frozen,
            track: &track,
            index: &index,
            hz: 120,
            progress: &car.progress,
            race: &state.race,
        };
        let config = Driving {
            prediction: Some(Lookahead::default()),
            ..Driving::default()
        };
        let goal = DriveGoal {
            kind: GoalKind::Power(0),
            ..race_goal()
        };
        let mut path = planning::Plan::new(&ctx, &config, goal);
        path.traffic_screen = Some(Traffic::default());
        let accelerate = input(Input::UP);
        let mut live = DrivingMemory::new(&config);
        peer.velocity[0] = 250.0;
        let cleared = [me.clone(), peer];
        let clear = Context {
            cars: &cleared,
            ..ctx
        };
        for lead in [2, 6, 12] {
            let frozen = Context {
                planning_lead: lead,
                ..ctx
            };
            let mut planned = DrivingMemory::new(&config);
            let issued = steer(
                &frozen,
                &config,
                &mut planned,
                goal,
                &path,
                accelerate,
                true,
            );
            assert!(issued.pressed(Input::DOWN));
            assert!(planned.predicted.unwrap().plan.brakes_for_traffic());

            live.install_plan(&clear, &planned, true);
            assert!(
                steer(&clear, &config, &mut live, goal, &path, accelerate, false)
                    .pressed(Input::UP)
            );

            live.install_plan(&ctx, &planned, true);
            assert!(
                steer(&ctx, &config, &mut live, goal, &path, accelerate, false)
                    .pressed(Input::DOWN)
            );
        }
    }

    #[test]
    fn detour_identity_tracks_the_corner_instead_of_the_moving_start() {
        let mut sim = Simulation::default();
        sim.step([Input::NEUTRAL; 2]);
        let me = &sim.ai_observations()[0];
        let track = Track::default();
        let index = super::super::perception::TrackIndex::new(&track);
        let state = sim.snapshot();
        let ctx = Context {
            planning_lead: 0,
            prediction: None,
            me,
            cars: sim.ai_observations(),
            track: &track,
            index: &index,
            hz: 120,
            progress: &state.cars[0].progress,
            race: &state.race,
        };
        let goal = race_goal();
        let mut path = planning::Plan::new(&ctx, &Driving::default(), goal);
        path.arrival = [500, -1000];
        let key = PathKey::new(goal, &path);
        assert_eq!(
            PathKey::new(
                DriveGoal {
                    approach: Some([100, 0, 100]),
                    ..goal
                },
                &path
            ),
            key,
            "an advisory race approach must not hide an obstacle detour"
        );
        path.origin = [200.0, -250.0];
        path.next = Some([0, -7000]);
        assert_eq!(
            PathKey::new(goal, &path),
            key,
            "same corner must not restart an actuator phase"
        );
        path.arrival[0] += 100;
        assert_ne!(
            PathKey::new(goal, &path),
            key,
            "a real corner transition invalidates the plan"
        );
    }

    fn observation() -> Observation {
        Observation {
            id: PlayerId(1),
            human: false,
            position: [0.; 3],
            velocity: [0., 0., -250.],
            pose: WorldPose {
                position: [0.; 3],
                yaw: 0.,
                pitch: 0.,
                roll: 0.,
            },
            contact: super::super::perception::Contact {
                wheel_support: true,
                ..Default::default()
            },
            speed: 250.,
            handling: crate::legacy_physics::CarSpec {
                swits: [50, 150, 250],
                handb: 16,
                ..crate::legacy_physics::TORNADO
            },
            wheel_offset: 44.0,
            wheelbase: 200.0,
            route: None,
            radius: 65.,
            power: 98.,
            power_reserve_seconds: 0.0,
            attitude: [0.; 2],
            air_control: [0.; 4],
            aerial_control: crate::air_control::AerialControl::Ready,
            steering: 0.0,
            stunt: crate::legacy_physics::StuntProgress::default(),
            active: true,
            damage: 0,
            progress: 0,
            checkpoint_distance: 0.,
        }
    }
    fn run(me: &Observation, track: &Track, goal: DriveGoal) -> Input {
        run_with_cars(me, std::slice::from_ref(me), track, goal)
    }
    fn run_with_cars(
        me: &Observation,
        cars: &[Observation],
        track: &Track,
        goal: DriveGoal,
    ) -> Input {
        run_with_profile(me, cars, track, goal, &Profile::advanced_racer())
    }
    fn run_with_profile(
        me: &Observation,
        cars: &[Observation],
        track: &Track,
        goal: DriveGoal,
        profile: &Profile,
    ) -> Input {
        let simulation = Simulation::new(Track::default());
        let state = simulation.snapshot();
        let Controller::Drive(driving) = profile.controllers.last().unwrap() else {
            panic!("driver");
        };
        let index = super::super::perception::TrackIndex::new(track);
        control(
            &Context {
                planning_lead: 0,
                prediction: None,
                progress: &state.cars[0].progress,
                track,
                hz: 120,
                index: &index,
                race: &state.race,
                cars,
                me,
            },
            driving,
            &mut DrivingMemory::new(driving),
            goal,
        )
    }
    fn race_goal() -> DriveGoal {
        DriveGoal {
            approach: None,
            target: [0, 0, -10_000],
            next: None,
            speed_limit: None,
            kind: GoalKind::Race,
        }
    }
    #[test]
    fn point_goals_use_motion_prediction_before_driving_into_a_solid() {
        use crate::{car::CarDefinition, definition::RaceDefinition, forecast::MotionSource};
        for hz in [21, 120] {
            let track = Track {
                trackers: [-90, 90]
                    .map(|zy| Tracker {
                        source_object: None,
                        x: 0,
                        y: 0,
                        z: 600,
                        radx: 5000,
                        rady: 1000,
                        radz: 40,
                        xy: 0,
                        zy,
                        skid: 0,
                        damage: 3,
                        notwall: false,
                    })
                    .to_vec(),
                ..Track::default()
            };
            let definition = RaceDefinition::new(track, vec![CarDefinition::tornado(); 2], 0)
                .unwrap()
                .with_tick_hz(hz)
                .unwrap();
            let mut sim = Simulation::from_definition(&definition);
            sim.step([Input::NEUTRAL; 2]);
            let template = sim.ai_observations()[0].clone();
            let mut start = sim.snapshot();
            start.cars[1].body.x = 100_000.0;
            let car = &mut start.cars[0];
            car.body.x = 0.0;
            car.body.z = 0.0;
            car.physics.speed = 60.0;
            car.physics.scz.fill(60.0);
            car.progress.elapsed_ticks = 0;
            sim.restore(&start);
            let settings = Driving {
                prediction: Some(crate::ai::config::Lookahead::default()),
                policies: vec![],
                ..Driving::default()
            };
            let mut memory = DrivingMemory::new(&settings);
            let index = super::super::perception::TrackIndex::new(definition.track());
            let goal = DriveGoal {
                kind: GoalKind::Combat(PlayerId(1)),
                target: [0, 0, -5000],
                ..race_goal()
            };
            for _ in 0..super::super::ticks(450, hz) {
                let snapshot = sim.snapshot();
                let car = &snapshot.cars[0];
                let source = MotionSource {
                    body: &car.body,
                    dynamics: &car.physics,
                    integration: &car.integration,
                    random: &snapshot.random,
                    timing: sim.motion_timing(),
                };
                let me = template
                    .with_motion(&source.capture(definition.track(), definition.cars()[0].spec()));
                let ctx = Context {
                    planning_lead: 0,
                    prediction: Some(source),
                    me: &me,
                    cars: std::slice::from_ref(&me),
                    track: definition.track(),
                    index: &index,
                    progress: &car.progress,
                    race: &snapshot.race,
                    hz,
                };
                let input = control(&ctx, &settings, &mut memory, goal);
                assert!(
                    memory.predicted.is_some(),
                    "point goals must not bypass the configured predictor"
                );
                assert!(
                    memory.predicted.unwrap().path.is_none(),
                    "the car's moving origin is not a path change"
                );
                sim.step([input, Input::NEUTRAL]);
                assert!(
                    !sim.snapshot().cars[0].touching_wall(),
                    "{hz} Hz point pursuit hit a known solid"
                );
            }
        }
    }

    #[test]
    fn detour_corners_reserve_the_waypoint_capture_tolerance() {
        // A preferred-clearance point fits through this 500 cm opening, but
        // not its capture disc. Starting inside that preferred envelope now
        // permits physical clearance; its capture allowance still must fit.
        let mut me = observation();
        me.position = [117.0, 44.0, -4708.0];
        me.pose.position = me.position;
        me.pose.yaw = 180.0;
        me.velocity = [0.0, 0.0, 40.0];
        me.speed = 40.0;
        let track = Track {
            trackers: [-500, 500]
                .map(|x| Tracker {
                    source_object: None,
                    x,
                    y: 130,
                    z: 4125,
                    radx: 250,
                    rady: 130,
                    radz: 200,
                    xy: 0,
                    zy: -90,
                    skid: 0,
                    damage: 3,
                    notwall: false,
                })
                .to_vec(),
            ..Track::default()
        };
        for (hz, speed) in [(21, 500.0), (120, 40.0)] {
            me.speed = speed;
            me.velocity[2] = speed;
            let simulation = Simulation::new(Track::default());
            let state = simulation.snapshot();
            let index = super::super::perception::TrackIndex::new(&track);
            let ctx = Context {
                planning_lead: 0,
                prediction: None,
                progress: &state.cars[0].progress,
                track: &track,
                hz,
                index: &index,
                race: &state.race,
                cars: std::slice::from_ref(&me),
                me: &me,
            };
            let config = crate::ai::config::Obstacles::default();
            let goal = DriveGoal {
                approach: None,
                // The diagonal crosses the right block, so this genuinely
                // requires a corner; a straight clear gap has no capture turn.
                target: [2000, 44, -600],
                ..race_goal()
            };
            let mut plan = planning::Plan::new(&ctx, &Driving::default(), goal);
            let policy = crate::ai::config::DrivingPolicy::Obstacles(config);
            let mut memory = planning::PolicyMemory::new(&policy);
            planning::apply(
                &ctx,
                &Driving::default(),
                goal,
                &policy,
                &mut memory,
                planning::Evaluation::Live,
                &mut plan,
            );
            let capture =
                (speed * crate::race::LEGACY_UPDATES_PER_SECOND / hz as f32).max(me.radius);
            let planning::PolicyMemory::Obstacles {
                waypoint: Some(segment),
                ..
            } = memory
            else {
                panic!("the selected route must record its clearance");
            };
            if me.radius + f32::from(segment.clearance) + capture >= 250.0 {
                assert!(
                    plan.target[0].abs() > 750,
                    "the selected clearance and capture do not fit the gap"
                );
            }
            assert!(
                ctx.geometry()
                    .wall_clearance(
                        me.position,
                        [plan.target[0] as f32, 44.0, plan.target[1] as f32],
                        me.radius + f32::from(segment.clearance)
                    )
                    .is_none()
            );
        }
    }
    #[test]
    fn advanced_driver_keeps_throttle_and_uses_ordinary_steering_through_turns() {
        let me = observation();
        let track = Track {
            trackers: vec![],
            ..Track::default()
        };
        let goal = race_goal();
        let straight = run(&me, &track, goal);
        assert!(straight.pressed(Input::UP));
        assert!(!straight.pressed(Input::DOWN | Input::HANDBRAKE));
        for target in [
            [-10_000, 0, -10_000],
            [-10_000, 0, 0],
            [-10_000, 0, 10_000],
            [10_000, 0, 0],
        ] {
            let corner = run(&me, &track, DriveGoal { target, ..goal });
            assert!(corner.pressed(Input::UP));
            assert!(corner.pressed(if target[0] < 0 {
                Input::LEFT
            } else {
                Input::RIGHT
            }));
            assert!(!corner.pressed(Input::DOWN | Input::HANDBRAKE));
        }
    }
    #[test]
    fn stopped_driver_keeps_its_line_into_grid_traffic() {
        let mut me = observation();
        me.position = [0.0, 0.0, 760.0];
        me.pose.position = me.position;
        me.velocity = [0.0; 3];
        me.speed = 0.0;
        let mut other = observation();
        other.id = PlayerId(2);
        other.position = [350.0, 0.0, 380.0];
        other.pose.position = other.position;
        other.velocity = [0.0; 3];
        other.speed = 0.0;
        let cars = [me, other];
        let track = Track {
            trackers: vec![],
            ..Track::default()
        };

        let input = run_with_cars(&cars[0], &cars, &track, race_goal());

        assert!(input.pressed(Input::UP));
        assert!(!input.pressed(Input::LEFT | Input::RIGHT | Input::DOWN | Input::HANDBRAKE));
    }
    #[test]
    fn resource_run_ups_anticipate_the_outgoing_leg_without_skipping_race_gates() {
        let mut me = observation();
        me.position = [-1000.0, 0.0, 0.0];
        me.pose.position = me.position;
        me.pose.yaw = -45.0;
        me.velocity = [175.0, 0.0, -175.0];
        let track = Track {
            trackers: vec![],
            ..Track::default()
        };
        let path = DriveGoal {
            approach: Some([-3000, 0, 2000]),
            target: [0, 0, -1000],
            next: Some([0, 0, -5000]),
            speed_limit: None,
            kind: GoalKind::Race,
        };
        let straight = run(&me, &track, path);
        assert!(
            !straight.pressed(Input::LEFT | Input::RIGHT),
            "a required race gate keeps direct aiming"
        );
        for kind in [GoalKind::Repair(0), GoalKind::Power(0)] {
            let turn = run(&me, &track, DriveGoal { kind, ..path });
            assert!(
                turn.pressed(Input::LEFT),
                "start straightening for the run-up before its entry point: {kind:?}"
            );
            assert!(turn.pressed(Input::UP));
            let point = run(
                &me,
                &track,
                DriveGoal {
                    kind,
                    next: None,
                    ..path
                },
            );
            assert!(
                !point.pressed(Input::LEFT | Input::RIGHT),
                "a literal destination has no outgoing leg to preview"
            );
        }
    }

    #[test]
    fn traffic_path_identity_tracks_the_decision_not_a_moving_aim_point() {
        let me = observation();
        let track = Track::default();
        let sim = Simulation::new(track.clone());
        let snapshot = sim.snapshot();
        let index = super::super::perception::TrackIndex::new(&track);
        let ctx = Context {
            planning_lead: 0,
            prediction: None,
            me: &me,
            cars: std::slice::from_ref(&me),
            track: &track,
            index: &index,
            race: &snapshot.race,
            progress: &snapshot.cars[0].progress,
            hz: 120,
        };
        let goal = DriveGoal {
            approach: Some([0, 0, 1000]),
            ..race_goal()
        };
        let mut path = planning::Plan::new(&ctx, &Driving::default(), goal);
        path.traffic = Some(planning::TrafficGuidance {
            maneuver: planning::TrafficManeuver::Parallel,
            obstacle_corner: None,
        });
        let initial = PathKey::new(goal, &path);
        path.arrival = [350, -15000];
        assert_eq!(
            initial,
            PathKey::new(goal, &path),
            "following a moving lane is not a new static detour every tick"
        );
        path.traffic = Some(planning::TrafficGuidance {
            maneuver: planning::TrafficManeuver::Avoid(PlayerId(2)),
            obstacle_corner: None,
        });
        assert!(
            PathKey::urgent_change(initial, PathKey::new(goal, &path)),
            "an oncoming conflict still interrupts lane keeping"
        );
        path.traffic = Some(planning::TrafficGuidance {
            maneuver: planning::TrafficManeuver::Parallel,
            obstacle_corner: Some([500, -3000]),
        });
        assert!(
            PathKey::urgent_change(initial, PathKey::new(goal, &path)),
            "traffic must preserve changes to the underlying obstacle route"
        );
        path.traffic = None;
        assert!(
            PathKey::urgent_change(initial, PathKey::new(goal, &path)),
            "leaving traffic restores the underlying route"
        );
    }

    #[test]
    fn parallel_lane_holding_still_yields_to_oncoming_traffic() {
        let mut me = observation();
        me.position[0] = 400.0;
        me.pose.position = me.position;
        let mut parallel = observation();
        parallel.id = PlayerId(2);
        let track = Track {
            trackers: vec![],
            ..Track::default()
        };
        let goal = DriveGoal {
            approach: Some([0, 0, 1000]),
            ..race_goal()
        };
        let held = run_with_cars(&me, &[me.clone(), parallel.clone()], &track, goal);
        assert!(held.pressed(Input::UP));
        assert!(!held.pressed(Input::LEFT | Input::RIGHT));
        let mut incoming = observation();
        incoming.id = PlayerId(3);
        incoming.position = [400.0, 0.0, -1000.0];
        incoming.pose.yaw = 180.0;
        incoming.velocity = [0.0, 0.0, 250.0];
        let dodge = run_with_cars(&me, &[me.clone(), parallel, incoming], &track, goal);
        assert!(
            dodge.pressed(Input::RIGHT),
            "lane keeping must not hide an oncoming conflict"
        );
    }

    #[test]
    fn traffic_follows_slower_cars_and_dodges_oncoming_conflicts() {
        let me = observation();
        let track = Track {
            trackers: vec![],
            ..Track::default()
        };
        let baseline = run(&me, &track, race_goal());
        for velocity in [[0., 0., -300.], [250., 0., 0.]] {
            let mut other = observation();
            other.id = PlayerId(2);
            other.position = [0., 0., -1000.];
            other.velocity = velocity;
            assert_eq!(
                run_with_cars(&me, &[me.clone(), other.clone()], &track, race_goal()),
                baseline
            );
        }
        for velocity in [[0., 0., 0.], [0., 0., -100.]] {
            let mut leader = observation();
            leader.id = PlayerId(2);
            leader.position = [0., 0., -1000.];
            leader.velocity = velocity;
            let following = run_with_cars(&me, &[me.clone(), leader], &track, race_goal());
            assert!(
                following.pressed(Input::DOWN),
                "match a nearby leader instead of ramming it"
            );
            assert!(!following.pressed(Input::LEFT | Input::RIGHT));
        }
        let mut other = observation();
        other.id = PlayerId(2);
        other.position = [0., 0., -1000.];
        other.velocity = [0., 0., 250.];
        let dodge = run_with_cars(&me, &[me.clone(), other.clone()], &track, race_goal());
        assert!(dodge.pressed(Input::UP));
        assert!(dodge.pressed(Input::RIGHT));
        assert!(!dodge.pressed(Input::LEFT | Input::DOWN | Input::HANDBRAKE));
        // The opposing driver also chooses its own right, which is the other
        // side of the road in world coordinates.
        other.pose.yaw = 180.;
        let reciprocal = run_with_cars(
            &other,
            &[me.clone(), other.clone()],
            &track,
            DriveGoal {
                approach: None,
                target: [0, 0, 10_000],
                ..race_goal()
            },
        );
        assert!(reciprocal.pressed(Input::RIGHT));
        assert!(reciprocal.pressed(Input::UP));
        let attack = DriveGoal {
            approach: None,
            kind: GoalKind::Combat(other.id),
            ..race_goal()
        };
        assert_eq!(
            run_with_cars(&me, &[me.clone(), other.clone()], &track, attack),
            baseline
        );
        for position in [
            [2000., 0., -1000.],
            [0., 1000., -1000.],
            [0., 0., -100_000.],
        ] {
            other.position = position;
            assert_eq!(
                run_with_cars(&me, &[me.clone(), other.clone()], &track, race_goal()),
                baseline
            );
        }
    }
    #[test]
    fn blocked_lookahead_brakes_for_distance_instead_of_stopping_immediately() {
        let mut me = observation();
        let goal = race_goal();
        let mut profile = Profile::advanced_racer();
        let Controller::Drive(driving) = profile.controllers.last_mut().unwrap() else {
            panic!("driver");
        };
        driving
            .policies
            .push(crate::ai::config::DrivingPolicy::Obstacles(
                crate::ai::config::Obstacles::default(),
            ));
        let avoid = |me: &Observation, track: &Track| {
            run_with_profile(me, std::slice::from_ref(me), track, goal, &profile)
        };
        // Every probe is blocked by this corridor, but its end is still farther
        // away than our stopping distance. Do not stop on seeing a distant wall.
        let corridor = Track {
            trackers: vec![
                Tracker {
                    source_object: None,
                    x: 0,
                    y: 0,
                    z: 5000,
                    radx: 10_000,
                    rady: 1000,
                    radz: 100,
                    xy: 0,
                    zy: 90,
                    skid: 0,
                    damage: 3,
                    notwall: false,
                },
                Tracker {
                    source_object: None,
                    x: -700,
                    y: 0,
                    z: 0,
                    radx: 100,
                    rady: 1000,
                    radz: 10_000,
                    xy: -90,
                    zy: 0,
                    skid: 0,
                    damage: 3,
                    notwall: false,
                },
                Tracker {
                    source_object: None,
                    x: 700,
                    y: 0,
                    z: 0,
                    radx: 100,
                    rady: 1000,
                    radz: 10_000,
                    xy: 90,
                    zy: 0,
                    skid: 0,
                    damage: 3,
                    notwall: false,
                },
            ],
            ..Track::default()
        };
        let approaching = avoid(&me, &corridor);
        assert!(
            approaching.pressed(Input::UP),
            "distant corridor wall: {approaching:?}"
        );
        me.position[2] = -4500.;
        me.pose.position = me.position;
        let imminent = avoid(&me, &corridor);
        assert!(
            imminent.pressed(Input::DOWN),
            "must still brake for an imminent wall: {imminent:?}"
        );
    }
    #[test]
    fn cached_path_expires_on_goal_leg_change_and_airborne_suspension() {
        use crate::{
            ai::{Contact, TrackIndex},
            car::CarDefinition,
            definition::RaceDefinition,
        };
        let definition =
            RaceDefinition::new(Track::default(), vec![CarDefinition::tornado()], 0).unwrap();
        let sim = Simulation::from_definition(&definition);
        let state = sim.snapshot();
        let mut observation = observation();
        observation.contact.wheel_support = true;
        let index = TrackIndex::new(definition.track());
        let race = crate::rules::RaceState::default();
        let ctx = Context {
            planning_lead: 0,
            prediction: None,
            me: &observation,
            cars: std::slice::from_ref(&observation),
            track: definition.track(),
            index: &index,
            race: &race,
            progress: &state.cars[0].progress,
            hz: 120,
        };
        let config = Driving::default();
        let goal = DriveGoal {
            approach: None,
            target: [0, 0, 5000],
            kind: GoalKind::Race,
            next: None,
            speed_limit: None,
        };
        let mut memory = DrivingMemory::new(&config);
        memory.observe(&ctx, &config, Some(goal));
        memory.last_target = Some([1000, 3000]);
        memory.observe(&ctx, &config, Some(goal));
        assert_eq!(memory.target_for(&ctx, Some(goal)), Some([1000, 3000]));
        let mut progressed = state.cars[0].progress.clone();
        progressed.next_checkpoint += 1;
        let next_leg = Context {
            progress: &progressed,
            ..ctx
        };
        assert_eq!(memory.target_for(&next_leg, Some(goal)), None);
        memory.observe(&next_leg, &config, Some(goal));
        assert_eq!(memory.last_target, None);
        memory.last_target = Some([2000, 3000]);
        let repair = DriveGoal {
            approach: None,
            kind: GoalKind::Repair(0),
            ..goal
        };
        memory.observe(&next_leg, &config, Some(repair));
        assert_eq!(memory.last_target, None);
        memory.last_target = Some([3000, 3000]);
        let airborne = Observation {
            contact: Contact::default(),
            ..observation.clone()
        };
        memory.observe(
            &Context {
                me: &airborne,
                ..next_leg
            },
            &config,
            Some(repair),
        );
        assert_eq!(memory.target_for(&next_leg, Some(repair)), None);
    }

    #[test]
    fn navigation_progress_measures_the_owned_detour_instead_of_its_chord() {
        let mut sim = Simulation::default();
        sim.step([Input::NEUTRAL; 2]);
        let state = sim.snapshot();
        let mut me = sim.ai_observations()[0].clone();
        me.position = [0.0; 3];
        me.contact.wheel_support = true;
        let track = Track::default();
        let index = crate::ai::perception::TrackIndex::new(&track);
        let ctx = Context {
            planning_lead: 0,
            prediction: None,
            me: &me,
            cars: &[],
            track: &track,
            index: &index,
            hz: 120,
            progress: &state.cars[0].progress,
            race: &state.race,
        };
        let goal = DriveGoal {
            kind: GoalKind::Repair(0),
            approach: None,
            target: [-2000, 0, 0],
            next: None,
            speed_limit: None,
        };
        let config = Driving::default();
        let mut memory = DrivingMemory::new(&config);
        memory.observe(&ctx, &config, Some(goal));
        memory.last_target = Some([0, -1000]);
        memory.policies = vec![planning::PolicyMemory::Obstacles {
            blocked: false,
            waypoint: Some(planning::RouteSegment {
                origin: [0, 0],
                corners: [[0, -1000], [-2000, -1000]],
                clearance: 0,
            }),
        }];
        let before = memory.remaining_distance(&ctx, goal).unwrap();
        let farther_from_goal = Observation {
            position: [0.0, 0.0, -1000.0],
            ..me.clone()
        };
        let moved = Context {
            me: &farther_from_goal,
            ..ctx
        };
        assert!(
            crate::ai::distance(farther_from_goal.position, [-2000.0, 0.0])
                > crate::ai::distance(me.position, [-2000.0, 0.0])
        );
        assert!((before - 4000.0).abs() < 0.001);
        assert!((memory.remaining_distance(&moved, goal).unwrap() - 3000.0).abs() < 0.001);
        assert_eq!(
            memory.remaining_distance(
                &moved,
                DriveGoal {
                    kind: GoalKind::Race,
                    ..goal
                }
            ),
            None
        );
        memory.owner = None;
        assert_eq!(memory.remaining_distance(&moved, goal), None);
    }
}

#[cfg(test)]
mod proposal_tests;
