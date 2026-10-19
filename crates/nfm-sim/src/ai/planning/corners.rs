//! Brake before a route bend rather than waiting until the waypoint is behind us.
use super::{Context, DriveGoal, Driving, Plan, direction};
use crate::ai::config::Corners;
pub(super) fn apply(
    ctx: &Context<'_>,
    driving: &Driving,
    goal: DriveGoal,
    config: &Corners,
    plan: &mut Plan,
) {
    let Some(next) = goal.next else {
        return;
    };
    let (incoming, distance) = direction(ctx.me.position, [goal.target[0], goal.target[2]]);
    let (outgoing, length) = direction(goal.target.map(|v| v as f32), [next[0], next[2]]);
    if length < 1.0 {
        return;
    }
    let dot = (incoming[0] * outgoing[0] + incoming[1] * outgoing[1]).clamp(-1.0, 1.0);
    let angle = libm::acos(dot).to_degrees();
    if angle < f64::from(config.preview_angle) {
        return;
    }
    // Leave room for the route's capture radius and one reaction interval.
    let remaining = (distance - f64::from(driving.slow_distance)).max(0.0);
    let corner = f64::from(driving.corner_speed);
    let speed = libm::sqrt(corner * corner + 2.0 * f64::from(config.braking) * remaining);
    plan.limit(speed as f32);
}
