//! Hold parallel lanes and dodge oncoming cars; ordinary contact is part of racing.
use super::{Context, DriveGoal, GoalKind, Plan, TrafficGuidance, TrafficManeuver, aim, direction};
use crate::{ai::config::Traffic, race::LEGACY_UPDATES_PER_SECOND};
pub(super) fn apply(ctx: &Context<'_>, goal: DriveGoal, config: &Traffic, plan: &mut Plan) {
    let obstacle_corner =
        (plan.arrival != [goal.target[0], goal.target[2]]).then_some(plan.arrival);
    if let Some(lane) = parallel_lane(ctx, goal, config, plan) {
        let shift = [lane[0] - plan.arrival[0], lane[1] - plan.arrival[1]];
        plan.next = plan
            .next
            .map(|point| [point[0] + shift[0], point[1] + shift[1]]);
        plan.traffic = Some(TrafficGuidance {
            maneuver: TrafficManeuver::Parallel,
            obstacle_corner,
        });
        plan.arrival = lane;
        plan.target = lane;
    }
    // An oncoming conflict still takes priority over keeping a parallel lane.
    let (forward, target_distance) = direction(ctx.me.position, plan.target);
    let right = [-forward[1], forward[0]];
    let horizon = f64::from(config.horizon_ms) * f64::from(LEGACY_UPDATES_PER_SECOND) / 1000.0;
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
        // Catching a slower car is an opportunity to push through, not a reason
        // to abandon the racing line. Dodge only cars moving predominantly
        // against our intended travel (within 45 degrees of head-on).
        let opposing =
            -(f64::from(car.velocity[0]) * forward[0] + f64::from(car.velocity[2]) * forward[1]);
        let crossing =
            f64::from(car.velocity[0]) * right[0] + f64::from(car.velocity[2]) * right[1];
        let lateral = delta[0] * right[0] + delta[1] * right[1];
        let clearance = f64::from(config.clearance) + f64::from(ctx.me.radius + car.radius);
        if horizon > 0.0
            && opposing <= 0.0
            && -opposing >= crossing.abs()
            && lateral.abs() < clearance
        {
            // Keep the available following gap over the existing lookahead.
            // A normal racer need not ram a slower/stopped parallel car simply
            // because it is not an oncoming threat. Intentional targets above
            // remain exempt. Throttle feedback enforces this in every forecast.
            let speed = -opposing + (ahead - clearance).max(0.0) / horizon;
            plan.limit(speed as f32);
        }
        if opposing <= crossing.abs() {
            continue;
        }
        let relative = [
            f64::from(car.velocity[0] - ctx.me.velocity[0]),
            f64::from(car.velocity[2] - ctx.me.velocity[2]),
        ];
        if delta[0] * relative[0] + delta[1] * relative[1] >= 0.0 {
            continue;
        }
        let (_, separation) = super::super::prediction::closest_approach(delta, relative, horizon);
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
    } else {
        // Both drivers choose their own right in a head-on encounter, so their
        // world-space dodges separate rather than chasing the same opening.
        1.0
    };
    let offset = f64::from(config.pass_offset) * side;
    let length = ahead.max(600.0).min(target_distance.max(1.0));
    let destination = aim(ctx.me.position, forward, length);
    // This is a path around traffic, not a transient wheel/slip correction.
    // Both the feedback controller and its forecast must follow that path.
    let resume = plan.arrival;
    plan.target = [
        (f64::from(destination[0]) + right[0] * offset) as i32,
        (f64::from(destination[1]) + right[1] * offset) as i32,
    ];
    plan.traffic = Some(TrafficGuidance {
        maneuver: TrafficManeuver::Avoid(car.id),
        obstacle_corner,
    });
    plan.arrival = plan.target;
    plan.next = Some(resume);
}

/// Do not merge sideways into a parallel car while our footprints overlap
/// along the road. Keeping a lane is cheaper and safer than dodging around
/// pack members; normal pursuit resumes once one car clears the other.
fn parallel_lane(
    ctx: &Context<'_>,
    goal: DriveGoal,
    config: &Traffic,
    plan: &Plan,
) -> Option<[i32; 2]> {
    if goal.kind != GoalKind::Race {
        return None;
    }
    let start = goal.approach?;
    let (forward, _) = direction(start.map(|v| v as f32), [goal.target[0], goal.target[2]]);
    let yaw = f64::from(ctx.me.pose.yaw).to_radians();
    let heading = [-libm::sin(yaw), -libm::cos(yaw)];
    if heading[0] * forward[0] + heading[1] * forward[1] < std::f64::consts::FRAC_1_SQRT_2 {
        return None;
    }
    let right = [-forward[1], forward[0]];
    let turn = (f64::from(plan.target[0]) - f64::from(ctx.me.position[0])) * right[0]
        + (f64::from(plan.target[1]) - f64::from(ctx.me.position[2])) * right[1];
    if !ctx.cars.iter().any(|car| {
        if car.id == ctx.me.id
            || !car.active
            || (car.position[1] - ctx.me.position[1]).abs() > ctx.me.radius + car.radius
        {
            return false;
        }
        let delta = [
            f64::from(car.position[0] - ctx.me.position[0]),
            f64::from(car.position[2] - ctx.me.position[2]),
        ];
        let along = delta[0] * forward[0] + delta[1] * forward[1];
        let lateral = delta[0] * right[0] + delta[1] * right[1];
        let radius = f64::from(ctx.me.radius + car.radius);
        let yaw = f64::from(car.pose.yaw).to_radians();
        let alignment = -libm::sin(yaw) * forward[0] - libm::cos(yaw) * forward[1];
        along.abs() < radius
            && lateral.abs() < radius + f64::from(config.pass_offset)
            && lateral * turn > 0.0
            && alignment > std::f64::consts::FRAC_1_SQRT_2
    }) {
        return None;
    }
    let (_, distance) = direction(ctx.me.position, plan.target);
    let target = aim(ctx.me.position, forward, distance);
    if ctx
        .geometry()
        .wall_clearance(
            ctx.me.position,
            [target[0] as f32, ctx.me.position[1], target[1] as f32],
            ctx.me.radius,
        )
        .is_some()
    {
        return None;
    }
    Some(target)
}
