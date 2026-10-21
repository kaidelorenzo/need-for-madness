//! Blend toward the outgoing path at bends, without skipping checkpoint gates.
use super::super::distance;
use crate::race::{LEGACY_UPDATES_PER_SECOND, Track};
pub(super) fn target(
    track: &Track,
    route: usize,
    position: [f32; 3],
    speed: f32,
    milliseconds: u16,
    target: [i32; 2],
) -> ([i32; 2], Option<[i32; 3]>) {
    if milliseconds == 0 {
        return (target, continuation(track, route));
    }
    // Keep direct cross-track correction on straight sections, including
    // ramp approaches. Only blend toward the outgoing leg at a bend.
    let previous = (1..=track.route.len())
        .map(|offset| (route + track.route.len() - offset) % track.route.len())
        .find(|&index| track.route[index].kind != -3)
        .unwrap_or(route);
    let next = (1..track.route.len())
        .map(|offset| (route + offset) % track.route.len())
        .find(|&index| track.route[index].kind != -3)
        .unwrap_or(route);
    let previous = crate::world::position(track.route[previous].position);
    let next = crate::world::position(track.route[next].position);
    let incoming = [
        f64::from(target[0]) - f64::from(previous[0]),
        f64::from(target[1]) - f64::from(previous[2]),
    ];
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
    for _ in 0..track.route.len() {
        if remaining <= 0.0 || track.route[index].kind > 0 {
            break;
        }
        index = (index + 1) % track.route.len();
        let point = &track.route[index];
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
fn continuation(track: &Track, route: usize) -> Option<[i32; 3]> {
    (1..track.route.len())
        .map(|offset| (route + offset) % track.route.len())
        .find(|&index| track.route[index].kind != -3)
        .map(|index| crate::world::position(track.route[index].position))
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
        super::target(track, route, position, speed, milliseconds, target).0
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
            super::target(&track, 1, [0., 0., -800.], 100., 500, [0, -1000]).1,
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
}
