//! Checkpoint-bounded projections. Nearby roads cannot advance required race progress.
use crate::{
    race::{Progress, Track},
    world,
};

#[derive(Clone, Copy, Debug)]
pub struct RoutePosition {
    next: usize,
    /// Index into the authored circuit; `None` for checkpoint-only tracks.
    pub marker: Option<usize>,
    /// Authored route position; its elevation is advisory, not a support surface.
    pub center: [f32; 3],
    pub tangent: [f32; 3],
    pub lateral_offset: f32,
    pub heading_error: f32,
    /// Horizontal circuit distance, including completed laps.
    pub distance: f32,
    pub distance_to_gate: f32,
}
impl RoutePosition {
    /// A straight overshoot at a bend can have zero signed lateral offset.
    /// Measure from the finite segment except at the required gate, where
    /// projection stops even if the road continues straight through it.
    pub(in crate::ai) fn landing_deviation(self, point: [f32; 3]) -> f32 {
        if self.distance_to_gate <= f32::EPSILON {
            self.lateral_offset.abs()
        } else {
            length(difference(point, self.center))
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct RoadAhead {
    pub position: [f32; 3],
    pub tangent: [f32; 3],
    /// Authored racing hint (`pt`, `pr`, checkpoint).
    pub kind: i8,
    pub checkpoint: bool,
}
#[derive(Default)]
pub(crate) struct RouteMap {
    points: Vec<([f32; 3], i8, Option<usize>)>,
    cumulative: Vec<f32>,
    gates: Vec<usize>,
    length: f32,
}
fn length(delta: [f32; 3]) -> f32 {
    libm::sqrtf(delta[0] * delta[0] + delta[2] * delta[2])
}
fn difference(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}
impl RouteMap {
    pub fn new(track: &Track) -> Self {
        let mut points: Vec<_> = track
            .racing_route()
            .iter()
            .enumerate()
            .filter(|(_, point)| point.guides_racing())
            .map(|(i, p)| {
                (
                    world::position(p.position).map(|v| v as f32),
                    p.kind,
                    Some(i),
                )
            })
            .collect();
        // An incomplete route cannot define checkpoint progress. Use the gates themselves.
        if points.iter().filter(|(_, kind, _)| *kind > 0).count() != track.checkpoints.len() {
            points = track
                .checkpoints
                .iter()
                .map(|p| (world::position([p.x, p.y, p.z]).map(|v| v as f32), 1, None))
                .collect();
        }
        let gates = points
            .iter()
            .enumerate()
            .filter_map(|(i, (_, kind, _))| (*kind > 0).then_some(i))
            .collect();
        let mut cumulative = Vec::with_capacity(points.len());
        let mut total = 0.0;
        for i in 0..points.len() {
            cumulative.push(total);
            total += length(difference(points[(i + 1) % points.len()].0, points[i].0));
        }
        Self {
            points,
            cumulative,
            gates,
            length: total,
        }
    }
    pub fn checkpoint_approach(&self, progress: &Progress) -> Option<[f32; 3]> {
        let gate = *self.gates.get(progress.next_checkpoint)?;
        self.points[gate].2?; // A checkpoint-only fallback has no authored incoming path.
        for offset in 1..self.points.len() {
            let previous = (gate + self.points.len() - offset) % self.points.len();
            let delta = difference(self.points[gate].0, self.points[previous].0);
            let span = length(delta);
            if span > 0.0 {
                return Some([delta[0] / span, 0.0, delta[2] / span]);
            }
        }
        None
    }
    pub fn remaining(&self, progress: &Progress, route: RoutePosition, laps: u8) -> Option<f32> {
        let gate = *self.gates.get(progress.next_checkpoint)?;
        let finish = *self.gates.last()?;
        let after_gate =
            (self.cumulative[finish] - self.cumulative[gate]).rem_euclid(self.length.max(0.001));
        Some(
            route.distance_to_gate
                + after_gate
                + f32::from(
                    laps.saturating_sub(progress.completed_laps)
                        .saturating_sub(1),
                ) * self.length,
        )
    }
    pub fn project(
        &self,
        position: [f32; 3],
        yaw: f32,
        progress: &Progress,
    ) -> Option<RoutePosition> {
        if self.points.is_empty() || self.gates.is_empty() {
            return None;
        }
        let gate = *self.gates.get(progress.next_checkpoint)?;
        let previous = if progress.completed_laps == 0
            && progress.next_checkpoint == 0
            && self.points[0].1 <= 0
        {
            // The first route point is the departure. The finish-to-start
            // closure belongs to subsequent laps; on a long point-to-point
            // stage that artificial segment can run beside the entire track.
            0
        } else {
            self.gates[(progress.next_checkpoint + self.gates.len() - 1) % self.gates.len()]
        };
        let mut index = previous;
        let mut best: Option<(f32, RoutePosition)> = None;
        for _ in 0..self.points.len() {
            let next = (index + 1) % self.points.len();
            let a = self.points[index].0;
            let delta = difference(self.points[next].0, a);
            let distance = length(delta);
            if distance > 0.001 {
                let offset = difference(position, a);
                let fraction = ((offset[0] * delta[0] + offset[2] * delta[2])
                    / (distance * distance))
                    .clamp(0.0, 1.0);
                let center = std::array::from_fn(|i| a[i] + delta[i] * fraction);
                let lateral = difference(position, center);
                let tangent = [delta[0] / distance, 0.0, delta[2] / distance];
                // Ordinary route markers can have sentinel elevations. Terrain queries,
                // not the route polyline, determine physical support height.
                let cost = lateral[0] * lateral[0] + lateral[2] * lateral[2];
                let along = self.cumulative[index] + distance * fraction;
                let leg_length = (self.cumulative[gate] - self.cumulative[previous])
                    .rem_euclid(self.length.max(0.001));
                let traveled =
                    (along - self.cumulative[previous]).rem_euclid(self.length.max(0.001));
                let remaining = (leg_length - traveled).max(0.0);
                let mut to_first = (self.cumulative[gate] - self.cumulative[self.gates[0]])
                    .rem_euclid(self.length.max(0.001));
                if progress.next_checkpoint == 0 {
                    to_first = 0.0;
                }
                let projected = RoutePosition {
                    next,
                    marker: self.points[next].2,
                    center,
                    tangent,
                    lateral_offset: lateral[0] * (-tangent[2]) + lateral[2] * tangent[0],
                    heading_error: (libm::atan2f(-tangent[0], -tangent[2]).to_degrees() - yaw
                        + 180.0)
                        .rem_euclid(360.0)
                        - 180.0,
                    distance: f32::from(progress.completed_laps) * self.length + to_first
                        - remaining,
                    distance_to_gate: remaining,
                };
                if best.as_ref().is_none_or(|(old, _)| cost < *old) {
                    best = Some((cost, projected));
                }
            }
            if next == gate {
                break;
            }
            index = next;
        }
        best.map(|(_, p)| p)
    }
    pub fn ahead(&self, route: RoutePosition, distance: f32) -> Option<RoadAhead> {
        let mut index = route.next;
        let mut position = route.center;
        let mut remaining = distance.max(0.0);
        for _ in 0..self.points.len() {
            let delta = difference(self.points[index].0, position);
            let size = length(delta);
            let tangent = if size > 0.001 {
                [delta[0] / size, 0.0, delta[2] / size]
            } else {
                route.tangent
            };
            let fraction = if size > 0.001 {
                (remaining / size).min(1.0)
            } else {
                1.0
            };
            if remaining <= size || self.points[index].1 > 0 {
                return Some(RoadAhead {
                    position: std::array::from_fn(|i| position[i] + delta[i] * fraction),
                    tangent,
                    kind: self.points[index].1,
                    checkpoint: self.points[index].1 > 0 && fraction >= 1.0,
                });
            }
            remaining -= size;
            position = self.points[index].0;
            index = (index + 1) % self.points.len();
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_lap_does_not_project_onto_a_finish_to_start_shortcut() {
        let track = Track {
            checkpoints: vec![
                crate::race::Checkpoint {
                    x: 0,
                    y: 250,
                    z: 30000,
                    axis: crate::race::Axis::Z,
                },
                crate::race::Checkpoint {
                    x: -2800,
                    y: 250,
                    z: 400_000,
                    axis: crate::race::Axis::Z,
                },
            ],
            route: vec![
                crate::stage::RoutePoint {
                    position: [0, 250, 0],
                    kind: 0,
                },
                crate::stage::RoutePoint {
                    position: [0, 250, 10000],
                    kind: 0,
                },
                crate::stage::RoutePoint {
                    position: [0, 250, 30000],
                    kind: 1,
                },
                crate::stage::RoutePoint {
                    position: [-2800, 250, 400_000],
                    kind: 2,
                },
            ],
            ..Track::default()
        };
        let map = RouteMap::new(&track);
        let position = [-1000.0, 0.0, -20000.0];
        let first = map.project(position, 0.0, &Progress::default()).unwrap();
        assert_eq!(first.marker, Some(2));
        assert!((first.distance_to_gate - 10000.0).abs() < 0.1);
        let later = map
            .project(
                position,
                0.0,
                &Progress {
                    completed_laps: 1,
                    ..Progress::default()
                },
            )
            .unwrap();
        assert_eq!(
            later.marker,
            Some(0),
            "later laps can use the returning leg"
        );
    }

    #[test]
    fn remaining_race_distance_includes_pending_gates_and_completed_laps() {
        let track = Track {
            checkpoints: vec![
                crate::race::Checkpoint {
                    x: 0,
                    z: 10000,
                    y: 250,
                    axis: crate::race::Axis::Z,
                },
                crate::race::Checkpoint {
                    x: 10000,
                    z: 10000,
                    y: 250,
                    axis: crate::race::Axis::X,
                },
                crate::race::Checkpoint {
                    x: 10000,
                    z: 0,
                    y: 250,
                    axis: crate::race::Axis::Z,
                },
                crate::race::Checkpoint {
                    x: 0,
                    z: 0,
                    y: 250,
                    axis: crate::race::Axis::X,
                },
            ],
            ..Track::default()
        };
        let map = RouteMap::new(&track);
        for (lap, next, position, expected) in [
            (0, 0, [0., 250., -5000.], 115_000.),
            (2, 2, [10000., 250., -8000.], 18000.),
            (2, 3, [2000., 250., 0.], 2000.),
        ] {
            let progress = Progress {
                completed_laps: lap,
                next_checkpoint: next,
                ..Progress::default()
            };
            let at = map.project(position, 0., &progress).unwrap();
            assert!((map.remaining(&progress, at, 3).unwrap() - expected).abs() < 0.1);
        }
    }
}
