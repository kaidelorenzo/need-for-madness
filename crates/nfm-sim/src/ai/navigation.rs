//! Advisory route guidance, reprojected from the current car position every tick.
//! Only the next race checkpoint constrains progress; intermediate markers are not tasks.
mod pace;
mod pursuit;
use super::{Context, DriveGoal, GoalKind};
pub(super) use pace::prepare;
pub(super) use pursuit::segment_end;

#[derive(Clone, Copy)]
pub(super) struct RoutePlan {
    pub goal: DriveGoal,
    pub corridor: u16,
}

pub(super) fn goal(ctx: &Context<'_>, config: &super::config::Racing) -> DriveGoal {
    let route_index = ctx.me.route.and_then(|position| position.marker);
    let segment_end = route_index.map(|index| pursuit::segment_end(ctx.track, index));
    let gate = ctx
        .track
        .next_checkpoint(ctx.progress)
        .expect("validated checkpoint progress");
    let gate_position = crate::world::position([gate.x, gate.y, gate.z]);
    let point = segment_end.map_or_else(
        || gate_position,
        |index| crate::world::position(ctx.track.racing_route()[index].position),
    );
    let [x, z] = [point[0], point[2]];
    let direct = [x, z];
    let ([mut x, mut z], mut next) = if let Some(route_index) = route_index {
        let preview_speed = ctx.me.powered_speed().max(ctx.me.speed.abs());
        pursuit::target(
            ctx.track,
            route_index,
            ctx.me.position,
            // A low-speed centerline merge must still leave room to accelerate
            // and turn; a near-zero preview makes adjacent grid lanes converge.
            preview_speed,
            preview_ms(ctx, config, segment_end, preview_speed),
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
            .find(|&index| route[index].guides_racing())
            .map(|index| crate::world::position(route[index].position))
    });
    // A route's outgoing leg is only useful after its gate is collected.
    // Beyond an uncollected gate, approach from our present side instead of
    // letting path pursuit advance onto the outgoing road. Use the actual
    // collection plane, not the incoming road's heading: diagonal approaches
    // and lateral displacements need not have crossed the gate's plane.
    let axis = match gate.axis {
        crate::race::Axis::X => 0,
        crate::race::Axis::Z => 2,
    };
    let returning = point == gate_position
        && approach.is_some_and(|before| {
            (f64::from(ctx.me.position[axis]) - f64::from(gate_position[axis]))
                * f64::from(gate_position[axis] - before[axis])
                > 0.0
        });
    DriveGoal {
        approach: if returning { None } else { approach },
        target: if returning {
            [
                gate_position[0],
                ctx.me.position[1] as i32,
                gate_position[2],
            ]
        } else {
            [x, ctx.me.position[1] as i32, z]
        },
        next: if returning { None } else { next },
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
fn preview_ms(
    ctx: &Context<'_>,
    config: &super::config::Racing,
    corner: Option<usize>,
    preview_speed: f32,
) -> u16 {
    let Some(corner) = corner.filter(|_| config.lookahead_ms > 0) else {
        return config.lookahead_ms;
    };
    let route = ctx.track.racing_route();
    let Some(next) = pursuit::continuation(ctx.track, corner) else {
        return config.lookahead_ms;
    };
    let previous = (1..route.len())
        .map(|d| (corner + route.len() - d) % route.len())
        .find(|&i| route[i].guides_racing())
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
    let length = libm::hypot(outgoing[0], outgoing[1]);
    if angle <= f64::EPSILON || length <= f64::EPSILON {
        return config.lookahead_ms;
    }
    // In traffic keep the shorter steering chord. Leave the lateral space
    // needed for a wider approach to the local avoidance controller.
    let turn = super::motion::turn_seconds(ctx.me, angle);
    let rate = f64::from(crate::race::LEGACY_UPDATES_PER_SECOND);
    let reach = turn * f64::from(preview_speed) * rate + f64::from(config.corridor_width);
    if ctx.cars.iter().any(|other| {
        other.active
            && other.id != ctx.me.id
            && super::distance(ctx.me.position, [other.position[0], other.position[2]]) < reach
    }) {
        return config.lookahead_ms.max((turn * 1000.0).ceil() as u16);
    }
    // Even at full grip, momentum carries the car across the bend as its
    // tyres change velocity. With linear correction the mean residual
    // velocity is half the initial mismatch.
    let alignment = super::motion::tyre_alignment_seconds(
        ctx.me,
        outgoing.map(|v| v / length),
        ctx.geometry().grip_scale(ctx.me.position),
    );
    // Bound the extra chord by the available corridor, especially on ice.
    let travel = f64::from(ctx.me.velocity[0].hypot(ctx.me.velocity[2])) * rate;
    let extra = 0.5 * (alignment * travel).min(f64::from(config.corridor_width))
        / (f64::from(preview_speed) * rate).max(1.0);
    let seconds = turn + extra;
    let milliseconds = (seconds * 1000.0).ceil() as u16;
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
            planning_lead: 0,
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
                    source_object: None,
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

    #[test]
    fn an_uncollected_gate_can_be_approached_from_its_far_side() {
        let goal = at([-12000.0, 0.0, -10000.0], 1);
        assert_eq!([goal.target[0], goal.target[2]], [-10000, -10000]);
        assert_eq!(goal.approach, None, "return from the current position");
        assert_eq!(
            goal.next, None,
            "collect before following the outgoing road"
        );
    }

    #[test]
    fn a_diagonal_approach_is_not_an_overshoot_of_the_actual_gate_plane() {
        // The incoming road runs diagonally from (-10000, -10000). This
        // displacement is beyond its perpendicular arrival plane, but still
        // on the original side of the axis-Z checkpoint's collection plane.
        let goal = at([10000.0, 0.0, -500.0], 0);
        assert_eq!([goal.target[0], goal.target[2]], [0, 0]);
        assert!(goal.approach.is_some());
        assert!(goal.next.is_some());
    }
}
