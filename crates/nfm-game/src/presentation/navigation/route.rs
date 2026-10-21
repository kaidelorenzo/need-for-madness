//! Local route guidance, independent of simulation progress and AI steering.
//!
//! Inspired by [Java `Mad.drive`'s nearest-point search, two-point lookahead,
//! and checkpoint focus](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1529).
//! Restrict the search to the current leg so nearby intersecting roads cannot
//! direct the player beyond an uncleared checkpoint.
use nfm_sim::{
    race::{Progress, Track},
    world,
};

#[derive(Default)]
pub(super) struct Guide {
    leg: Option<(u8, usize)>,
    focused: bool,
}

pub(super) struct Target {
    pub position: [i32; 3],
    pub checkpoint: bool,
}

impl Guide {
    /// Positions use canonical simulation coordinates, before presentation scaling.
    pub fn target(
        &mut self,
        track: &Track,
        progress: &Progress,
        origin: [f32; 3],
    ) -> Option<Target> {
        let route = track.racing_route();
        let checkpoint = track.next_checkpoint(progress)?;
        let gate_target = || Target {
            position: [checkpoint.x, checkpoint.y, checkpoint.z],
            checkpoint: true,
        };
        let leg = (progress.completed_laps, progress.next_checkpoint);
        if self.leg != Some(leg) {
            self.leg = Some(leg);
            self.focused = false;
        }
        if self.focused {
            return Some(gate_target());
        }
        let Some(gate) = route
            .iter()
            .enumerate()
            .filter(|(_, point)| point.kind > 0)
            .nth(progress.next_checkpoint)
            .map(|(index, _)| index)
        else {
            return Some(gate_target());
        };
        let count = route.len();
        let previous = (1..=count)
            .map(|offset| (gate + count - offset) % count)
            .find(|&index| route[index].kind > 0)
            .unwrap_or(gate);
        let start = (previous + 1) % count;
        let length = (gate + count - start) % count + 1;
        let point_at = |offset: usize| &route[(start + offset) % count];
        let distance = |offset: usize| {
            let [x, _, z] = world::position(point_at(offset).position);
            (f64::from(x) - f64::from(origin[0])).powi(2)
                + (f64::from(z) - f64::from(origin[2])).powi(2)
        };
        let nearest = (0..length)
            // Off-route markers are not driving guidance.
            .filter(|&offset| point_at(offset).kind != -3)
            .min_by(|&a, &b| distance(a).total_cmp(&distance(b)))?;
        let offset = (nearest..length)
            .filter(|&offset| point_at(offset).kind != -3)
            .nth(2)
            .unwrap_or(length - 1);
        self.focused = offset == length - 1;
        Some(if self.focused {
            gate_target()
        } else {
            Target {
                position: point_at(offset).position,
                checkpoint: false,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nfm_sim::{
        race::{Axis, Checkpoint},
        stage::RoutePoint,
    };

    fn track() -> Track {
        let points = [
            ([0, 0, 0], 0),
            ([0, 0, 1000], 0),
            ([1000, 0, 1000], 0),
            ([2000, 0, 1000], 1),
            ([2000, 0, 0], 0),
            ([1000, 0, 0], 1),
        ];
        Track {
            route: points
                .into_iter()
                .map(|(position, kind)| RoutePoint { position, kind })
                .collect(),
            checkpoints: points
                .into_iter()
                .filter(|(_, kind)| *kind > 0)
                .map(|([x, y, z], _)| Checkpoint {
                    x,
                    y,
                    z,
                    axis: Axis::Z,
                })
                .collect(),
            ..Track::default()
        }
    }

    #[test]
    fn guidance_follows_the_bend_instead_of_pointing_straight_at_the_gate() {
        let track = track();
        let target = Guide::default()
            .target(&track, &Progress::default(), [0.0; 3])
            .unwrap();
        assert_eq!(target.position, [1000, 0, 1000]);
        assert!(!target.checkpoint);
    }

    #[test]
    fn a_nearby_future_leg_cannot_bypass_the_required_gate() {
        let mut track = track();
        track.route[4].position = [500, 0, 500];
        let target = Guide::default()
            .target(&track, &Progress::default(), [500.0, 250.0, -500.0])
            .unwrap();
        assert_eq!(target.position, [1000, 0, 1000]);
        assert!(!target.checkpoint);
    }

    #[test]
    fn off_route_markers_are_excluded_from_lookahead() {
        let mut track = track();
        track.route.insert(
            1,
            RoutePoint {
                position: [0; 3],
                kind: -3,
            },
        );
        let target = Guide::default()
            .target(&track, &Progress::default(), [0.0; 3])
            .unwrap();
        assert_eq!(target.position, [1000, 0, 1000]);
    }

    #[test]
    fn missed_gate_stays_focused_even_when_the_car_reverses_or_passes_it() {
        let track = track();
        let mut guide = Guide::default();
        for origin in [[0.0, 250.0, -1000.0], [2000.0, 250.0, 0.0], [0.0; 3]] {
            let target = guide.target(&track, &Progress::default(), origin).unwrap();
            assert_eq!(target.position, [2000, 0, 1000]);
            assert!(target.checkpoint);
        }
    }

    #[test]
    fn checkpoint_and_lap_changes_release_focus_and_wrap_the_route() {
        let track = track();
        let mut guide = Guide::default();
        let mut progress = Progress::default();
        guide.target(&track, &progress, [2000.0, 0.0, -1000.0]);
        progress.next_checkpoint = 1;
        let target = guide
            .target(&track, &progress, [2000.0, 0.0, -1000.0])
            .unwrap();
        assert_eq!(target.position, [1000, 0, 0]);
        progress.next_checkpoint = 0;
        progress.completed_laps = 1;
        let target = guide.target(&track, &progress, [0.0; 3]).unwrap();
        assert_eq!(target.position, [1000, 0, 1000]);
        assert!(!target.checkpoint);
    }

    #[test]
    fn missing_route_falls_back_to_the_required_checkpoint() {
        let mut track = track();
        track.route.clear();
        let mut guide = Guide::default();
        let target = guide
            .target(&track, &Progress::default(), [0.0; 3])
            .unwrap();
        assert_eq!(target.position, [2000, 0, 1000]);
        assert!(target.checkpoint);
        assert!(
            guide
                .target(
                    &track,
                    &Progress {
                        next_checkpoint: 2,
                        ..Progress::default()
                    },
                    [0.0; 3]
                )
                .is_none()
        );
    }
    #[test]
    fn lap_wrap_guidance_does_not_follow_the_auxiliary_repair_road() {
        let mut track = track();
        track.route.push(RoutePoint {
            position: [0; 3],
            kind: 0,
        });
        track.route.push(RoutePoint {
            position: [-10000, 0, -10000],
            kind: -3,
        });
        for offset in 0..4 {
            track.route.push(RoutePoint {
                position: [-10000, 0, -10000 + offset * 500],
                kind: 0,
            });
        }
        let target = Guide::default()
            .target(&track, &Progress::default(), [-10000., 250., 10000.])
            .unwrap();
        assert_eq!(target.position, [0, 0, 1000]);
        assert!(!target.checkpoint);
    }
}
