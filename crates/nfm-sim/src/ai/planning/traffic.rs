//! Hold lanes, dodge oncoming cars and pass traffic that cannot be pushed safely.
use super::{Context, DriveGoal, GoalKind, Plan, TrafficGuidance, TrafficManeuver, aim, direction};
use crate::{ai::config::Traffic, race::LEGACY_UPDATES_PER_SECOND};
pub(super) fn apply(ctx: &Context<'_>, goal: DriveGoal, config: &Traffic, plan: &mut Plan) {
    plan.traffic_screen =
        matches!(goal.kind, GoalKind::Repair(_) | GoalKind::Power(_)).then(|| config.clone());
    let obstacle_corner =
        (plan.arrival != [goal.target[0], goal.target[2]]).then_some(plan.arrival);
    if matches!(goal.kind, GoalKind::Power(_))
        && let Some((peer, target, speed)) = crest_pass(ctx, config, plan)
    {
        plan.traffic = Some(TrafficGuidance {
            maneuver: TrafficManeuver::Avoid(peer),
            obstacle_corner,
        });
        plan.next = None;
        plan.arrival = target;
        plan.target = target;
        plan.limit(speed);
        return;
    }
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
            || matches!(goal.kind, GoalKind::Combat(id) | GoalKind::Ambush(id) if id == car.id)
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
        // against our intended travel (within 45 degrees of head-on), or
        // choose a passing lane around an unfavorable exchange/static wreck.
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
        let oncoming = opposing > crossing.abs();
        let closing = f64::from(ctx.me.velocity[0]) * forward[0]
            + f64::from(ctx.me.velocity[2]) * forward[1]
            + opposing;
        let blocked_lane = lateral.abs() < clearance
            && ahead <= clearance + closing.max(0.0) * horizon
            && (!car.active || !super::super::targeting::favorable_exchange(ctx.me, car));
        // A car recovering sideways may start outside our lane and still
        // reach it before we pass. Keep ordinary parallel pack traffic on
        // the cheaper following path.
        let crossing_threat = crossing.abs() > opposing.abs()
            && (!super::super::targeting::favorable_exchange(ctx.me, car)
                || super::super::targeting::contact_momentum(car)
                    > super::super::targeting::contact_momentum(ctx.me));
        let imminent = (oncoming || crossing_threat)
            && approaching_contact(ctx.me, car, delta, horizon, clearance);
        if !imminent && !blocked_lane {
            continue;
        }
        // A blocked lane remains blocked when following-speed control has
        // matched the other car. Do not abandon the passing path merely
        // because that braking removed the immediate closing velocity.
        if conflict.is_none_or(|(_, previous, _)| ahead < previous) {
            conflict = Some((car, ahead, imminent));
        }
    }
    let Some((car, ahead, imminent)) = conflict else {
        return;
    };
    let Some(target) = passing_target(ctx, goal, config, plan, car, ahead, imminent) else {
        if imminent {
            plan.limit(0.0);
        }
        return; // Keep the current lane; brake when no imminent escape has room.
    };
    let resume = plan.arrival;
    plan.target = target;
    plan.traffic = Some(TrafficGuidance {
        maneuver: TrafficManeuver::Avoid(car.id),
        obstacle_corner,
    });
    plan.arrival = plan.target;
    plan.next = Some(resume);
}

/// An uphill driver can converge with a car already higher on the launch
/// path. Check relative motion in three dimensions before steering off line.
fn crest_pass(
    ctx: &Context<'_>,
    config: &Traffic,
    plan: &Plan,
) -> Option<(crate::race::PlayerId, [i32; 2], f32)> {
    let (forward, distance) = direction(ctx.me.position, plan.target);
    let geometry = ctx.geometry();
    let surface = geometry.surface_below(ctx.me.position)?;
    if f64::from(surface.normal[0]) * forward[0] + f64::from(surface.normal[2]) * forward[1] >= 0.0
    {
        return None;
    }
    let right = [-forward[1], forward[0]];
    let horizon = f64::from(config.horizon_ms) * f64::from(LEGACY_UPDATES_PER_SECOND) / 1000.0;
    let (peer, ahead, lateral) = ctx
        .cars
        .iter()
        .filter(|car| car.id != ctx.me.id && car.active)
        .filter_map(|car| {
            let delta = std::array::from_fn::<_, 3, _>(|axis| {
                f64::from(car.position[axis] - ctx.me.position[axis])
            });
            let relative = std::array::from_fn::<_, 3, _>(|axis| {
                f64::from(car.velocity[axis] - ctx.me.velocity[axis])
            });
            let ahead = delta[0] * forward[0] + delta[2] * forward[1];
            let lateral = delta[0] * right[0] + delta[2] * right[1];
            let clearance = f64::from(ctx.me.radius + car.radius) + f64::from(config.clearance);
            let closing = -(relative[0] * forward[0] + relative[2] * forward[1]);
            if ahead <= 0.0
                || delta[1] <= f64::from(car.wheel_offset)
                || lateral.abs() > clearance
                || closing <= 0.0
            {
                return None;
            }
            let speed_squared = relative.iter().map(|v| v * v).sum::<f64>();
            let dot = delta.iter().zip(relative).map(|(a, b)| a * b).sum::<f64>();
            let time = (-dot / speed_squared).clamp(0.0, horizon);
            let gap = delta
                .iter()
                .zip(relative)
                .map(|(a, b)| (a + time * b).powi(2))
                .sum::<f64>();
            (time > 0.0 && gap < clearance * clearance).then_some((car, ahead, lateral))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))?;
    let side = if lateral.abs() > f64::from(ctx.me.radius) {
        -lateral.signum()
    } else {
        1.0
    };
    let footprint = f64::from(ctx.me.radius + peer.radius);
    // A small heading change continues across the crest with the car's
    // momentum. Keep the offset within the ramp footprint until departure.
    let offset = footprint * 0.8;
    let base = aim(
        ctx.me.position,
        forward,
        distance.max(f64::from(ctx.me.wheelbase)),
    );
    let speed = f64::from(peer.velocity[0]) * forward[0]
        + f64::from(peer.velocity[2]) * forward[1]
        + (ahead - footprint).max(0.0) / horizon;
    [side, -side].into_iter().find_map(|side| {
        let target = std::array::from_fn(|axis| {
            (f64::from(base[axis]) + right[axis] * side * offset) as i32
        });
        let (lane, reach) = direction(ctx.me.position, target);
        geometry
            .navigation()
            .has_ramp_lane(ctx.track, ctx.me, lane.map(|v| v as f32), reach as f32)
            .then_some((peer.id, target, speed as f32))
    })
}

fn approaching_contact(
    me: &crate::ai::Observation,
    car: &crate::ai::Observation,
    delta: [f64; 2],
    horizon: f64,
    clearance: f64,
) -> bool {
    let relative = [
        f64::from(car.velocity[0] - me.velocity[0]),
        f64::from(car.velocity[2] - me.velocity[2]),
    ];
    if delta[0] * relative[0] + delta[1] * relative[1] >= 0.0 {
        return false;
    }
    let (_, gap) = super::super::prediction::closest_approach(delta, relative, horizon);
    gap[0] * gap[0] + gap[1] * gap[1] < clearance * clearance
}

fn passing_target(
    ctx: &Context<'_>,
    goal: DriveGoal,
    config: &Traffic,
    plan: &Plan,
    car: &crate::ai::Observation,
    ahead: f64,
    imminent: bool,
) -> Option<[i32; 2]> {
    let (forward, target_distance) = direction(ctx.me.position, plan.target);
    let right = [-forward[1], forward[0]];
    let lateral = f64::from(car.position[0] - ctx.me.position[0]) * right[0]
        + f64::from(car.position[2] - ctx.me.position[2]) * right[1];
    let side = if lateral.abs() > 10.0 {
        -lateral.signum()
    } else {
        // Both drivers choose their own right in a head-on encounter, so their
        // world-space dodges separate rather than chasing the same opening.
        1.0
    };
    let length = ahead.max(600.0).min(target_distance.max(1.0));
    let destination = aim(ctx.me.position, forward, length);
    // This is a path around traffic, not a transient wheel/slip correction.
    // Both the feedback controller and its forecast must follow that path.
    [side, -side].into_iter().find_map(|side| {
        let offset = f64::from(config.pass_offset) * side;
        let target = [
            (f64::from(destination[0]) + right[0] * offset) as i32,
            (f64::from(destination[1]) + right[1] * offset) as i32,
        ];
        passing_lane_clear(ctx, goal, config, plan, target, imminent.then_some(car.id))
            .then_some(target)
    })
}

/// Screen a candidate's space against traffic and walls, including the car
/// being passed. This linear estimate is not a collision proof. Grid footprints can overlap; allow
/// paths which separate them, but never deepen that overlap to reach a lane.
fn passing_lane_clear(
    ctx: &Context<'_>,
    goal: DriveGoal,
    config: &Traffic,
    plan: &Plan,
    target: [i32; 2],
    escape: Option<crate::race::PlayerId>,
) -> bool {
    let (travel, distance) = direction(ctx.me.position, target);
    let speed = f64::from(plan.speed).max(libm::hypot(
        f64::from(ctx.me.velocity[0]),
        f64::from(ctx.me.velocity[2]),
    ));
    let velocity = [travel[0] * speed, travel[1] * speed];
    let horizon = (f64::from(config.horizon_ms) * f64::from(LEGACY_UPDATES_PER_SECOND) / 1000.0)
        .min(distance / speed.max(1.0));
    let clear = ctx.cars.iter().all(|car| {
        if car.id == ctx.me.id
            || matches!(goal.kind, GoalKind::Combat(id) | GoalKind::Ambush(id) if id == car.id)
            || (car.position[1] - ctx.me.position[1]).abs() > 400.0
        {
            return true;
        }
        let delta = [
            f64::from(car.position[0] - ctx.me.position[0]),
            f64::from(car.position[2] - ctx.me.position[2]),
        ];
        let relative = [
            f64::from(car.velocity[0]) - velocity[0],
            f64::from(car.velocity[2]) - velocity[1],
        ];
        let (_, separation) = super::super::prediction::closest_approach(delta, relative, horizon);
        let clearance = f64::from(config.clearance) + f64::from(ctx.me.radius + car.radius);
        let initial = delta[0] * delta[0] + delta[1] * delta[1];
        let gap = separation[0] * separation[0] + separation[1] * separation[1];
        if gap >= initial.min(clearance * clearance) {
            return true;
        }
        // When an imminent impact is already inside the preferred envelope,
        // do not replace a useful dodge with straight-line braking merely
        // because neither side promises full clearance. Require the escape
        // to improve the predicted miss distance over staying on this path.
        if escape != Some(car.id) {
            return false;
        }
        let (straight, _) = direction(ctx.me.position, plan.target);
        let relative = [
            f64::from(car.velocity[0]) - straight[0] * speed,
            f64::from(car.velocity[2]) - straight[1] * speed,
        ];
        let (_, baseline) = super::super::prediction::closest_approach(delta, relative, horizon);
        gap > baseline[0] * baseline[0] + baseline[1] * baseline[1]
    });
    clear
        && ctx
            .geometry()
            .wall_clearance(
                ctx.me.position,
                [target[0] as f32, ctx.me.position[1], target[1] as f32],
                ctx.me.radius,
            )
            .is_none()
}

#[cfg(test)]
mod tests;

/// Do not merge sideways into a parallel car while our footprints overlap
/// along the road. Keeping a lane is cheaper and safer than dodging around
/// pack members; normal pursuit resumes once one car clears the other.
fn parallel_lane(
    ctx: &Context<'_>,
    goal: DriveGoal,
    config: &Traffic,
    plan: &Plan,
) -> Option<[i32; 2]> {
    let forward = match goal.kind {
        GoalKind::Race => {
            let start = goal.approach?;
            direction(start.map(|v| v as f32), [goal.target[0], goal.target[2]]).0
        }
        // A resource approach may leave the road diagonally. Its destination
        // is not the direction of the parallel traffic we must first clear.
        GoalKind::Repair(_) | GoalKind::Power(_) => {
            let tangent = ctx.me.route?.tangent;
            [f64::from(tangent[0]), f64::from(tangent[2])]
        }
        _ => return None,
    };
    let yaw = f64::from(ctx.me.pose.yaw).to_radians();
    let heading = [-libm::sin(yaw), -libm::cos(yaw)];
    if heading[0] * forward[0] + heading[1] * forward[1] < std::f64::consts::FRAC_1_SQRT_2 {
        return None;
    }
    let right = [-forward[1], forward[0]];
    let turn = (f64::from(plan.target[0]) - f64::from(ctx.me.position[0])) * right[0]
        + (f64::from(plan.target[1]) - f64::from(ctx.me.position[2])) * right[1];
    let mut ramp_traffic = false;
    let near = ctx.cars.iter().any(|car| {
        if car.id == ctx.me.id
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
        let adjacent = lateral.abs() < radius + f64::from(config.pass_offset)
            && lateral * turn > 0.0
            && alignment > std::f64::consts::FRAC_1_SQRT_2;
        if adjacent && matches!(goal.kind, GoalKind::Race) {
            // Check the space ahead at powered pace, including while the grid
            // is still accelerating. Keep an existing lane only when the
            // ordinary aim would merge into the other car's corridor.
            let speed = ctx.me.powered_speed().max(car.powered_speed());
            let headway = f64::from(speed * LEGACY_UPDATES_PER_SECOND)
                * f64::from(config.horizon_ms)
                / 1000.0;
            ramp_traffic |= along > 0.0
                && along < radius + headway
                && lateral.abs() >= radius
                && lateral.abs() <= turn.abs() + radius;
        }
        adjacent && along.abs() < radius
    });
    let (_, distance) = direction(ctx.me.position, plan.target);
    let target = aim(ctx.me.position, forward, distance);
    if !near {
        let reach = f64::from(ctx.me.powered_speed() * LEGACY_UPDATES_PER_SECOND)
            * f64::from(config.horizon_ms)
            / 1000.0;
        if !ramp_traffic
            || !super::super::checkpoint::ground_lane_is_preserved(ctx, target)
            || !ctx.geometry().navigation().has_ramp_lane(
                ctx.track,
                ctx.me,
                forward.map(|axis| axis as f32),
                reach.min(distance) as f32,
            )
        {
            return None;
        }
    }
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
