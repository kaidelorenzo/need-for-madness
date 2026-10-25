//! Swept horizontal clearance probes against vertical track collision volumes.
//! Ramps remain navigation surfaces; this planner does not classify them as walls.
use super::{Context, Plan, aim, direction};
use crate::{ai::config::Obstacles, race::LEGACY_UPDATES_PER_SECOND};
pub(super) fn apply(ctx: &Context<'_>, config: &Obstacles, blocked: &mut bool, plan: &mut Plan) {
    *blocked |= ctx.me.contact.wall;
    if config.contact_only && !*blocked {
        return;
    }
    let (forward, distance) = direction(ctx.me.position, plan.target);
    let probe = (f64::from(ctx.me.speed.abs())
        * f64::from(LEGACY_UPDATES_PER_SECOND)
        * f64::from(config.horizon_ms)
        / 1000.0
        + 300.0)
        .min(distance);
    let margin = f64::from(config.clearance) + f64::from(ctx.me.radius);
    let clearance = |direction: [f64; 2]| {
        let end = [
            ctx.me.position[0] + (direction[0] * probe) as f32,
            ctx.me.position[1],
            ctx.me.position[2] + (direction[1] * probe) as f32,
        ];
        ctx.geometry()
            .wall_clearance(ctx.me.position, end, margin as f32)
            .map_or(probe, |hit| f64::from(hit.distance))
    };
    let forward_clearance = clearance(forward);
    if forward_clearance >= probe {
        *blocked = false;
        return;
    }
    let end = [
        plan.target[0] as f32,
        ctx.me.position[1],
        plan.target[1] as f32,
    ];
    if let Some(waypoint) = ctx
        .geometry()
        .wall_detour(ctx.me.position, end, margin as f32)
    {
        plan.target = [waypoint[0] as i32, waypoint[2] as i32];
        let (toward, _) = direction(ctx.me.position, plan.target);
        let along =
            toward[0] * f64::from(ctx.me.velocity[0]) + toward[1] * f64::from(ctx.me.velocity[2]);
        // Escaping a closed corridor can require turning back. Brake before
        // that reversal, rather than accelerating toward the wall while trying
        // to steer to a waypoint behind the car.
        if along < 0.0 {
            limit_for_clearance(ctx, plan, forward_clearance);
        }
        return;
    }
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
