//! A checked ground/air route ends only after the gate and a settled upright landing.
use super::{Context, FlightState, StuntMemory, Stunts, input, ticks};
use crate::{
    ai::{
        config::{Driving, Racing},
        driving,
        execution::{Command, Execution},
        navigation,
    },
    input::Input,
};

#[derive(Clone, Copy)]
pub(in crate::ai) struct Controllers<'a> {
    pub racing: &'a Racing,
    pub driving: &'a Driving,
}
impl Controllers<'_> {
    pub(in crate::ai) fn period(self, hz: u32) -> u32 {
        ticks(
            self.driving
                .prediction
                .as_ref()
                .map_or(super::lift::PREPARE_MS, |p| p.replan_ms),
            hz,
        )
    }
}
#[derive(Debug)]
pub(super) enum Failure {
    Bypass,
    Unsafe,
    Horizon,
}
/// Motion and controls already simulated by a candidate maneuver.
#[derive(Clone)]
pub(super) struct Prefix<'a> {
    pub forecast: crate::forecast::MotionForecast<'a>,
    pub progress: crate::race::Progress,
    pub commands: Vec<Command>,
}
impl<'a> Prefix<'a> {
    fn new(ctx: &Context<'_>, forecast: crate::forecast::MotionForecast<'a>) -> Self {
        Self {
            forecast,
            progress: ctx.progress.clone(),
            commands: Vec::new(),
        }
    }
}
struct Candidate {
    commands: Vec<Command>,
    damage: i32,
    gate_tick: u32,
}
impl Candidate {
    fn better(&self, other: &Self) -> bool {
        (self.damage, self.gate_tick, self.commands.len())
            < (other.damage, other.gate_tick, other.commands.len())
    }
}

#[allow(
    clippy::too_many_lines,
    reason = "Keep bounded navigation search and its trace in one scope"
)]
pub(super) fn plan(
    ctx: &Context<'_>,
    config: &Stunts,
    controllers: Controllers<'_>,
    memory: &StuntMemory,
    baseline: Input,
) -> Option<Execution> {
    let search = tracing::trace_span!(
        target: crate::ai::diagnostics::TARGET,
        "flight_search",
        kind="navigation",
        player=ctx.me.id.0,
        tick=ctx.progress.elapsed_ticks,
        hz=ctx.hz,
        accepted=false,
        reason=tracing::field::Empty,
    );
    let _search = search.enter();
    let initial = ctx.forecast()?;
    let horizon = ticks(
        config
            .max_maneuver_ms
            .saturating_mul(u16::from(config.max_maneuvers))
            .saturating_add(1000)
            .min(8000),
        ctx.hz,
    );
    let baseline_result =
        tracing::trace_span!(target: crate::ai::diagnostics::TARGET,"baseline_route").in_scope(
            || {
                follow(
                    ctx,
                    config,
                    controllers,
                    memory,
                    Prefix::new(ctx, initial.clone()),
                    Some((baseline, 1)),
                    horizon,
                )
            },
        );
    search.record(
        "reason",
        match &baseline_result {
            Ok(_) => "baseline_safe",
            Err(Failure::Horizon) => "baseline_horizon",
            Err(Failure::Unsafe) => "baseline_unsafe",
            Err(Failure::Bypass) => "bypass",
        },
    );
    if !matches!(baseline_result, Err(Failure::Bypass)) {
        return None;
    }
    let period = controllers.period(ctx.hz);
    let max_hold = ticks(config.max_maneuver_ms, ctx.hz).min(horizon);
    let mut holds = vec![1, period.max(1)];
    while let Some(next) = holds.last().and_then(|n| n.checked_mul(2)) {
        if next >= max_hold {
            break;
        }
        holds.push(next);
    }
    holds.push(max_hold);
    holds.sort_unstable();
    holds.dedup();
    let mut best: Option<Candidate> = None;
    for hold in holds {
        for buttons in [
            0,
            Input::UP,
            Input::DOWN,
            Input::UP | Input::DOWN,
            Input::LEFT,
            Input::RIGHT,
            Input::UP | Input::LEFT,
            Input::UP | Input::RIGHT,
            Input::DOWN | Input::LEFT,
            Input::DOWN | Input::RIGHT,
            Input::UP | Input::DOWN | Input::LEFT,
            Input::UP | Input::DOWN | Input::RIGHT,
        ] {
            if buttons & (Input::LEFT | Input::RIGHT) != 0
                && !config.maneuvers.iter().any(|maneuver| maneuver.roll())
            {
                continue;
            }
            let control = input(Input::HANDBRAKE | buttons);
            if let Ok(candidate) = follow(
                ctx,
                config,
                controllers,
                memory,
                Prefix::new(ctx, initial.clone()),
                Some((control, hold)),
                horizon,
            ) && best
                .as_ref()
                .is_none_or(|previous| candidate.better(previous))
            {
                best = Some(candidate);
            }
        }
    }
    let best = best?;
    let result = Execution::new(best.commands);
    search.record("accepted", result.is_some());
    result
}

pub(super) fn continue_after_landing(
    ctx: &Context<'_>,
    config: &Stunts,
    controllers: Controllers<'_>,
    memory: &StuntMemory,
    prefix: Prefix<'_>,
    horizon: u32,
) -> Result<Execution, Failure> {
    let _continuation =
        tracing::trace_span!(target: crate::ai::diagnostics::TARGET,"continuation").entered();
    let candidate = follow(ctx, config, controllers, memory, prefix, None, horizon)?;
    Execution::new(candidate.commands).ok_or(Failure::Horizon)
}

fn follow(
    ctx: &Context<'_>,
    config: &Stunts,
    controllers: Controllers<'_>,
    memory: &StuntMemory,
    prefix: Prefix<'_>,
    pulse: Option<(Input, u32)>,
    horizon: u32,
) -> Result<Candidate, Failure> {
    // A route already advances the exact solver. Propose controls without
    // forecasting inside that forecast; try a geometric detour only if needed.
    let direct = validate(
        ctx,
        config,
        controllers,
        memory,
        prefix.clone(),
        pulse,
        horizon,
        false,
    );
    if matches!(direct, Err(Failure::Unsafe | Failure::Bypass))
        && let Ok(detour) = validate(
            ctx,
            config,
            controllers,
            memory,
            prefix,
            pulse,
            horizon,
            true,
        )
    {
        return Ok(detour);
    }
    direct
}

#[allow(
    clippy::too_many_arguments,
    reason = "One bounded validator owns candidate controls, progress and physics"
)]
fn validate(
    ctx: &Context<'_>,
    config: &Stunts,
    controllers: Controllers<'_>,
    memory: &StuntMemory,
    prefix: Prefix<'_>,
    pulse: Option<(Input, u32)>,
    horizon: u32,
    detour: bool,
) -> Result<Candidate, Failure> {
    let mut work = crate::ai::diagnostics::WorkSpan::new(
        tracing::trace_span!(target: crate::ai::diagnostics::TARGET,"route_follow",steps=tracing::field::Empty),
    );
    let Prefix {
        mut forecast,
        mut progress,
        mut commands,
    } = prefix;
    let owner = (ctx.progress.completed_laps, ctx.progress.next_checkpoint);
    let mut landing = memory.clone();
    landing.route = None;
    landing.maneuver = None;
    landing.flight = FlightState::Done;
    landing.attempted = true;
    landing.landing = true;
    let mut drive = driving::Proposal::new(controllers.driving, detour);
    let mut gate_tick = ((progress.completed_laps, progress.next_checkpoint) != owner).then_some(0);

    let mut passage = super::super::checkpoint::Passage::on_track(
        ctx,
        ctx.track
            .next_checkpoint(ctx.progress)
            .ok_or(Failure::Horizon)?,
        forecast.body(),
    );
    for tick in 0..horizon {
        let mut car = ctx.me.with_motion(&forecast);
        car.route = ctx
            .geometry()
            .project(car.position, car.pose.yaw, &progress);
        let predicted = Context {
            prediction: Some(forecast.source()),
            me: &car,
            progress: &progress,
            ..*ctx
        };
        let goal = navigation::goal(&predicted, controllers.racing);
        landing.observe(&predicted);
        // Complete this candidate without recursively planning new scoring maneuvers.
        landing.started = config.max_maneuvers;
        let control = if progress.finished_at.is_some() {
            Input::NEUTRAL
        } else if !car.contact.supported()
            && let Some((pulse, hold)) = pulse
            && tick < hold
        {
            pulse
        } else if car.contact.supported() {
            tracing::trace_span!(target: crate::ai::diagnostics::TARGET,"ground_control")
                .in_scope(|| drive.control(&predicted, controllers.driving, goal))
        } else {
            landing
                .control_inner(&predicted, config, Some(goal))
                .unwrap_or(Input::NEUTRAL)
        };
        commands.push(Command {
            input: control,
            motion: forecast.source().key(),
            checkpoint: progress.next_checkpoint,
            lap: progress.completed_laps,
        });
        // The same progress step/order as the live schedule; these are private
        // hypothetical credits, never writes to the real race.
        let frame = progress.elapsed_ticks;
        work.step();
        forecast.step_race(control, &mut progress, frame);
        let damage = forecast
            .dynamics()
            .hitmag
            .saturating_sub(ctx.prediction.ok_or(Failure::Horizon)?.dynamics.hitmag);
        if gate_tick.is_none() && passage.misses(ctx, &forecast) {
            return Err(Failure::Bypass);
        }
        if forecast.wall_contact()
            || forecast.dynamics().is_destroyed()
            || i64::from(damage) * 100
                > i64::from(car.handling.maxmag) * i64::from(config.max_landing_damage_percent)
        {
            return Err(Failure::Unsafe);
        }
        if (progress.completed_laps, progress.next_checkpoint) != owner {
            gate_tick.get_or_insert(tick);
        }
        let settled = forecast.dynamics().mtouch
            && forecast.dynamics().trcnt == 10
            && !forecast.dynamics().capsized;
        if gate_tick.is_some() && settled {
            return Ok(Candidate {
                commands,
                damage,
                gate_tick: gate_tick.ok_or(Failure::Horizon)?,
            });
        }
    }
    Err(Failure::Horizon)
}

#[cfg(test)]
mod tests;
