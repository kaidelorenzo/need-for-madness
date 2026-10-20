//! Conflict prediction and bounded passing offsets.
use super::{Context, DriveGoal, GoalKind, Plan, aim, direction};
use crate::{ai::config::Traffic, race::LEGACY_UPDATES_PER_SECOND};
pub(super) fn apply(ctx: &Context<'_>, goal: DriveGoal, config: &Traffic, plan: &mut Plan) {
    let (forward, target_distance) = direction(ctx.me.position, plan.target);
    let right = [-forward[1], forward[0]];
    let horizon = f64::from(config.horizon_ms) * f64::from(LEGACY_UPDATES_PER_SECOND) / 1000.0;
    // Current velocity alone says that a stopped grid is safe. Replace its
    // forward component with the requested speed so the driver anticipates
    // accelerating into cars before their shared racing line converges.
    let current_forward =
        f64::from(ctx.me.velocity[0]) * forward[0] + f64::from(ctx.me.velocity[2]) * forward[1];
    let anticipated_forward = current_forward.max(f64::from(plan.speed));
    let anticipated_velocity = [
        f64::from(ctx.me.velocity[0]) + forward[0] * (anticipated_forward - current_forward),
        f64::from(ctx.me.velocity[2]) + forward[1] * (anticipated_forward - current_forward),
    ];
    let mut conflict = None;
    for car in ctx.cars {
        if car.id == ctx.me.id
            || !car.active
            || goal.kind == GoalKind::Combat(car.id)
            || (car.position[1] - ctx.me.position[1]).abs() > 400.0
        {
            continue;
        }
        let delta = [
            f64::from(car.position[0] - ctx.me.position[0]),
            f64::from(car.position[2] - ctx.me.position[2]),
        ];
        let ahead = delta[0] * forward[0] + delta[1] * forward[1];
        if ahead <= 0.0 || ahead > target_distance {
            continue;
        }
        let relative = [
            f64::from(car.velocity[0]) - anticipated_velocity[0],
            f64::from(car.velocity[2]) - anticipated_velocity[1],
        ];
        let speed2 = relative[0] * relative[0] + relative[1] * relative[1];
        let time = if speed2 > 1.0 {
            (-(delta[0] * relative[0] + delta[1] * relative[1]) / speed2).clamp(0.0, horizon)
        } else {
            0.0
        };
        let separation = [delta[0] + relative[0] * time, delta[1] + relative[1] * time];
        let clearance = f64::from(config.clearance) + f64::from(ctx.me.radius + car.radius);
        if separation[0] * separation[0] + separation[1] * separation[1] >= clearance * clearance {
            continue;
        }
        if conflict.is_none_or(|(_, previous)| ahead < previous) {
            conflict = Some((car, ahead));
        }
    }
    let Some((car, ahead)) = conflict else {
        return;
    };
    let lateral = f64::from(car.position[0] - ctx.me.position[0]) * right[0]
        + f64::from(car.position[2] - ctx.me.position[2]) * right[1];
    let side = if lateral.abs() > 10.0 {
        -lateral.signum()
    } else if ctx.me.id < car.id {
        -1.0
    } else {
        1.0
    };
    let offset = f64::from(config.pass_offset) * side;
    let length = ahead.max(600.0).min(target_distance.max(1.0));
    let destination = aim(ctx.me.position, forward, length);
    plan.target = [
        (f64::from(destination[0]) + right[0] * offset) as i32,
        (f64::from(destination[1]) + right[1] * offset) as i32,
    ];
    // Keep a braking envelope while entering the passing lane. This also makes
    // the bot follow a slower car when an obstacle planner rejects the detour.
    let speed = f64::from(car.velocity[0]) * forward[0] + f64::from(car.velocity[2]) * forward[1];
    let gap =
        (ahead - f64::from(config.clearance) - f64::from(ctx.me.radius + car.radius)).max(0.0);
    plan.limit(libm::sqrt(speed.max(0.0).powi(2) + 8.0 * gap) as f32);
}
