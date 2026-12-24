//! Blend toward the outgoing path at bends, without skipping checkpoint gates.
use super::super::distance;
use crate::race::{LEGACY_UPDATES_PER_SECOND, Track};
pub(super) fn target(
    track: &Track,
    route: usize,
    position: [f32; 3],
    speed: f32,
    milliseconds: u16,
    corridor: u16,
) -> ([i32; 2], Option<[i32; 3]>) {
    let points = track.racing_route();
    // Preview through intermediate markers on straight sections as well as
    // bends, so passing a marker cannot suddenly reverse the steering target.
    let previous = (1..=points.len())
        .map(|offset| (route + points.len() - offset) % points.len())
        .find(|&index| points[index].guides_racing())
        .unwrap_or(route);
    let previous = crate::world::position(points[previous].position);
    let route = segment_end(track, route);
    let endpoint = crate::world::position(points[route].position);
    let target = [endpoint[0], endpoint[2]];
    if milliseconds == 0 {
        return (target, continuation(track, route));
    }
    // Away from the road, join it at a shallow forward angle instead of
    // steering directly at a marker behind the nearest point on the road.
    // A gate or corner bounds the merge; straight intermediate markers do not.
    if let Some(aim) = rejoin(position, previous, target, speed, milliseconds, corridor) {
        return (
            aim,
            if aim == target {
                continuation(track, route)
            } else {
                Some(endpoint)
            },
        );
    }
    let mut remaining =
        f64::from(speed.abs()) * f64::from(LEGACY_UPDATES_PER_SECOND) * f64::from(milliseconds)
            / 1000.0
            - distance(position, target.map(|v| v as f32));
    let mut target = target;
    let mut index = route;
    for _ in 0..points.len() {
        if remaining <= 0.0 || points[index].kind > 0 {
            break;
        }
        index = (index + 1) % points.len();
        let point = &points[index];
        if !point.guides_racing() {
            continue;
        }
        let next = crate::world::position(point.position);
        let delta = [
            f64::from(next[0]) - f64::from(target[0]),
            f64::from(next[2]) - f64::from(target[1]),
        ];
        let length = libm::sqrt(delta[0] * delta[0] + delta[1] * delta[1]);
        if length > remaining {
            return (
                [
                    (f64::from(target[0]) + delta[0] * remaining / length) as i32,
                    (f64::from(target[1]) + delta[1] * remaining / length) as i32,
                ],
                Some(next),
            );
        }
        target = [next[0], next[2]];
        remaining -= length;
    }
    (target, continuation(track, index))
}
/// Collinear hints do not define separate arrival tasks, even without corner
/// anticipation. Follow the straight segment through them to its bend or gate.
pub(in crate::ai) fn segment_end(track: &Track, route: usize) -> usize {
    let points = track.racing_route();
    let previous = (1..=points.len())
        .map(|offset| (route + points.len() - offset) % points.len())
        .find(|&index| points[index].guides_racing())
        .unwrap_or(route);
    let start = crate::world::position(points[previous].position);
    let end = crate::world::position(points[route].position);
    straight_end(track, route, [end[0] - start[0], end[2] - start[2]])
}

/// Extend a merge only through collinear forward markers, stopping at gates.
fn straight_end(track: &Track, route: usize, incoming: [i32; 2]) -> usize {
    let points = track.racing_route();
    let incoming = incoming.map(i64::from);
    if incoming == [0, 0] {
        return route;
    }
    let mut end = route;
    for _ in 0..points.len() {
        if points[end].kind > 0 {
            break;
        }
        let Some(next) = (1..points.len())
            .map(|offset| (end + offset) % points.len())
            .find(|&index| points[index].guides_racing())
        else {
            break;
        };
        let start = points[end].position;
        let finish = points[next].position;
        // Reflect source Z to match the incoming world-space direction.
        let outgoing = [
            i64::from(finish[0]) - i64::from(start[0]),
            i64::from(start[2]) - i64::from(finish[2]),
        ];
        if incoming[0] * outgoing[1] - incoming[1] * outgoing[0] != 0
            || incoming[0] * outgoing[0] + incoming[1] * outgoing[1] < 0
        {
            break;
        }
        end = next;
    }
    end
}

fn rejoin(
    position: [f32; 3],
    start: [i32; 3],
    end: [i32; 2],
    speed: f32,
    milliseconds: u16,
    corridor: u16,
) -> Option<[i32; 2]> {
    let delta = [f64::from(end[0] - start[0]), f64::from(end[1] - start[2])];
    let length = libm::sqrt(delta[0] * delta[0] + delta[1] * delta[1]);
    if length < 1.0 {
        return None;
    }
    let direction = delta.map(|v| v / length);
    let offset = [
        f64::from(position[0]) - f64::from(start[0]),
        f64::from(position[2]) - f64::from(start[2]),
    ];
    let along = offset[0] * direction[0] + offset[1] * direction[1];
    let cross = (offset[0] * direction[1] - offset[1] * direction[0]).abs();
    if along >= length {
        return None;
    }
    let preview =
        f64::from(speed.abs()) * f64::from(LEGACY_UPDATES_PER_SECOND) * f64::from(milliseconds)
            / 1000.0;
    // Outside the racing corridor, use the lateral error as the merge length.
    // A high cruising speed otherwise makes the aim follow the road far ahead
    // and leaves the car parallel to the racing line for longer.
    let merge = if cross > f64::from(corridor) {
        cross
    } else {
        preview.max(cross)
    };
    let ahead = (along + merge).clamp(0.0, length);
    if cross <= f64::from(corridor) && ahead >= length {
        // Close enough for corner preview to spend its remaining lookahead on
        // the outgoing segment. Farther away, track the line ahead instead of
        // aiming at its distant endpoint and tolerating sustained drift.
        return None;
    }
    Some([
        (f64::from(start[0]) + direction[0] * ahead) as i32,
        (f64::from(start[2]) + direction[1] * ahead) as i32,
    ])
}
pub(super) fn continuation(track: &Track, route: usize) -> Option<[i32; 3]> {
    next_marker(track, route)
        .map(|index| crate::world::position(track.racing_route()[index].position))
}

pub(super) fn next_marker(track: &Track, route: usize) -> Option<usize> {
    let points = track.racing_route();
    (1..points.len())
        .map(|offset| (route + offset) % points.len())
        .find(|&index| points[index].guides_racing())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::RoutePoint;
    #[test]
    fn straight_guidance_skips_collinear_hints_but_stops_at_the_gate() {
        let track = Track {
            route: vec![
                RoutePoint {
                    position: [0, 250, 0],
                    kind: 1,
                },
                RoutePoint {
                    position: [0, 250, 500],
                    kind: 0,
                },
                RoutePoint {
                    position: [0, 250, 1000],
                    kind: 0,
                },
                RoutePoint {
                    position: [0, 250, 2000],
                    kind: 2,
                },
                RoutePoint {
                    position: [0, 250, 2500],
                    kind: 0,
                },
            ],
            ..Track::default()
        };
        assert_eq!(segment_end(&track, 1), 3);
        assert_eq!(segment_end(&track, 3), 3);
        assert_eq!(straight_end(&track, 1, [0, 0]), 1);
    }

    fn target(
        track: &Track,
        route: usize,
        position: [f32; 3],
        speed: f32,
        milliseconds: u16,
    ) -> [i32; 2] {
        super::target(track, route, position, speed, milliseconds, 2000).0
    }
    fn track() -> Track {
        Track {
            route: vec![
                RoutePoint {
                    position: [0, 250, 0],
                    kind: 0,
                },
                RoutePoint {
                    position: [0, 250, 1000],
                    kind: 0,
                },
                RoutePoint {
                    position: [1000, 250, 1000],
                    kind: 0,
                },
                RoutePoint {
                    position: [2000, 250, 1000],
                    kind: 1,
                },
            ],
            ..Track::default()
        }
    }
    #[test]
    fn anticipates_bends_and_previews_past_intermediate_straight_markers() {
        let mut track = track();
        let aim = target(&track, 1, [0., 0., -800.], 100., 500);
        assert!((800..900).contains(&aim[0]));
        assert_eq!(aim[1], -1000);
        assert_eq!(
            super::target(&track, 1, [0., 0., -800.], 100., 500, 2000).1,
            Some([1000, 0, -1000])
        );
        track.route[2].position = [0, 250, 2000];
        let aim = target(&track, 1, [300., 0., -800.], 100., 500);
        assert_eq!(aim[0], 0);
        assert!(
            aim[1] < -1600,
            "look past the close straight marker: {aim:?}"
        );
    }
    #[test]
    fn cannot_aim_beyond_the_required_gate_and_ignores_decorative_markers() {
        let mut track = track();
        assert_eq!(
            target(&track, 1, [0., 0., -800.], 500., 2000),
            [2000, -1000]
        );
        track.route[1].kind = 1;
        assert_eq!(target(&track, 1, [0., 0., -800.], 500., 2000), [0, -1000]);
        track.route[1].kind = 0;
        track.route[2] = RoutePoint {
            position: [50_000, 250, 50_000],
            kind: -3,
        };
        assert_eq!(
            target(&track, 1, [0., 0., -800.], 500., 2000),
            [2000, -1000]
        );
    }
    #[test]
    fn off_route_rejoin_aims_forward_and_stops_at_the_gate() {
        let start = [0, 0, 0];
        let end = [0, -10000];
        let aim = rejoin([4000., 0., -2000.], start, end, 200., 450, 2000).unwrap();
        assert_eq!(aim, [0, -6000]);
        assert_eq!(
            rejoin([4000., 0., -2000.], start, end, 500., 1000, 2000),
            Some(aim),
            "a long speed preview must not keep a wide car off the racing line"
        );
        // The forward distance matches lateral correction: a 45 degree merge,
        // rather than an abrupt turn perpendicular to the road.
        assert_eq!(
            rejoin([4000., 0., -9000.], start, end, 200., 450, 2000),
            Some(end)
        );
        let aim = rejoin([100., 0., -2000.], start, end, 200., 450, 2000).unwrap();
        assert_eq!(aim[0], 0);
        assert!(aim[1] < -2000 && aim[1] >= -10000);
    }

    #[test]
    fn wide_merges_continue_past_straight_markers_but_not_gates_or_corners() {
        let mut track = Track {
            route: [0, 1000, 2000, 10000]
                .map(|z| RoutePoint {
                    position: [0, 250, z],
                    kind: 0,
                })
                .to_vec(),
            ..Track::default()
        };
        track.route[3].kind = 1;
        let aim =
            |track: &Track| super::target(track, 1, [4000.0, 0.0, -500.0], 200.0, 450, 2000).0;
        // A 4000 cm lateral error needs 4000 cm forward travel for the
        // established 45-degree merge. A short marker must not cap it at 500.
        assert_eq!(aim(&track), [0, -4500]);
        track.route[1].kind = 1;
        assert_eq!(aim(&track), [0, -1000]);
        track.route[1].kind = 0;
        track.route[2].position = [10000, 250, 1000];
        assert_eq!(aim(&track), [0, -1000]);
    }
}
