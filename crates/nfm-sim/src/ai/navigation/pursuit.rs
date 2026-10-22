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
    target: [i32; 2],
) -> ([i32; 2], Option<[i32; 3]>) {
    let points = track.racing_route();
    if milliseconds == 0 {
        return (target, continuation(track, route));
    }
    // Keep direct cross-track correction on straight sections, including
    // ramp approaches. Only blend toward the outgoing leg at a bend.
    let previous = (1..=points.len())
        .map(|offset| (route + points.len() - offset) % points.len())
        .find(|&index| points[index].kind != -3)
        .unwrap_or(route);
    let next = (1..points.len())
        .map(|offset| (route + offset) % points.len())
        .find(|&index| points[index].kind != -3)
        .unwrap_or(route);
    let previous = crate::world::position(points[previous].position);
    let next = crate::world::position(points[next].position);
    let incoming = [
        f64::from(target[0]) - f64::from(previous[0]),
        f64::from(target[1]) - f64::from(previous[2]),
    ];
    // Away from the road, join it at a shallow forward angle instead of
    // steering directly at a marker behind the nearest point on the road.
    // Clamp to this segment's end: a required gate is never bypassed.
    if let Some(rejoin) = rejoin(position, previous, target, speed, milliseconds, corridor) {
        return (rejoin, continuation(track, route));
    }
    let outgoing = [
        f64::from(next[0]) - f64::from(target[0]),
        f64::from(next[2]) - f64::from(target[1]),
    ];
    if (incoming[0] * outgoing[1] - incoming[1] * outgoing[0]).abs() < 1.0
        && incoming[0] * outgoing[0] + incoming[1] * outgoing[1] >= 0.0
    {
        return (target, continuation(track, route));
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
        if point.kind == -3 {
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
    if cross <= f64::from(corridor) || along >= length {
        return None;
    }
    let preview =
        f64::from(speed.abs()) * f64::from(LEGACY_UPDATES_PER_SECOND) * f64::from(milliseconds)
            / 1000.0;
    let ahead = (along + preview.max(cross)).clamp(0.0, length);
    Some([
        (f64::from(start[0]) + direction[0] * ahead) as i32,
        (f64::from(start[2]) + direction[1] * ahead) as i32,
    ])
}
fn continuation(track: &Track, route: usize) -> Option<[i32; 3]> {
    let points = track.racing_route();
    (1..points.len())
        .map(|offset| (route + offset) % points.len())
        .find(|&index| points[index].kind != -3)
        .map(|index| crate::world::position(points[index].position))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stage::RoutePoint;
    fn target(
        track: &Track,
        route: usize,
        position: [f32; 3],
        speed: f32,
        milliseconds: u16,
        target: [i32; 2],
    ) -> [i32; 2] {
        super::target(track, route, position, speed, milliseconds, 2000, target).0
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
    fn anticipates_a_bend_but_keeps_direct_alignment_on_straights() {
        let mut track = track();
        let aim = target(&track, 1, [0., 0., -800.], 100., 500, [0, -1000]);
        assert!((800..900).contains(&aim[0]));
        assert_eq!(aim[1], -1000);
        assert_eq!(
            super::target(&track, 1, [0., 0., -800.], 100., 500, 2000, [0, -1000]).1,
            Some([1000, 0, -1000])
        );
        track.route[2].position = [0, 250, 2000];
        assert_eq!(
            target(&track, 1, [300., 0., -800.], 100., 500, [0, -1000]),
            [0, -1000]
        );
    }
    #[test]
    fn cannot_aim_beyond_the_required_gate_and_ignores_decorative_markers() {
        let mut track = track();
        assert_eq!(
            target(&track, 1, [0., 0., -800.], 500., 2000, [0, -1000]),
            [2000, -1000]
        );
        track.route[1].kind = 1;
        assert_eq!(
            target(&track, 1, [0., 0., -800.], 500., 2000, [0, -1000]),
            [0, -1000]
        );
        track.route[1].kind = 0;
        track.route[2] = RoutePoint {
            position: [50_000, 250, 50_000],
            kind: -3,
        };
        assert_eq!(
            target(&track, 1, [0., 0., -800.], 500., 2000, [0, -1000]),
            [2000, -1000]
        );
    }
    #[test]
    fn off_route_rejoin_aims_forward_and_stops_at_the_gate() {
        let start = [0, 0, 0];
        let end = [0, -10000];
        let aim = rejoin([4000., 0., -2000.], start, end, 200., 450, 2000).unwrap();
        assert_eq!(aim, [0, -6000]);
        // The forward distance matches lateral correction: a 45 degree merge,
        // rather than an abrupt turn perpendicular to the road.
        assert_eq!(
            rejoin([4000., 0., -9000.], start, end, 200., 450, 2000),
            Some(end)
        );
        assert_eq!(
            rejoin([100., 0., -2000.], start, end, 200., 450, 2000),
            None
        );
    }
}
