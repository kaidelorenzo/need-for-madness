//! Optional slip countersteering and handbrake turns for aggressive driver profiles.
use super::{Context, Plan};
use crate::ai::{config::Stability, heading_error};
pub(super) fn apply(ctx: &Context<'_>, config: &Stability, plan: &mut Plan) {
    let error = heading_error(ctx.me.pose, plan.target);
    if config.handbrake_turns
        && ctx.me.speed.abs() >= f32::from(config.handbrake_min_speed)
        && error.unsigned_abs() >= u32::from(config.handbrake_angle)
    {
        plan.handbrake = true;
    }
    let speed2 = f64::from(ctx.me.velocity[0]).powi(2) + f64::from(ctx.me.velocity[2]).powi(2);
    if speed2 < 100.0 || ctx.me.speed < 0.0 {
        return;
    }
    let yaw = f64::from(ctx.me.pose.yaw).to_radians();
    let lateral = f64::from(ctx.me.velocity[0]) * libm::cos(yaw)
        - f64::from(ctx.me.velocity[2]) * libm::sin(yaw);
    let correction = lateral * f64::from(config.countersteer) / 100.0 * 4.0;
    plan.target[0] = (f64::from(plan.target[0]) - libm::cos(yaw) * correction) as i32;
    plan.target[1] = (f64::from(plan.target[1]) + libm::sin(yaw) * correction) as i32;
}
