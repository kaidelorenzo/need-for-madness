//! Keep a clear overflight or qualify a diagonal runway and side exit.
use super::{Context, config};
use crate::{ai::perception::Launch, input::Input, race::LEGACY_UPDATES_PER_SECOND};

/// The runway can be on the racing line while the landing overshoots a bend.
/// Project against the current checkpoint leg so a nearby road cannot qualify it.
pub(super) fn on_course(ctx: &Context<'_>, point: [f32; 3], corridor: u16) -> bool {
    ctx.geometry()
        .project(point, ctx.me.pose.yaw, ctx.progress)
        .is_some_and(|road| road.landing_deviation(point) <= f32::from(corridor))
}

pub(super) enum Alternative {
    Overflight,
    Angled(Launch, [i32; 3]),
    Skip,
}

pub(super) fn alternative(
    ctx: &Context<'_>,
    launch: &Launch,
    stunts: &config::Stunts,
    speed: f32,
    corridor: u16,
) -> Option<Alternative> {
    let view = ctx.geometry();
    let gate = ctx.track.next_checkpoint(ctx.progress)?;
    let target = crate::world::position([gate.x, gate.y, gate.z]).map(|v| v as f32);
    let tangent = launch.velocity.map(|v| v / ctx.me.speed);
    let horizontal = tangent[0].hypot(tangent[2]);
    let braking = ctx.me.braking();
    if horizontal <= f32::EPSILON || braking <= f32::EPSILON {
        return None;
    }
    let direction = [tangent[0] / horizontal, tangent[2] / horizontal];
    let forward = |origin: [f32; 3], distance: f32| {
        [
            origin[0] + direction[0] * distance,
            origin[1],
            origin[2] + direction[1] * distance,
        ]
    };
    let along = |origin: [f32; 3], end: [f32; 3]| {
        (end[0] - origin[0]) * direction[0] + (end[2] - origin[2]) * direction[1]
    };
    let margin = ctx.me.radius.max(ctx.me.wheel_offset);
    let mut car = ctx.me.clone();
    car.position = launch.origin;
    car.pose.yaw = libm::atan2f(-direction[0], -direction[1]).to_degrees();
    car.attitude = [0.0, 0.0];
    let boosted = Input::from_bits(Input::HANDBRAKE | Input::UP | Input::DOWN).unwrap();
    let braking_space = |velocity: f32| {
        // Allow a quarter second to regain ground control before braking.
        velocity * velocity / (2.0 * braking) + velocity * LEGACY_UPDATES_PER_SECOND * 0.25
    };
    car.velocity = tangent.map(|v| v * speed);
    let direct = view.landing(&car)?;
    // Probe the road from a nearer touchdown. The fast arc may overfly
    // the face, in which case it must clear the full airborne footprint.
    car.velocity = tangent.map(|v| v * speed * 0.5);
    let near = view.landing(&car)?.surface.position;
    let search = (along(near, direct.surface.position) + braking_space(speed * horizontal))
        .min(along(near, target));
    if search <= 0.0 {
        return None;
    }
    let road = [near[0], near[1] + car.wheel_offset, near[2]];
    let wall = view.wall_clearance(road, forward(road, search), margin)?;
    car.velocity = tangent.map(|v| v * speed);
    let available = |position| wall.distance - along(near, position);
    if available(direct.surface.position) < 0.0
        && view.flight_is_clear(&car, Input::NEUTRAL, 0.0, direct.seconds, margin)
    {
        return Some(Alternative::Overflight);
    }
    // Keep a viable fast launch if an ordinary boost can carry it over the face.
    let lift_budget = (direct.seconds - f32::from(stunts.landing_margin_ms) / 1000.0)
        .min(f32::from(stunts.max_maneuver_ms) / 1000.0)
        .clamp(0.0, 1.0);
    if lift_budget > 0.0
        && let Some(lifted) = view.landing_with_air_input(&car, boosted, lift_budget)
        && available(lifted.surface.position) < 0.0
        && view.flight_is_clear(&car, boosted, lift_budget, lifted.seconds, margin)
    {
        return Some(Alternative::Overflight);
    }
    let pass_distance = (wall.distance + 3.0 * margin).min(along(road, target));
    Some(
        angled_line(ctx, launch, direction, road, pass_distance, speed, corridor)
            .map_or(Alternative::Skip, |(launch, target)| {
                Alternative::Angled(launch, target)
            }),
    )
}

fn angled_line(
    ctx: &Context<'_>,
    launch: &Launch,
    forward: [f32; 2],
    road: [f32; 3],
    pass_distance: f32,
    speed: f32,
    corridor: u16,
) -> Option<(Launch, [i32; 3])> {
    let view = ctx.geometry();
    let margin = ctx.me.radius.max(ctx.me.wheel_offset);
    let across = [-forward[1], forward[0]];
    for angle in [8.0_f32, 12.0, 16.0, 20.0] {
        for side in [1.0_f32, -1.0] {
            let radians = (angle * side).to_radians();
            let direction = std::array::from_fn(|i| {
                forward[i] * libm::cosf(radians) + across[i] * libm::sinf(radians)
            });
            let offset = if side < 0.0 {
                launch.lateral_clearance[0]
            } else {
                launch.lateral_clearance[1]
            } * 0.5;
            let start = [
                launch.origin[0] + across[0] * offset,
                launch.origin[1],
                launch.origin[2] + across[1] * offset,
            ];
            let Some(angled) = view.angled_launch(ctx.me, launch, start, direction) else {
                continue;
            };
            let mut flight = ctx.me.clone();
            flight.position = angled.origin;
            flight.velocity = angled.velocity.map(|v| v * speed / ctx.me.speed);
            let Some(landing) = view.landing(&flight) else {
                continue;
            };
            if !on_course(ctx, landing.surface.position, corridor)
                || !view.flight_is_clear(&flight, Input::NEUTRAL, 0.0, landing.seconds, margin)
                || !super::super::checkpoint::flight_is_preserved(
                    &Context {
                        me: &flight,
                        ..*ctx
                    },
                    super::GoalKind::Power(launch.ramp),
                    Input::NEUTRAL,
                    0.0,
                    landing.seconds,
                )
            {
                continue;
            }
            let point = landing.surface.position;
            let along = (point[0] - road[0]) * forward[0] + (point[2] - road[2]) * forward[1];
            let travel = (pass_distance - along).max(0.0)
                / (direction[0] * forward[0] + direction[1] * forward[1]);
            let end = [
                point[0] + direction[0] * travel,
                point[1] + flight.wheel_offset,
                point[2] + direction[1] * travel,
            ];
            let grounded = [point[0], end[1], point[2]];
            if view.wall_clearance(grounded, end, margin).is_none() {
                tracing::trace!(
                    target: crate::ai::diagnostics::TARGET,
                    angle = angle * side, ramp = launch.ramp, "angled power ramp exit"
                );
                return Some((angled, end.map(|v| v as i32)));
            }
        }
    }
    None
}
