//! Speed advice for the strategic planner. The driver still owns all inputs.
use super::{Context, DriveGoal, RoutePlan, pursuit};
use crate::ai::motion;

pub(in crate::ai) fn prepare(ctx: &Context<'_>, route: RoutePlan) -> DriveGoal {
    let mut goal = route.goal;
    if goal.approach.is_none() || ctx.me.speed <= 0.0 || ctx.me.contact.capsized {
        return goal;
    }
    if let Some(launch) = launch_line(ctx, route) {
        return launch;
    }
    goal.speed_limit = corner_limit(ctx, route);
    goal
}

fn corner_limit(ctx: &Context<'_>, route: RoutePlan) -> Option<u16> {
    let car = ctx.me;
    let road = car.route?;
    let corner = pursuit::segment_end(ctx.track, road.marker?);
    let point = &ctx.track.racing_route()[corner];
    let at = crate::world::position(point.position);
    if point.kind > 0
        && ctx.laps_remaining() == 1
        && ctx.progress.next_checkpoint + 1 == ctx.track.checkpoints.len()
    {
        return None;
    }
    let exit = pursuit::segment_end(ctx.track, pursuit::next_marker(ctx.track, corner)?);
    let next = crate::world::position(ctx.track.racing_route()[exit].position);
    let dx = (next[0] - at[0]) as f32;
    let dz = (next[2] - at[2]) as f32;
    let length = dx.hypot(dz);
    if length < 1.0 {
        return None;
    }
    let cosine = ((road.tangent[0] * dx + road.tangent[2] * dz) / length).clamp(-1.0, 1.0);
    let along = |x, z| x * road.tangent[0] + z * road.tangent[2];
    let distance = along(
        at[0] as f32 - car.position[0],
        at[2] as f32 - car.position[2],
    );
    let speed = along(car.velocity[0], car.velocity[2]);
    if cosine > 0.0
        || speed <= 0.0
        || distance <= 0.0
        || road.lateral_offset.abs() > f32::from(route.corridor)
    {
        return None;
    }
    // During a constant-radius turn the greatest distance inside the two
    // straights is R*(1-cos(angle/2)). At a required gate we cannot start
    // cutting early, so reserve the full radius for the exit instead.
    let half_cos = libm::sqrtf(f32::midpoint(1.0, cosine));
    let fraction = if point.kind > 0 { 1.0 } else { 1.0 - half_cos };
    let room = (f32::from(route.corridor) - car.radius).max(car.wheelbase);
    let yaw = (36.0 / motion::steering_denominator(speed)).to_radians();
    let grip = (car.handling.grip * ctx.geometry().grip_scale(car.position))
        .max(car.handling.minimum_grip);
    // Respect both the steering radius and the distance needed to shed
    // incoming velocity on this material. Use authored updates throughout.
    let tangent = libm::sqrtf(0.5 * (1.0 - cosine)) / half_cos.max(0.01);
    // A short exit must straighten before its next corner or checkpoint.
    let radius = (room / fraction).min(length / tangent).max(car.wheelbase);
    let target = (radius * yaw).min(libm::sqrtf(grip * radius)).max(30.0);
    if speed <= target || car.braking() <= 0.0 {
        return None;
    }
    let turn_in = if point.kind > 0 {
        0.0
    } else {
        (radius * tangent).min(room + radius)
    };
    let remaining = (distance - turn_in - car.wheelbase).max(0.0);
    let limit = libm::sqrtf(target * target + 2.0 * car.braking() * remaining);
    (limit + 3.0 < car.speed).then(|| speed_limit(limit))
}

fn speed_limit(speed: f32) -> u16 {
    u16::try_from(speed.round() as i32).unwrap_or(u16::MAX)
}

/// Check the actual racing chord, even at full power when no stunt is sought.
fn launch_line(ctx: &Context<'_>, route: RoutePlan) -> Option<DriveGoal> {
    let car = ctx.me;
    let view = ctx.geometry();
    let direction = |point: [f32; 3]| {
        let x = point[0] - car.position[0];
        let z = point[2] - car.position[2];
        let length = x.hypot(z);
        (length > car.wheelbase).then(|| [x / length, z / length])
    };
    let forward = direction(route.goal.target.map(|v| v as f32))?;
    let along = forward[0] * car.velocity[0] + forward[1] * car.velocity[2];
    if along < 0.9 * car.speed || car.braking() <= 0.0 {
        return None;
    }
    // Only inspect ramps inside the braking horizon. Reject a distant lane
    // behind a closer crest even when both belong to the same feature.
    let reach = car.speed * car.speed / (2.0 * car.braking()) + car.wheelbase;
    let end = [
        car.position[0] + forward[0] * reach,
        car.position[1],
        car.position[2] + forward[1] * reach,
    ];
    if !view.incline_between(car.position, end, car.radius) {
        return None;
    }
    let lane = |heading| {
        view.navigation()
            .takeoffs(ctx.track, car, heading, reach)
            .min_by(|a, b| a.distance.total_cmp(&b.distance))
    };
    let current = car.route?;
    let direct = lane(forward)?;
    if direct.distance <= car.wheelbase || direct.distance >= current.distance_to_gate {
        return None;
    }
    let mut flight = car.clone();
    flight.position = direct.origin;
    flight.velocity = direct.velocity(car, car.speed);
    let landing = view.landing(&flight)?;
    let road = view.project(landing.surface.position, car.pose.yaw, ctx.progress)?;
    let width = f32::from(route.corridor);
    if road.landing_deviation(landing.surface.position) <= width
        && preserves_gate(ctx, &flight, landing.seconds)
    {
        return None;
    }
    // Try steering towards the road at touchdown first. A diagonal is only
    // usable if the whole car fits and it can align before leaving the ramp.
    let corrected = direction(road.center).and_then(|heading| {
        if (heading[0] - forward[0]).abs() + (heading[1] - forward[1]).abs() < f32::EPSILON {
            return None;
        }
        let other = lane(heading)?;
        (other.ramp == direct.ramp
            && other.distance < current.distance_to_gate
            && other.distance
                > motion::alignment_distance(car, heading, view.grip_scale(car.position)))
        .then_some(other)
    });
    for fraction in [1.0, 0.9, 0.8, 0.7, 0.6, 0.5] {
        let speed = car.speed * fraction;
        for takeoff in corrected
            .iter()
            .chain((speed < car.speed).then_some(&direct))
        {
            if car.speed * car.speed - speed * speed > 2.0 * car.braking() * takeoff.distance {
                continue;
            }
            flight.position = takeoff.origin;
            flight.velocity = takeoff.velocity(car, speed);
            let Some(impact) = view.landing(&flight) else {
                continue;
            };
            let point = impact.surface.position;
            if view
                .project(point, car.pose.yaw, ctx.progress)
                .is_some_and(|p| {
                    p.landing_deviation(point) <= width && p.distance >= current.distance
                })
                && preserves_gate(ctx, &flight, impact.seconds)
                && view.flight_is_clear(
                    &flight,
                    crate::input::Input::NEUTRAL,
                    0.0,
                    impact.seconds,
                    car.radius.max(car.wheel_offset),
                )
            {
                return Some(DriveGoal {
                    speed_limit: Some(speed_limit(speed)),
                    target: takeoff.origin.map(|v| v as i32),
                    next: Some(point.map(|v| v as i32)),
                    ..route.goal
                });
            }
        }
    }
    None
}

fn preserves_gate(ctx: &Context<'_>, flight: &crate::ai::Observation, seconds: f32) -> bool {
    crate::ai::checkpoint::flight_is_preserved(
        &Context { me: flight, ..*ctx },
        crate::ai::GoalKind::Race,
        crate::input::Input::NEUTRAL,
        0.0,
        seconds,
    )
}
