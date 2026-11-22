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
    evaluation: super::Evaluation,
    plan: &mut Plan,
) {
    if evaluation == super::Evaluation::FollowQualified {
        follow_qualified(ctx, config, waypoint, plan);
        return;
    }
    *blocked |= ctx.me.contact.wall;
    if config.contact_only && !*blocked {
        return;
    }
    let preferred = preferred_clearance(ctx, config.clearance);
    let margin = f64::from(preferred) + f64::from(ctx.me.radius);
    let (forward, probe) = clearance_probe(ctx, config, plan);
    let endpoint = |toward: [f64; 2]| {
        [
            ctx.me.position[0] + (toward[0] * probe) as f32,
            ctx.me.position[1],
            ctx.me.position[2] + (toward[1] * probe) as f32,
        ]
    };
    let view = ctx.geometry();
    let hit = footprint_hit(ctx, endpoint(forward), f32::from(preferred));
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
    let momentum = momentum_hit(ctx, config.horizon_ms);
    // Flat, inflated rays are a conservative route proposal, not proof that
    // driving is impossible. Validate the requested approach through actual
    // support/contact geometry before replacing it with a detour.
    if evaluation == super::Evaluation::Live
        && (hit.is_some() || momentum.is_some())
        && clears_obstructions(ctx, driving, config, plan, [hit, momentum], margin as f32)
    {
        *blocked = false;
        *waypoint = None;
        return;
    }
    let retained = follow_waypoint(ctx, end, preferred, waypoint, plan);
    if retained.is_none() && forward_clearance >= probe {
        *blocked = false;
        if let Some(hit) = momentum {
            limit_for_clearance(ctx, plan, f64::from(hit.distance));
        }
        return;
    }
    if let Some(margin) = retained.or_else(|| {
        (!matches!(
            evaluation,
            super::Evaluation::Follow | super::Evaluation::FollowQualified
        ))
        .then(|| plan_detour(ctx, end, preferred, waypoint, plan))
        .flatten()
    }) {
        let (toward, _) = direction(ctx.me.position, plan.target);
        let along =
            toward[0] * f64::from(ctx.me.velocity[0]) + toward[1] * f64::from(ctx.me.velocity[2]);
        let braking = if retained.is_none() && along < 0.0 {
            Some(forward_clearance)
        } else {
            momentum.map(|hit| f64::from(hit.distance))
        };
        // Qualify only when the result can actually change a braking decision.
        if let Some(available) = braking
            && (evaluation != super::Evaluation::Live
                || !clears_obstructions(ctx, driving, config, plan, [hit, momentum], margin))
        {
            limit_for_clearance(ctx, plan, available);
        }
        return;
    }
    if evaluation == super::Evaluation::Follow && !view.wall_overlap(ctx.me.position, ctx.me.radius)
    {
        // Local obstacle feedback can brake while waiting for the next route,
        // but must not invent a competing route around a narrow approach.
        // An already-overlapping footprint still needs immediate escape steering.
        limit_for_clearance(ctx, plan, forward_clearance);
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

fn clearance_probe(ctx: &Context<'_>, config: &Obstacles, plan: &Plan) -> ([f64; 2], f64) {
    let (forward, distance) = direction(ctx.me.position, plan.target);
    let probe = (f64::from(ctx.me.speed.abs())
        * f64::from(LEGACY_UPDATES_PER_SECOND)
        * f64::from(config.horizon_ms)
        / 1000.0
        + 300.0)
        .min(distance);
    (forward, probe)
}

/// Discover obstruction of the footprint, rather than only its centerline.
/// Exact steering/support qualification still decides whether a detour is needed.
fn footprint_hit(
    ctx: &Context<'_>,
    end: [f32; 3],
    comfort: f32,
) -> Option<crate::ai::perception::WallHit> {
    let view = ctx.geometry();
    let Some(source) = ctx.prediction else {
        return view.wall_clearance(ctx.me.position, end, ctx.me.radius + comfort);
    };
    let geometry = source.body.geometry;
    let yaw = ctx.me.pose.yaw.to_radians();
    let (sin, cos) = (libm::sinf(yaw), libm::cosf(yaw));
    (0..4)
        .filter_map(|k| {
            let point = [
                ctx.me.position[0] + geometry.keyx[k] as f32 * cos - geometry.keyz[k] as f32 * sin,
                ctx.me.position[1] - ctx.me.wheel_offset,
                ctx.me.position[2] - geometry.keyx[k] as f32 * sin - geometry.keyz[k] as f32 * cos,
            ];
            let target =
                std::array::from_fn(|axis| point[axis] + end[axis] - ctx.me.position[axis]);
            view.wall_clearance(point, target, comfort)
        })
        .min_by(|a, b| {
            a.distance
                .total_cmp(&b.distance)
                .then(a.tracker.cmp(&b.tracker))
        })
}

fn follow_qualified(
    ctx: &Context<'_>,
    config: &Obstacles,
    waypoint: &mut Option<super::RouteSegment>,
    plan: &mut Plan,
) {
    let end = [
        plan.target[0] as f32,
        ctx.me.position[1],
        plan.target[1] as f32,
    ];
    follow_waypoint(
        ctx,
        end,
        preferred_clearance(ctx, config.clearance),
        waypoint,
        plan,
    );
}

/// Requiring already-violated comfort space can pin a physically clear car.
fn preferred_clearance(ctx: &Context<'_>, clearance: u16) -> u16 {
    let envelope = ctx.me.radius + f32::from(clearance) + waypoint_capture(ctx) as f32;
    if ctx.geometry().wall_overlap(ctx.me.position, envelope) {
        0
    } else {
        clearance
    }
}

/// A kinematic collision risk uses physical clearance, not preferred path space.
fn momentum_hit(ctx: &Context<'_>, horizon_ms: u16) -> Option<crate::ai::perception::WallHit> {
    // A skid can hit a wall even when the requested steering corridor is clear.
    // Braking at zero distance to a comfort envelope can trap a car inside it.
    let seconds = f32::from(horizon_ms) / 1000.0;
    let moving = [
        ctx.me.position[0] + ctx.me.velocity[0] * LEGACY_UPDATES_PER_SECOND * seconds,
        ctx.me.position[1],
        ctx.me.position[2] + ctx.me.velocity[2] * LEGACY_UPDATES_PER_SECOND * seconds,
    ];
    ctx.geometry()
        .wall_clearance(ctx.me.position, moving, ctx.me.radius)
}

fn plan_detour(
    ctx: &Context<'_>,
    end: [f32; 3],
    preferred: u16,
    waypoint: &mut Option<super::RouteSegment>,
    plan: &mut Plan,
) -> Option<f32> {
    // Reserve waypoint capture tolerance in addition to the physical footprint.
    // Preferred comfort space must not turn a car-sized gap into a dead end.
    let capture = waypoint_capture(ctx);
    for clearance in [preferred, 0] {
        let margin = ctx.me.radius + f32::from(clearance);
        let Ok(detour) = ctx
            .geometry()
            .ground_route(ctx.me.position, end, margin + capture as f32)
        else {
            continue;
        };
        plan.target = [detour.waypoint()[0] as i32, detour.waypoint()[2] as i32];
        plan.arrival = plan.target;
        plan.origin = [ctx.me.position[0], ctx.me.position[2]];
        let next = [detour.following()[0] as i32, detour.following()[2] as i32];
        *waypoint = Some(super::RouteSegment {
            origin: [ctx.me.position[0] as i32, ctx.me.position[2] as i32],
            corners: [plan.target, next],
            clearance,
        });
        plan.next = Some(next);
        super::corners::preview(ctx, plan, next, margin);
        return Some(margin);
    }
    None
}

fn clears_obstructions(
    ctx: &Context<'_>,
    driving: &crate::ai::config::Driving,
    config: &Obstacles,
    plan: &mut Plan,
    hits: [Option<crate::ai::perception::WallHit>; 2],
    margin: f32,
) -> bool {
    let Some(qualified) = super::clearance::qualify(ctx, driving, config.horizon_ms, plan) else {
        return false;
    };
    let position = qualified.endpoint;
    let end = [plan.target[0] as f32, position[1], plan.target[1] as f32];
    let cleared = hits
        .into_iter()
        .flatten()
        .all(|hit| !hit.blocks_from(ctx.geometry(), position, end, margin));
    if cleared {
        plan.checked = qualified.checked;
    }
    crate::ai::diagnostics::decision(
        ctx,
        "clearance_endpoint",
        if cleared { "cleared" } else { "still_blocked" },
    );
    cleared
}

/// Recheck a modified first input and require the same obstacle clearance as
/// the original qualification, not merely a collision-free prefix.
pub(in crate::ai) fn requalify(
    ctx: &Context<'_>,
    driving: &crate::ai::config::Driving,
    config: &Obstacles,
    plan: &Plan,
    input: crate::input::Input,
) -> Option<crate::ai::execution::Execution> {
    let preferred = preferred_clearance(ctx, config.clearance);
    let margin = ctx.me.radius + f32::from(preferred);
    let (forward, probe) = clearance_probe(ctx, config, plan);
    let endpoint = [
        ctx.me.position[0] + (forward[0] * probe) as f32,
        ctx.me.position[1],
        ctx.me.position[2] + (forward[1] * probe) as f32,
    ];
    let hits = [
        footprint_hit(ctx, endpoint, f32::from(preferred)),
        momentum_hit(ctx, config.horizon_ms),
    ];
    let qualified =
        super::clearance::with_initial_input(ctx, driving, config.horizon_ms, plan, input)?;
    let position = qualified.endpoint;
    let end = [plan.target[0] as f32, position[1], plan.target[1] as f32];
    hits.into_iter()
        .flatten()
        .all(|hit| !hit.blocks_from(ctx.geometry(), position, end, margin))
        .then_some(qualified.checked)
        .flatten()
}

fn follow_waypoint(
    ctx: &Context<'_>,
    end: [f32; 3],
    preferred: u16,
    waypoint: &mut Option<super::RouteSegment>,
    plan: &mut Plan,
) -> Option<f32> {
    let view = ctx.geometry();
    if let Some(saved) = *waypoint {
        let margin = ctx.me.radius + f32::from(saved.clearance.min(preferred));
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
            return None;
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
            super::corners::preview(ctx, plan, next, margin);
            return Some(margin);
        }
        *waypoint = None;
    }
    None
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

#[cfg(test)]
mod tests;
