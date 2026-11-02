//! Admit maneuvers using actual coupled motion, including lift from Down.
//! Optional preparation can buy airtime; only source-awarded landing power counts.
use super::{Context, DriveGoal, FlightState, Input, Maneuver, StuntMemory, Stunts, input, ticks};
pub(super) const PREPARE_MS: u16 = 250;
pub(super) struct FlightPlan {
    pub maneuver: Maneuver,
    pub preparation: Option<Input>,
}
#[derive(Clone, Copy)]
struct Outcome {
    power: f32,
    progress: f64,
    ticks: u32,
}
impl Outcome {
    fn better(self, other: Self) -> bool {
        self.power
            .total_cmp(&other.power)
            .then_with(|| self.progress.total_cmp(&other.progress))
            .then_with(|| other.ticks.cmp(&self.ticks))
            .is_gt()
    }
}
pub(super) fn plan(
    ctx: &Context<'_>,
    config: &Stunts,
    goal: Option<DriveGoal>,
    memory: &StuntMemory,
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
        super::super::config::ManeuverSelection::Ordered => 0,
    };
    let navigation = ctx
        .geometry()
        .landing(ctx.me)
        .and_then(|landing| super::navigation::maneuver(ctx, config, goal, landing));
    for maneuver in navigation.into_iter().chain(
        (0..config.maneuvers.len())
            .map(|offset| config.maneuvers[(start + offset) % config.maneuvers.len()]),
    ) {
        let mut best = None;
        let mut chosen = None;
        for preparation in [
            None,
            Some(input(Input::HANDBRAKE | Input::UP | Input::DOWN)),
        ] {
            if let Some(candidate) = rollout(
                ctx,
                config,
                goal,
                memory,
                initial.clone(),
                maneuver,
                preparation,
                duration,
                horizon,
            ) && candidate.power > ctx.me.power
                && best.is_none_or(|current| candidate.better(current))
            {
                best = Some(candidate);
                chosen = Some(FlightPlan {
                    maneuver,
                    preparation,
                });
            }
        }
        // Keep the profile's ordered/cycling preference and lane correction priority.
        if chosen.is_some() {
            return chosen;
        }
    }
    None
}
#[allow(clippy::too_many_arguments)] // Finite policy rollout, with no recursive planning.
fn rollout(
    ctx: &Context<'_>,
    config: &Stunts,
    goal: Option<DriveGoal>,
    memory: &StuntMemory,
    mut forecast: crate::forecast::MotionForecast<'_>,
    maneuver: Maneuver,
    preparation: Option<Input>,
    duration: u32,
    horizon: u32,
) -> Option<Outcome> {
    let mut controller = memory.clone();
    let mut started = false;
    for tick in 0..horizon {
        let mut observation = ctx.me.with_motion(&forecast);
        observation.route =
            ctx.geometry()
                .project(observation.position, observation.pose.yaw, ctx.progress);
        let predicted = Context {
            prediction: None,
            me: &observation,
            ..*ctx
        };
        if tick > 0 {
            controller.observe(&predicted);
        }
        let control = if tick < duration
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
        forecast.step(control);
        if forecast.wall_contact()
            || forecast.dynamics().hitmag > ctx.prediction?.dynamics.hitmag
            || forecast.dynamics().is_destroyed()
        {
            return None;
        }
        if forecast.dynamics().mtouch && forecast.dynamics().trcnt == 10 {
            if forecast.dynamics().capsized {
                return None;
            }
            let p = forecast.position();
            let progress = if let Some(route) =
                ctx.geometry()
                    .project(p, observation.pose.yaw, ctx.progress)
            {
                f64::from(route.distance - route.lateral_offset.abs())
            } else if let Some(goal) = goal {
                -super::super::distance(p, [goal.target[0] as f32, goal.target[2] as f32])
            } else {
                0.0
            };
            return Some(Outcome {
                power: forecast.dynamics().power,
                progress,
                ticks: tick + 1,
            });
        }
    }
    None
}
