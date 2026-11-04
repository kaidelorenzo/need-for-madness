//! Advisory route guidance, reprojected from the current car position every tick.
//! Only the next race checkpoint constrains progress; intermediate markers are not tasks.
mod pursuit;
use super::{Context, DriveGoal, GoalKind};
pub(super) use pursuit::segment_end;

#[derive(Clone, Copy)]
pub(super) struct RoutePlan {
    pub goal: DriveGoal,
    pub corridor: u16,
}

pub(super) fn goal(ctx: &Context<'_>, config: &super::config::Racing) -> DriveGoal {
    let route_index = ctx.me.route.and_then(|position| position.marker);
    let segment_end = route_index.map(|index| pursuit::segment_end(ctx.track, index));
    let point = segment_end.map_or_else(
        || {
            let gate = ctx
                .track
                .next_checkpoint(ctx.progress)
                .expect("validated checkpoint progress");
            crate::world::position([gate.x, gate.y, gate.z])
        },
        |index| crate::world::position(ctx.track.racing_route()[index].position),
    );
    let [x, z] = [point[0], point[2]];
    let direct = [x, z];
    let ([mut x, mut z], mut next) = if let Some(route_index) = route_index {
        pursuit::target(
            ctx.track,
            route_index,
            ctx.me.position,
            // A low-speed centerline merge must still leave room to accelerate
            // and turn; a near-zero preview makes adjacent grid lanes converge.
            ctx.me.powered_speed().max(ctx.me.speed.abs()),
            preview_ms(ctx, config, segment_end),
            config.corridor_width,
        )
    } else {
        ([x, z], None)
    };
    // A lookahead target is a direct steering chord, not permission to
    // cut through a wall between route segments. When blocked, give obstacle
    // planning the end of this straight segment, rather than an intermediate
    // hint which can lie on a collider. Only its bend/gate bounds the detour.
    if [x, z] != direct
        && ctx
            .geometry()
            .wall_clearance(
                ctx.me.position,
                [x as f32, ctx.me.position[1], z as f32],
                ctx.me.radius,
            )
            .is_some()
    {
        [x, z] = direct;
        next = segment_end.and_then(|index| pursuit::continuation(ctx.track, index));
    }
    let route = ctx.track.racing_route();
    let approach = route_index.and_then(|route_index| {
        (1..=route.len())
            .map(|offset| (route_index + route.len() - offset) % route.len())
            .find(|&index| route[index].kind != -3)
            .map(|index| crate::world::position(route[index].position))
    });
    DriveGoal {
        approach,
        target: [x, ctx.me.position[1] as i32, z],
        next,
        speed_limit: None,
        kind: GoalKind::Race,
    }
}

/// Include the wheel's source steering response and the upcoming heading change.
/// A fixed preview shorter than the actuator's turn cannot anticipate that bend.
#[allow(
    clippy::cast_sign_loss,
    reason = "Nonnegative geometric angle and positive steering rates produce a duration"
)]
fn preview_ms(ctx: &Context<'_>, config: &super::config::Racing, corner: Option<usize>) -> u16 {
    let Some(corner) = corner.filter(|_| config.lookahead_ms > 0) else {
        return config.lookahead_ms;
    };
    let route = ctx.track.racing_route();
    let Some(next) = pursuit::continuation(ctx.track, corner) else {
        return config.lookahead_ms;
    };
    let previous = (1..route.len())
        .map(|d| (corner + route.len() - d) % route.len())
        .find(|&i| route[i].kind != -3)
        .unwrap_or(corner);
    let at = crate::world::position(route[corner].position);
    let before = crate::world::position(route[previous].position);
    let incoming = [f64::from(at[0] - before[0]), f64::from(at[2] - before[2])];
    let outgoing = [f64::from(next[0] - at[0]), f64::from(next[2] - at[2])];
    let angle = libm::atan2(
        (incoming[0] * outgoing[1] - incoming[1] * outgoing[0]).abs(),
        incoming[0] * outgoing[0] + incoming[1] * outgoing[1],
    )
    .to_degrees();
    if angle <= f64::EPSILON || ctx.me.handling.turn <= 0 {
        return config.lookahead_ms;
    }
    let clock = f64::from(crate::race::LEGACY_UPDATES_PER_SECOND);
    let onset = 36.0 / (f64::from(ctx.me.handling.turn) * clock);
    let denominator =
        super::motion::steering_denominator(ctx.me.powered_speed().max(ctx.me.speed.abs())).abs();
    let turning = angle * f64::from(denominator) / (36.0 * clock);
    // Wheel angle ramps linearly, so its mean yaw-rate deficit is half the onset.
    let milliseconds = ((turning + onset * 0.5) * 1000.0).ceil() as u16;
    milliseconds.max(config.lookahead_ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ai::perception::{TrackIndex, TrackView},
        input::Input,
        race::{Axis, Checkpoint, Progress, Simulation, Track},
        stage::RoutePoint,
    };

    fn track() -> Track {
        Track {
            trackers: vec![],
            checkpoints: vec![
                Checkpoint {
                    x: 0,
                    y: 250,
                    z: 0,
                    axis: Axis::Z,
                },
                Checkpoint {
                    x: -10000,
                    y: 250,
                    z: 10000,
                    axis: Axis::X,
                },
            ],
            route: vec![
                RoutePoint {
                    position: [0, 250, 0],
                    kind: 1,
                },
                RoutePoint {
                    position: [0, 250, 10000],
                    kind: 0,
                },
                RoutePoint {
                    position: [-10000, 250, 10000],
                    kind: 2,
                },
            ],
            ..Track::default()
        }
    }
    fn at(position: [f32; 3], checkpoint: usize) -> DriveGoal {
        at_on(&track(), position, checkpoint)
    }
    fn at_on(track: &Track, position: [f32; 3], checkpoint: usize) -> DriveGoal {
        let index = TrackIndex::new(track);
        let view = TrackView {
            track,
            index: &index,
        };
        let mut sim = Simulation::default();
        sim.step([Input::NEUTRAL; 2]);
        let snapshot = sim.snapshot();
        let progress = Progress {
            next_checkpoint: checkpoint,
            ..Progress::default()
        };
        let mut me = sim.ai_observations()[0].clone();
        me.position = position;
        me.pose.position = position;
        me.speed = 200.0;
        me.route = view.project(position, me.pose.yaw, &progress);
        let ctx = Context {
            prediction: None,
            track,
            index: &index,
            me: &me,
            cars: std::slice::from_ref(&me),
            progress: &progress,
            race: &snapshot.race,
            hz: 120,
        };
        goal(&ctx, &crate::ai::config::Racing::default())
    }
    #[test]
    fn a_blocked_hint_does_not_become_the_end_of_the_obstacle_detour() {
        let track = Track {
            trackers: [-90, 90]
                .map(|zy| crate::legacy_physics::Tracker {
                    x: 0,
                    y: 0,
                    z: 1000,
                    radx: 500,
                    rady: 1000,
                    radz: 100,
                    xy: 0,
                    zy,
                    skid: 0,
                    damage: 1,
                    notwall: false,
                })
                .to_vec(),
            checkpoints: vec![
                Checkpoint {
                    x: 0,
                    y: 250,
                    z: 0,
                    axis: Axis::Z,
                },
                Checkpoint {
                    x: 0,
                    y: 250,
                    z: 5000,
                    axis: Axis::Z,
                },
            ],
            route: [0, 1000, 2000, 5000]
                .into_iter()
                .enumerate()
                .map(|(i, z)| RoutePoint {
                    position: [0, 250, z],
                    kind: i8::from(i == 0 || i == 3),
                })
                .collect(),
            ..Track::default()
        };
        let position = [0.0, 0.0, -100.0];
        let selected = at_on(&track, position, 1);
        assert_eq!([selected.target[0], selected.target[2]], [0, -5000]);
        let index = TrackIndex::new(&track);
        let view = TrackView {
            track: &track,
            index: &index,
        };
        assert!(
            view.ground_route(position, selected.target.map(|v| v as f32), 200.0)
                .is_ok()
        );
    }

    #[test]
    fn route_guidance_reprojects_after_a_wide_turn_or_displacement() {
        let incoming = at([0.0, 0.0, -5000.0], 1);
        assert_eq!(incoming.target[0], 0);
        assert!((-10000..-5000).contains(&incoming.target[2]));
        let outgoing = at([-3000.0, 0.0, -15000.0], 1);
        assert!(
            outgoing.target[0] < -3000,
            "rejoin forward rather than return to the corner: {outgoing:?}"
        );
        // Being knocked back changes the useful route again. There is no
        // monotonic waypoint cursor which can trap the car on its old leg.
        assert_eq!(at([0.0, 0.0, -5000.0], 1), incoming);
    }
    #[test]
    fn geometric_route_projection_cannot_collect_a_missed_gate() {
        let before = at([0.0, 0.0, -500.0], 0);
        assert_eq!([before.target[0], before.target[2]], [0, 0]);
        let after = at([0.0, 0.0, -500.0], 1);
        assert_eq!(after.target[0], 0);
        assert!(after.target[2] < -500 && after.target[2] >= -10000);
    }
}
