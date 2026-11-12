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
    guide(ctx, plan, point, margin);
}

/// Follow the anchored segment, rather than aiming only at a distant endpoint.
/// This keeps lateral correction useful throughout a narrow ramp run-up.
pub(super) fn follow(ctx: &Context<'_>, plan: &mut Plan, next: [i32; 2], margin: f32) {
    let motion = &ctx.me;
    let start = [plan.origin[0], motion.position[1], plan.origin[1]];
    let (incoming, incoming_length) = direction(start, plan.arrival);
    let corner = [
        plan.arrival[0] as f32,
        motion.position[1],
        plan.arrival[1] as f32,
    ];
    let (outgoing, outgoing_length) = direction(corner, next);
    let angle = libm::atan2(
        (incoming[0] * outgoing[1] - incoming[1] * outgoing[0]).abs(),
        incoming[0] * outgoing[0] + incoming[1] * outgoing[1],
    )
    .to_degrees();
    let mut preview = super::super::motion::preview_distance(motion);
    if incoming_length > 0.0 && outgoing_length > 0.0 && angle > f64::EPSILON {
        // Reserve time for the wheel/chassis turn and subsequent tyre-velocity
        // alignment. A chassis pointing at the runway can still slide across it.
        let surface = ctx.geometry().grip_scale(motion.position);
        let seconds = super::super::motion::turn_seconds(motion, angle)
            + super::super::motion::tyre_alignment_seconds(motion, outgoing, surface);
        let travel = f64::from(motion.velocity[0].hypot(motion.velocity[2]))
            * f64::from(crate::race::LEGACY_UPDATES_PER_SECOND);
        preview = preview.max(travel * seconds);
    }
    let point = segment_target(ctx.me.position, plan.origin, plan.arrival, next, preview);
    guide(ctx, plan, point, margin);
}

fn guide(ctx: &Context<'_>, plan: &mut Plan, point: [i32; 2], margin: f32) {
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

pub(super) fn segment_target(
    position: [f32; 3],
    origin: [f32; 2],
    corner: [i32; 2],
    next: [i32; 2],
    preview: f64,
) -> [i32; 2] {
    let start = [origin[0], position[1], origin[1]];
    let (incoming, length) = direction(start, corner);
    let along = ((f64::from(position[0]) - f64::from(origin[0])) * incoming[0]
        + (f64::from(position[2]) - f64::from(origin[1])) * incoming[1])
        .clamp(0.0, length);
    let target = along + preview;
    if target <= length {
        aim(start, incoming, target)
    } else {
        let corner = [corner[0] as f32, position[1], corner[1] as f32];
        let (outgoing, remaining) = direction(corner, next);
        aim(corner, outgoing, (target - length).min(remaining))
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
    fn run_up_pursuit_corrects_to_the_segment_before_its_far_endpoint() {
        assert_eq!(
            segment_target(
                [500.0, 0.0, 2000.0],
                [0.0, 0.0],
                [0, 6000],
                [0, 8000],
                1000.0
            ),
            [0, 3000]
        );
        assert_eq!(
            segment_target(
                [100.0, 0.0, 5800.0],
                [0.0, 0.0],
                [0, 6000],
                [2000, 6000],
                1000.0
            ),
            [800, 6000]
        );
    }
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
