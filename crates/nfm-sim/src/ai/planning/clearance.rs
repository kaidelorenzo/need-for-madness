//! Real-physics clearance qualification for live driving, never nested in route validation.
use super::{Context, Driving, Plan};
use crate::{forecast::MotionForecast, input::Input};

pub(in crate::ai) struct Qualification {
    pub endpoint: [f32; 3],
    pub checked: Option<crate::ai::execution::Execution>,
}
#[cfg(test)]
pub(in crate::ai) fn endpoint(
    ctx: &Context<'_>,
    driving: &Driving,
    horizon_ms: u16,
    plan: &Plan,
) -> Option<[f32; 3]> {
    qualify(ctx, driving, horizon_ms, plan).map(|q| q.endpoint)
}
pub(in crate::ai) fn qualify(
    ctx: &Context<'_>,
    driving: &Driving,
    horizon_ms: u16,
    plan: &Plan,
) -> Option<Qualification> {
    let reference = driving
        .prediction
        .as_ref()
        .is_some_and(|p| p.model == crate::ai::config::GroundModel::Physics);
    let slope = ctx
        .geometry()
        .surface_below(ctx.me.position)
        .is_some_and(|s| s.normal[0] != 0.0 || s.normal[2] != 0.0);
    let delta = [
        plan.target[0] as f32 - ctx.me.position[0],
        plan.target[1] as f32 - ctx.me.position[2],
    ];
    let length = delta[0].hypot(delta[1]);
    let reach = ctx.me.max_speed().max(ctx.me.speed.abs())
        * crate::race::LEGACY_UPDATES_PER_SECOND
        * f32::from(horizon_ms)
        / 1000.0;
    let fraction = (reach / length.max(1.0)).min(1.0);
    let end = [
        ctx.me.position[0] + delta[0] * fraction,
        ctx.me.position[1],
        ctx.me.position[2] + delta[1] * fraction,
    ];
    let incline = ctx
        .geometry()
        .incline_between(ctx.me.position, end, ctx.me.radius);
    if !reference && ctx.me.contact.wheel_support && !slope && !incline {
        return crate::ai::lookahead::planar::feedback_endpoint(ctx, driving, horizon_ms, plan)
            .map(|endpoint| Qualification {
                endpoint,
                checked: None,
            });
    }
    let mut forecast = ctx.forecast()?;
    let commands = advance(
        ctx,
        driving,
        plan,
        &mut forecast,
        super::super::ticks(horizon_ms, ctx.hz) as usize,
    )?;
    Some(Qualification {
        endpoint: forecast.position(),
        checked: crate::ai::execution::Execution::new(commands),
    })
}
fn advance(
    ctx: &Context<'_>,
    driving: &Driving,
    plan: &Plan,
    forecast: &mut MotionForecast<'_>,
    steps: usize,
) -> Option<Vec<crate::ai::execution::Command>> {
    let mut work = crate::ai::diagnostics::WorkSpan::new(
        tracing::trace_span!(target: crate::ai::diagnostics::TARGET, "clearance", plan=?plan, tick=ctx.progress.elapsed_ticks, player=ctx.me.id.0, steps=tracing::field::Empty, outcome=tracing::field::Empty),
    );
    let damage = ctx.prediction?.dynamics.hitmag;
    let retain = driving
        .prediction
        .as_ref()
        .filter(|p| p.model == crate::ai::config::GroundModel::Planar)
        .map_or(0, |p| {
            crate::ai::schedule::next_in(
                ctx,
                crate::ai::ticks(p.replan_ms, ctx.hz),
                crate::ai::schedule::Check::Driving,
            )
        });
    let mut commands = Vec::new();
    for tick in 0..steps {
        let previous = forecast.position();
        let car = ctx.me.with_motion(forecast);
        let input = control(&car, driving, plan);
        if tick < retain as usize {
            commands.push(crate::ai::execution::Command {
                input,
                motion: forecast.source().key(),
                checkpoint: ctx.progress.next_checkpoint,
                lap: ctx.progress.completed_laps,
            });
        }
        work.step();
        forecast.step(input);
        if let Err(reason) = safe_step(ctx, forecast, previous, damage) {
            tracing::Span::current().record("outcome", reason);
            return None;
        }
    }
    tracing::Span::current().record("outcome", "safe");
    Some(commands)
}
pub(in crate::ai) fn control(
    car: &crate::ai::Observation,
    driving: &Driving,
    plan: &Plan,
) -> Input {
    // A local steering target is a point on a path, not a place to turn around.
    // Continue along the outgoing leg once the incoming corner plane is crossed.
    // Literal destinations with no outgoing leg retain their point feedback.
    let incoming = std::array::from_fn::<_, 2, _>(|axis| {
        f64::from(plan.arrival[axis]) - f64::from(plan.origin[axis])
    });
    let position = [car.position[0], car.position[2]];
    let along = (0..2)
        .map(|axis| (f64::from(position[axis]) - f64::from(plan.arrival[axis])) * incoming[axis])
        .sum::<f64>();
    let target = plan
        .next
        .filter(|_| incoming.iter().any(|v| v.abs() > 0.0) && along >= 0.0)
        .unwrap_or(plan.target);
    super::super::motion::drive(
        car,
        target,
        plan.speed,
        driving.steering_deadzone,
        plan.handbrake,
    )
}
fn safe_step(
    ctx: &Context<'_>,
    forecast: &MotionForecast<'_>,
    previous: [f32; 3],
    damage: i32,
) -> Result<(), &'static str> {
    if forecast.wall_contact() {
        return Err("wall_contact");
    }
    if ctx
        .geometry()
        .wall_clearance(previous, forecast.position(), ctx.me.radius)
        .is_some()
    {
        return Err("swept_wall");
    }
    if forecast.dynamics().hitmag > damage {
        return Err("damage");
    }
    if forecast.dynamics().capsized {
        return Err("capsized");
    }
    if forecast.dynamics().is_destroyed() {
        return Err("destroyed");
    }
    Ok(())
}

#[cfg(test)]
mod tests;
