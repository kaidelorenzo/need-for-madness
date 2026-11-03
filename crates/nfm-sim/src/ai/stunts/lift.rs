//! Admit maneuvers using actual coupled motion, including lift from Down.
//! Optional preparation can buy airtime; only source-awarded landing power counts.
use super::{Context, DriveGoal, FlightState, Input, Maneuver, StuntMemory, Stunts, input, ticks};
pub(super) const PREPARE_MS: u16 = 250;
pub(super) struct FlightPlan {
    pub maneuver: Maneuver,
    pub preparation: Option<Input>,
    pub route: Option<super::super::execution::Execution>,
}
#[derive(Clone, Copy)]
struct Outcome {
    power: f32,
    reserve: f32,
    damage: i32,
    progress: f64,
    ticks: u32,
}
impl Outcome {
    fn better(self, other: Self) -> bool {
        self.power
            .total_cmp(&other.power)
            .then_with(|| self.reserve.total_cmp(&other.reserve))
            .then_with(|| other.damage.cmp(&self.damage))
            .then_with(|| self.progress.total_cmp(&other.progress))
            .then_with(|| other.ticks.cmp(&self.ticks))
            .is_gt()
    }
}
pub(super) fn plan(
    ctx: &Context<'_>,
    config: &Stunts,
    goal: Option<DriveGoal>,
    corridor: Option<u16>,
    memory: &StuntMemory,
    checkpoint: Option<&crate::race::Checkpoint>,
    controllers: Option<super::route::Controllers<'_>>,
) -> Option<FlightPlan> {
    let initial = ctx.forecast()?;
    let duration = ticks(PREPARE_MS, ctx.hz);
    let horizon = ticks(
        config
            .max_maneuver_ms
            .saturating_mul(u16::from(config.max_maneuvers))
            .saturating_add(1000)
            .min(8000),
        ctx.hz,
    );
    let start = match config.selection {
        super::super::config::ManeuverSelection::Cycle => memory.next,
        super::super::config::ManeuverSelection::Ordered
        | super::super::config::ManeuverSelection::Reward => 0,
    };
    let navigation = ctx
        .geometry()
        .landing(ctx.me)
        .and_then(|landing| super::navigation::maneuver(ctx, config, goal, landing));
    let mut best_plan = None;
    let mut best_outcome: Option<Outcome> = None;
    // A navigation suggestion may already occur in the configured repertoire.
    // Failed trials also simulate motion; do not run them twice.
    for maneuver in super::super::distinct(
        navigation.into_iter().chain(
            (0..config.maneuvers.len())
                .map(|offset| config.maneuvers[(start + offset) % config.maneuvers.len()]),
        ),
    ) {
        let mut best = None;
        let mut chosen = None;
        for preparation in [
            None,
            Some(input(Input::HANDBRAKE | Input::UP | Input::DOWN)),
            Some(input(Input::HANDBRAKE | Input::DOWN)),
            Some(input(Input::HANDBRAKE | Input::UP)),
        ] {
            if let Some((candidate, route)) = rollout(
                ctx,
                config,
                goal,
                corridor,
                memory,
                initial.clone(),
                maneuver,
                preparation,
                duration,
                horizon,
                checkpoint,
                controllers,
            ) && (candidate.power > ctx.me.power
                || candidate.reserve > ctx.me.power_reserve_seconds
                || navigation == Some(maneuver))
                && best.is_none_or(|current| candidate.better(current))
            {
                best = Some(candidate);
                chosen = Some(FlightPlan {
                    maneuver,
                    preparation,
                    route,
                });
            }
        }
        // Keep the profile's ordered/cycling preference and lane correction priority.
        if let Some(outcome) = best {
            if navigation == Some(maneuver)
                || config.selection != super::super::config::ManeuverSelection::Reward
            {
                return chosen;
            }
            if best_outcome.is_none_or(|previous| outcome.better(previous)) {
                best_outcome = Some(outcome);
                best_plan = chosen;
            }
        }
    }
    best_plan
}
#[allow(clippy::too_many_arguments)] // Finite policy rollout, with no recursive planning.
fn rollout(
    ctx: &Context<'_>,
    config: &Stunts,
    goal: Option<DriveGoal>,
    corridor: Option<u16>,
    memory: &StuntMemory,
    mut forecast: crate::forecast::MotionForecast<'_>,
    maneuver: Maneuver,
    preparation: Option<Input>,
    duration: u32,
    horizon: u32,
    checkpoint: Option<&crate::race::Checkpoint>,
    controllers: Option<super::route::Controllers<'_>>,
) -> Option<(Outcome, Option<super::super::execution::Execution>)> {
    let mut progress = ctx.progress.clone();
    let mut commands = Vec::new();
    let mut controller = memory.clone();
    let mut gate = checkpoint
        .map(|gate| super::super::checkpoint::Passage::on_track(ctx, gate, forecast.body()));
    let mut started = false;
    for tick in 0..horizon {
        let mut observation = ctx.me.with_motion(&forecast);
        observation.route =
            ctx.geometry()
                .project(observation.position, observation.pose.yaw, &progress);
        let predicted = Context {
            prediction: None,
            me: &observation,
            progress: &progress,
            ..*ctx
        };
        if tick > 0 {
            controller.observe(&predicted);
        }
        let control = if progress.finished_at.is_some() {
            Input::NEUTRAL
        } else if tick < duration
            && let Some(control) = preparation
        {
            control
        } else {
            if !started {
                controller.begin(&predicted, config, maneuver, config.max_maneuver_ms);
                controller.flight = FlightState::Committed {
                    damage: ctx.prediction?.dynamics.hitmag,
                };
                started = true;
            }
            controller
                .control_inner(&predicted, config, goal)
                .unwrap_or(Input::NEUTRAL)
        };
        commands.push(super::super::execution::Command {
            input: control,
            motion: forecast.source().key(),
            checkpoint: progress.next_checkpoint,
            lap: progress.completed_laps,
        });
        forecast.step_race(
            control,
            &mut progress,
            ctx.progress.elapsed_ticks.saturating_add(tick),
        );
        if gate
            .as_mut()
            .is_some_and(|gate| gate.misses(ctx, &forecast))
        {
            return None;
        }
        if forecast.wall_contact()
            || (i64::from(forecast.dynamics().hitmag) - i64::from(ctx.prediction?.dynamics.hitmag))
                * 100
                > i64::from(ctx.me.handling.maxmag) * i64::from(config.max_landing_damage_percent)
            || forecast.dynamics().is_destroyed()
        {
            return None;
        }
        if forecast.dynamics().mtouch && forecast.dynamics().trcnt == 10 {
            let outcome = landing_outcome(
                ctx,
                &forecast,
                goal,
                corridor,
                tick + 1,
                observation.pose.yaw,
            )?;
            let route = if checkpoint.is_some()
                && let Some(controllers) = controllers
            {
                match super::route::continue_after_landing(
                    ctx,
                    config,
                    controllers,
                    memory,
                    super::route::Prefix {
                        forecast,
                        progress,
                        commands,
                    },
                    horizon - tick - 1,
                ) {
                    Ok(route) => Some(route),
                    Err(super::route::Failure::Horizon) => None,
                    Err(super::route::Failure::Bypass | super::route::Failure::Unsafe) => {
                        return None;
                    }
                }
            } else {
                None
            };
            return Some((outcome, route));
        }
    }
    None
}

fn landing_outcome(
    ctx: &Context<'_>,
    forecast: &crate::forecast::MotionForecast<'_>,
    goal: Option<DriveGoal>,
    corridor: Option<u16>,
    elapsed: u32,
    heading: f32,
) -> Option<Outcome> {
    if forecast.dynamics().capsized {
        return None;
    }
    let p = forecast.position();
    let route_distance = if let Some(route) = ctx.geometry().project(p, heading, ctx.progress) {
        // A power award is not useful if the flight abandons the
        // racing corridor. When already displaced, allow a landing
        // which improves that displacement rather than demanding an
        // immediately perfect return to the road.
        if goal.is_some_and(|g| {
            matches!(
                g.kind,
                super::super::GoalKind::Race | super::super::GoalKind::Power(_)
            )
        }) && corridor.is_some_and(|width| {
            let initial_offset = ctx.me.route.map_or(0.0, |p| p.lateral_offset.abs());
            route.lateral_offset.abs() > f32::from(width).max(initial_offset)
        }) {
            return None;
        }
        f64::from(route.distance - route.lateral_offset.abs())
    } else if let Some(goal) = goal {
        -super::super::distance(p, [goal.target[0] as f32, goal.target[2] as f32])
    } else {
        0.0
    };
    Some(Outcome {
        power: forecast.dynamics().power,
        damage: forecast
            .dynamics()
            .hitmag
            .saturating_sub(ctx.prediction?.dynamics.hitmag),
        reserve: (forecast.dynamics().xtpower as f32
            - forecast.integration().power_boost_remainder)
            .max(0.0)
            / crate::race::LEGACY_UPDATES_PER_SECOND,
        progress: route_distance,
        ticks: elapsed,
    })
}
