//! Swept horizontal clearance probes against vertical track collision volumes.
//! Ramps remain navigation surfaces; this planner does not classify them as walls.
use super::{Context, Plan, aim, direction};
use crate::{ai::config::Obstacles, race::LEGACY_UPDATES_PER_SECOND};
pub(super) fn apply(ctx: &Context<'_>, config: &Obstacles, plan: &mut Plan) {
    let (forward, distance) = direction(ctx.me.position, plan.target);
    let probe = (f64::from(ctx.me.speed.abs())
        * f64::from(LEGACY_UPDATES_PER_SECOND)
        * f64::from(config.horizon_ms)
        / 1000.0
        + 300.0)
        .min(distance);
    let margin = f64::from(config.clearance) + f64::from(ctx.me.radius);
    let clearance = |direction: [f64; 2]| {
        ctx.track
            .trackers
            .iter()
            .filter_map(|wall| {
                if wall.xy.abs() != 90 && wall.zy.abs() != 90 {
                    return None;
                }
                let center = crate::world::position([wall.x, wall.y, wall.z]);
                if (f64::from(ctx.me.position[1]) - f64::from(center[1])).abs()
                    > f64::from(wall.rady) + margin
                {
                    return None;
                }
                hit_fraction(
                    [f64::from(ctx.me.position[0]), f64::from(ctx.me.position[2])],
                    [direction[0] * probe, direction[1] * probe],
                    [f64::from(center[0]), f64::from(center[2])],
                    [f64::from(wall.radx) + margin, f64::from(wall.radz) + margin],
                )
            })
            .fold(probe, |nearest, fraction| nearest.min(fraction * probe))
    };
    let forward_clearance = clearance(forward);
    if forward_clearance >= probe {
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
    // A blocked look-ahead ray is not an immediate collision. Advance through
    // the available corridor and brake for its end using this car's actual
    // reverse-button deceleration, reserving one simulation tick of reaction.
    let reaction =
        f64::from(ctx.me.speed.abs()) * f64::from(LEGACY_UPDATES_PER_SECOND) / f64::from(ctx.hz);
    let remaining = (best.1 - reaction).max(0.0);
    plan.target = aim(ctx.me.position, best.0, best.1.max(1.0));
    plan.limit(libm::sqrt(2.0 * f64::from(ctx.me.braking) * remaining) as f32);
}
fn hit_fraction(
    origin: [f64; 2],
    delta: [f64; 2],
    center: [f64; 2],
    extent: [f64; 2],
) -> Option<f64> {
    let relative = [origin[0] - center[0], origin[1] - center[1]];
    if relative[0].abs() < extent[0] && relative[1].abs() < extent[1] {
        // An inflated safety volume can contain a car that has not physically
        // collided. Permit movement out through the nearest face; otherwise
        // every ray reports blocked and recovery cannot leave the safety skin.
        let axis = usize::from(extent[1] - relative[1].abs() < extent[0] - relative[0].abs());
        return (relative[axis] * delta[axis] <= 0.0).then_some(0.0);
    }
    let (mut enter, mut exit) = (0.0_f64, 1.0_f64);
    for axis in 0..2 {
        let low = center[axis] - extent[axis] - origin[axis];
        let high = center[axis] + extent[axis] - origin[axis];
        if delta[axis].abs() < 1e-9 {
            if low > 0.0 || high < 0.0 {
                return None;
            }
        } else {
            let a = low / delta[axis];
            let b = high / delta[axis];
            enter = enter.max(a.min(b));
            exit = exit.min(a.max(b));
            if enter > exit {
                return None;
            }
        }
    }
    Some(enter)
}
