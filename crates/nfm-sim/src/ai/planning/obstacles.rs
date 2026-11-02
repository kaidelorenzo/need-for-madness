//! Swept horizontal clearance probes against vertical track collision volumes.
//! Ramps remain navigation surfaces; this planner does not classify them as walls.
use super::{Context, Plan, aim, direction};
use crate::{ai::config::Obstacles, race::LEGACY_UPDATES_PER_SECOND};
pub(super) fn apply(
    ctx: &Context<'_>,
    driving: &crate::ai::config::Driving,
    config: &Obstacles,
    blocked: &mut bool,
    waypoint: &mut Option<super::RouteSegment>,
    plan: &mut Plan,
) {
    *blocked |= ctx.me.contact.wall;
    if config.contact_only && !*blocked {
        return;
    }
    let margin = f64::from(config.clearance) + f64::from(ctx.me.radius);
    let (forward, distance) = direction(ctx.me.position, plan.target);
    let probe = (f64::from(ctx.me.speed.abs())
        * f64::from(LEGACY_UPDATES_PER_SECOND)
        * f64::from(config.horizon_ms)
        / 1000.0
        + 300.0)
        .min(distance);
    let endpoint = |toward: [f64; 2]| {
        [
            ctx.me.position[0] + (toward[0] * probe) as f32,
            ctx.me.position[1],
            ctx.me.position[2] + (toward[1] * probe) as f32,
        ]
    };
    let view = ctx.geometry();
    let hit = view.wall_clearance(ctx.me.position, endpoint(forward), margin as f32);
    let clearance = |toward: [f64; 2]| {
        view.wall_clearance(ctx.me.position, endpoint(toward), margin as f32)
            .map_or(probe, |hit| f64::from(hit.distance))
    };
    let forward_clearance = hit.map_or(probe, |hit| f64::from(hit.distance));
    let end = [
        plan.target[0] as f32,
        ctx.me.position[1],
        plan.target[1] as f32,
    ];
    if let Some(wall) = hit
        && super::heading_error(ctx.me.pose, plan.target).unsigned_abs()
            <= u32::from(config.avoidance_angle)
        && view.ramp_jump(ctx.me, end, wall, margin as f32).is_some()
    {
        *waypoint = None;
        *blocked = false;
        return;
    }
    // Check actual momentum as well as the requested line: a sideways skid can
    // hit a wall even when the steering target itself has a clear corridor.
    let seconds = f32::from(config.horizon_ms) / 1000.0;
    let moving = [
        ctx.me.position[0] + ctx.me.velocity[0] * LEGACY_UPDATES_PER_SECOND * seconds,
        ctx.me.position[1],
        ctx.me.position[2] + ctx.me.velocity[2] * LEGACY_UPDATES_PER_SECOND * seconds,
    ];
    let momentum = view.wall_clearance(ctx.me.position, moving, margin as f32);
    // Flat, inflated rays are a conservative route proposal, not proof that
    // driving is impossible. Validate the requested approach through actual
    // support/contact geometry before replacing it with a detour.
    if (hit.is_some() || momentum.is_some())
        && clears_obstructions(ctx, driving, config, plan, [hit, momentum], margin as f32)
    {
        *blocked = false;
        *waypoint = None;
        return;
    }
    if follow_waypoint(ctx, end, margin as f32, waypoint, plan) {
        if let Some(hit) = momentum {
            limit_for_clearance(ctx, plan, f64::from(hit.distance));
        }
        return;
    }
    if forward_clearance >= probe {
        *blocked = false;
        if let Some(hit) = momentum {
            limit_for_clearance(ctx, plan, f64::from(hit.distance));
        }
        return;
    }
    // The controller captures a waypoint within one body radius or movement
    // step. Reserve that tolerance in the path search so capturing a corner
    // early still leaves the requested clearance for its outgoing segment.
    let capture = waypoint_capture(ctx);
    if let Ok(detour) = view.ground_route(ctx.me.position, end, (margin + capture) as f32) {
        plan.target = [detour.waypoint()[0] as i32, detour.waypoint()[2] as i32];
        plan.arrival = plan.target;
        plan.origin = [ctx.me.position[0], ctx.me.position[2]];
        let next = [detour.following()[0] as i32, detour.following()[2] as i32];
        *waypoint = Some(super::RouteSegment {
            origin: [ctx.me.position[0] as i32, ctx.me.position[2] as i32],
            corners: [plan.target, next],
        });
        plan.next = Some(next);
        preview_corner(ctx, plan, next, margin as f32);
        let (toward, _) = direction(ctx.me.position, plan.target);
        let along =
            toward[0] * f64::from(ctx.me.velocity[0]) + toward[1] * f64::from(ctx.me.velocity[2]);
        if along < 0.0 {
            limit_for_clearance(ctx, plan, forward_clearance);
        } else if let Some(hit) = momentum {
            limit_for_clearance(ctx, plan, f64::from(hit.distance));
        }
        return;
    }
    sample_directions(
        ctx,
        config,
        plan,
        forward,
        forward_clearance,
        probe,
        clearance,
    );
}

fn clears_obstructions(
    ctx: &Context<'_>,
    driving: &crate::ai::config::Driving,
    config: &Obstacles,
    plan: &Plan,
    hits: [Option<crate::ai::perception::WallHit>; 2],
    margin: f32,
) -> bool {
    approach_end(ctx, driving, config, plan).is_some_and(|position| {
        let end = [plan.target[0] as f32, position[1], plan.target[1] as f32];
        hits.into_iter()
            .flatten()
            .all(|hit| !hit.blocks_from(ctx.track, position, end, margin))
    })
}

fn approach_end(
    ctx: &Context<'_>,
    driving: &crate::ai::config::Driving,
    config: &Obstacles,
    plan: &Plan,
) -> Option<[f32; 3]> {
    let mut forecast = ctx.forecast()?;
    let damage = forecast.dynamics().hitmag;
    for _ in 0..super::super::ticks(config.horizon_ms, ctx.hz) {
        let previous = forecast.position();
        let car = ctx.me.with_motion(&forecast);
        forecast.step(super::super::motion::drive(
            &car,
            plan.target,
            plan.speed,
            driving.steering_deadzone,
            plan.handbrake,
        ));
        if forecast.wall_contact()
            || ctx
                .geometry()
                .wall_clearance(previous, forecast.position(), ctx.me.radius)
                .is_some()
            || forecast.dynamics().hitmag > damage
            || forecast.dynamics().capsized
            || forecast.dynamics().is_destroyed()
        {
            return None;
        }
    }
    Some(forecast.position())
}

fn follow_waypoint(
    ctx: &Context<'_>,
    end: [f32; 3],
    margin: f32,
    waypoint: &mut Option<super::RouteSegment>,
    plan: &mut Plan,
) -> bool {
    let view = ctx.geometry();
    if let Some(saved) = *waypoint {
        let [point, next] = saved.corners;
        let (_, remaining) = direction(ctx.me.position, point);
        // Preview steering may already have carried the car onto the outgoing
        // segment. Consuming that corner must not require hitting its point.
        let outgoing = [f64::from(next[0] - point[0]), f64::from(next[1] - point[1])];
        let along = (f64::from(ctx.me.position[0]) - f64::from(point[0])) * outgoing[0]
            + (f64::from(ctx.me.position[2]) - f64::from(point[1])) * outgoing[1];
        if along > 0.0
            && view
                .wall_clearance(
                    ctx.me.position,
                    [next[0] as f32, ctx.me.position[1], next[1] as f32],
                    margin,
                )
                .is_none()
        {
            *waypoint = None;
            return false;
        }
        // A coarse tick can cross a waypoint between observations.
        if remaining > waypoint_capture(ctx)
            && view.wall_clearance(ctx.me.position, end, margin).is_some()
            && view
                .wall_clearance(
                    ctx.me.position,
                    [point[0] as f32, ctx.me.position[1], point[1] as f32],
                    margin,
                )
                .is_none()
        {
            plan.target = point;
            plan.arrival = point;
            plan.origin = saved.origin.map(|v| v as f32);
            plan.next = Some(next);
            preview_corner(ctx, plan, next, margin);
            return true;
        }
        *waypoint = None;
    }
    false
}

fn waypoint_capture(ctx: &Context<'_>) -> f64 {
    let travel =
        libm::sqrt(f64::from(ctx.me.velocity[0]).powi(2) + f64::from(ctx.me.velocity[2]).powi(2))
            * f64::from(LEGACY_UPDATES_PER_SECOND)
            / f64::from(ctx.hz);
    f64::from(ctx.me.radius).max(travel)
}

fn sample_directions(
    ctx: &Context<'_>,
    config: &Obstacles,
    plan: &mut Plan,
    forward: [f64; 2],
    forward_clearance: f64,
    probe: f64,
    clearance: impl Fn([f64; 2]) -> f64,
) {
    let angle = f64::from(config.avoidance_angle).to_radians();
    let preferred = if ctx.me.id.0.is_multiple_of(2) {
        -1.0
    } else {
        1.0
    };
    let mut best = (forward, forward_clearance);
    let mut best_progress = forward_clearance;
    for turn in [
        angle * preferred,
        -angle * preferred,
        (angle * 2.0).min(80.0_f64.to_radians()) * preferred,
        -(angle * 2.0).min(80.0_f64.to_radians()) * preferred,
    ] {
        let (sin, cos) = (libm::sin(turn), libm::cos(turn));
        let candidate = [
            forward[0] * cos - forward[1] * sin,
            forward[0] * sin + forward[1] * cos,
        ];
        let available = clearance(candidate);
        if available >= probe {
            plan.target = aim(ctx.me.position, candidate, probe.max(300.0));
            return;
        }
        let progress = available * cos;
        if progress > best_progress {
            best = (candidate, available);
            best_progress = progress;
        }
    }
    plan.target = aim(ctx.me.position, best.0, best.1.max(1.0));
    limit_for_clearance(ctx, plan, best.1);
}

fn limit_for_clearance(ctx: &Context<'_>, plan: &mut Plan, available: f64) {
    // Advance through the available corridor and brake for its end using this
    // car's reverse-button deceleration, reserving one tick of reaction.
    let reaction =
        f64::from(ctx.me.speed.abs()) * f64::from(LEGACY_UPDATES_PER_SECOND) / f64::from(ctx.hz);
    let remaining = (available - reaction).max(0.0);
    plan.limit(libm::sqrt(2.0 * f64::from(ctx.me.braking()) * remaining) as f32);
}

fn preview_corner(ctx: &Context<'_>, plan: &mut Plan, next: [i32; 2], margin: f32) {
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
mod tests;
