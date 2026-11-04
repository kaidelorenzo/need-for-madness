//! Shared corner preview and optional braking before a path bend.
use super::{Context, DriveGoal, Driving, Plan, aim, direction};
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

pub(super) fn preview(ctx: &Context<'_>, plan: &mut Plan, next: [i32; 2], margin: f32) {
    let point = corner_target(
        ctx.me.position,
        plan.target,
        next,
        super::super::motion::preview_distance(ctx.me),
    );
    if point == plan.target {
        return;
    }
    if ctx
        .geometry()
        .wall_clearance(
            ctx.me.position,
            [point[0] as f32, ctx.me.position[1], point[1] as f32],
            margin,
        )
        .is_none()
    {
        plan.target = point;
    }
}

fn corner_target(position: [f32; 3], corner: [i32; 2], next: [i32; 2], preview: f64) -> [i32; 2] {
    // Spend preview distance reaching the incoming corner first. Projection onto
    // the outgoing segment alone can skip a corner from far to its side.
    let (_, remaining) = direction(position, corner);
    let advance = preview - remaining;
    if advance <= 0.0 {
        return corner;
    }
    let corner = [corner[0] as f32, position[1], corner[1] as f32];
    let (outgoing, length) = direction(corner, next);
    aim(corner, outgoing, advance.min(length))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn corner_preview_spends_distance_reaching_the_incoming_corner() {
        assert_eq!(
            corner_target([-1000.0, 0.0, 0.0], [0, 0], [0, 1000], 400.0),
            [0, 0]
        );
        assert_eq!(
            corner_target([1000.0, 0.0, 500.0], [0, 0], [0, 1000], 400.0),
            [0, 0]
        );
        assert_eq!(
            corner_target([0.0, 0.0, -100.0], [0, 0], [0, 1000], 400.0),
            [0, 300]
        );
        assert_eq!(
            corner_target([0.0, 0.0, -100.0], [0, 0], [0, 1000], 2000.0),
            [0, 1000]
        );
    }
}
