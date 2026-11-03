//! Real-physics clearance qualification for live driving, never nested in route validation.
use super::{Context, Driving, Plan};
use crate::{forecast::MotionForecast, input::Input};

pub(in crate::ai) fn endpoint(
    ctx: &Context<'_>,
    driving: &Driving,
    horizon_ms: u16,
    plan: &Plan,
) -> Option<[f32; 3]> {
    let mut forecast = ctx.forecast()?;
    advance(
        ctx,
        driving,
        plan,
        &mut forecast,
        super::super::ticks(horizon_ms, ctx.hz) as usize,
    )?;
    Some(forecast.position())
}
fn advance(
    ctx: &Context<'_>,
    driving: &Driving,
    plan: &Plan,
    forecast: &mut MotionForecast<'_>,
    steps: usize,
) -> Option<()> {
    let mut work = crate::ai::diagnostics::WorkSpan::new(
        tracing::trace_span!(target: crate::ai::diagnostics::TARGET, "clearance", steps=tracing::field::Empty),
    );
    let damage = ctx.prediction?.dynamics.hitmag;
    for _ in 0..steps {
        let previous = forecast.position();
        let car = ctx.me.with_motion(forecast);
        let input = control(&car, driving, plan);
        work.step();
        forecast.step(input);
        if !safe_step(ctx, forecast, previous, damage) {
            return None;
        }
    }
    Some(())
}
fn control(car: &crate::ai::Observation, driving: &Driving, plan: &Plan) -> Input {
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
) -> bool {
    !forecast.wall_contact()
        && ctx
            .geometry()
            .wall_clearance(previous, forecast.position(), ctx.me.radius)
            .is_none()
        && forecast.dynamics().hitmag <= damage
        && !forecast.dynamics().capsized
        && !forecast.dynamics().is_destroyed()
}

#[cfg(test)]
mod tests;
