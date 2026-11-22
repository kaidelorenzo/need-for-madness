//! Read-only support geometry for AI estimates; never resolves or modifies collisions.
use crate::race::{LEGACY_UPDATES_PER_SECOND, Track};
mod jumps;
mod launches;
mod spatial;
pub use launches::Launch;
pub use path::{GroundRoute, RouteError};
mod navigation;
pub use navigation::{NavigationMap, RampFeature, SupportPatch, SurfaceConnection};
mod path;
pub use jumps::RampJump;
pub(super) use path::{ground_route, ground_route_in};
const CELL: f32 = 2_000.0;
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SurfaceKind {
    Ground,
    Tracker(usize),
}
#[derive(Clone, Copy, Debug)]
pub struct Surface {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub kind: SurfaceKind,
    /// Authored skid class, not a coefficient of friction.
    pub skid: Option<u8>,
}
/// Mad.drive's material multiplier before its minimum-grip floor.
pub(in crate::ai) const fn grip_scale(skid: u8) -> f32 {
    match skid {
        1 => 0.75,
        2 => 0.55,
        _ => 1.0,
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Landing {
    pub seconds: f32,
    pub surface: Surface,
    /// Remaining wheel velocity in canonical units per authored update;
    /// excludes direct chassis translation from trick inputs.
    pub velocity: [f32; 3],
    /// Search interval only; excludes unknown future controls and car collisions.
    pub sampling_seconds: f32,
}
#[derive(Default)]
pub(crate) struct TerrainIndex {
    pub(super) navigation: NavigationMap,
    cells: spatial::Cells<SurfaceKind>,
    materials: spatial::Cells<usize>,
}
fn cell(v: f32) -> i32 {
    libm::floorf(v / CELL) as i32
}
fn normalize(v: [f32; 3]) -> [f32; 3] {
    let length = libm::sqrtf(v.iter().map(|v| v * v).sum());
    v.map(|v| v / length.max(f32::EPSILON))
}
impl TerrainIndex {
    pub fn new(track: &Track) -> Self {
        let navigation = NavigationMap::new(track);
        let mut index = Self::default();
        for patch in navigation.supports() {
            let bounds: [[f32; 2]; 2] = [0, 2].map(|axis| {
                [
                    patch
                        .boundary
                        .iter()
                        .map(|p| p[axis])
                        .fold(f32::INFINITY, f32::min),
                    patch
                        .boundary
                        .iter()
                        .map(|p| p[axis])
                        .fold(f32::NEG_INFINITY, f32::max),
                ]
            });
            index.insert(
                patch.surface,
                [bounds[0][0], bounds[1][0]],
                [bounds[0][1], bounds[1][1]],
            );
        }
        for (id, t) in track.trackers.iter().enumerate() {
            if t.xy.abs() == 90 || t.zy.abs() == 90 {
                continue;
            }
            index.materials.insert(
                id,
                [
                    cell(t.x as f32 - t.radx as f32),
                    cell(-t.z as f32 - t.radz as f32),
                ],
                [
                    cell(t.x as f32 + t.radx as f32),
                    cell(-t.z as f32 + t.radz as f32),
                ],
            );
        }
        index.navigation = navigation;
        index
    }
    fn insert(&mut self, kind: SurfaceKind, min: [f32; 2], max: [f32; 2]) {
        self.cells.insert(
            kind,
            [cell(min[0]), cell(min[1])],
            [cell(max[0]), cell(max[1])],
        );
    }

    pub fn grip_at(&self, track: &Track, position: [f32; 3]) -> f32 {
        let source = [position[0], -position[2]];
        let last = self
            .materials
            .at([cell(position[0]), cell(position[2])])
            .filter(|&id| crate::legacy_physics::material_covers(&track.trackers[id], source))
            .max();
        grip_scale(last.map_or(1, |id| track.trackers[id].skid))
    }
    pub fn material_window(
        &self,
        track: &Track,
        position: [f32; 3],
        range: f32,
    ) -> Vec<crate::legacy_physics::Tracker> {
        let min = [cell(position[0] - range), cell(position[2] - range)];
        let max = [cell(position[0] + range), cell(position[2] + range)];
        self.materials
            .within(min, max)
            .unwrap_or_else(|| (0..track.trackers.len()).collect())
            .into_iter()
            .map(|id| track.trackers[id].clone())
            .collect()
    }

    pub fn below(&self, track: &Track, position: [f32; 3]) -> Option<Surface> {
        let mut result = (position[1] >= 0.0).then_some(Surface {
            position: [position[0], 0.0, position[2]],
            normal: [0., 1., 0.],
            kind: SurfaceKind::Ground,
            // Mad.drive starts n22 at 1 before checking authored trackers.
            skid: Some(1),
        });
        for kind in self.cells.at([cell(position[0]), cell(position[2])]) {
            let Some(surface) = sample(track, kind, position) else {
                continue;
            };
            if surface.position[1] <= position[1]
                && result.as_ref().is_none_or(|old| {
                    surface.position[1] > old.position[1]
                        || (surface.position[1].total_cmp(&old.position[1]).is_eq()
                            && old.kind == SurfaceKind::Ground)
                })
            {
                result = Some(surface);
            }
        }
        result
    }
    pub fn landing(
        &self,
        track: &Track,
        position: [f32; 3],
        velocity: [f32; 3],
        wheel_offset: f32,
    ) -> Option<Landing> {
        self.with_translation(track, position, velocity, wheel_offset, ([0.; 3], 0.0))
    }
    pub fn with_translation(
        &self,
        track: &Track,
        position: [f32; 3],
        velocity: [f32; 3],
        wheel_offset: f32,
        (translation, hold_seconds): ([f32; 3], f32),
    ) -> Option<Landing> {
        // Fixed query resolution, independent of the simulation/render frequency.
        const STEP: f32 = 1.0 / 40.0;
        let trajectory =
            super::flight::Trajectory::new(position, velocity, translation, hold_seconds);
        let point = |seconds| {
            let mut point = trajectory.at(seconds);
            point[1] -= wheel_offset;
            point
        };
        let mut previous = point(0.0);
        for step in 1..=320 {
            let seconds = step as f32 * STEP;
            let current = point(seconds);
            if current[1] < previous[1]
                && let Some(surface) =
                    self.below(track, [current[0], previous[1] + 0.01, current[2]])
                && current[1] <= surface.position[1]
            {
                let fraction = ((previous[1] - surface.position[1]) / (previous[1] - current[1]))
                    .clamp(0.0, 1.0);
                let time = seconds - STEP + fraction * STEP;
                // Refine against the same local surface; do not jump to a different level.
                let impact = point(time);
                let surface = sample(track, surface.kind, impact).unwrap_or(surface);
                return Some(Landing {
                    seconds: time,
                    surface,
                    velocity: [
                        velocity[0],
                        velocity[1] - 7.0 * time * LEGACY_UPDATES_PER_SECOND,
                        velocity[2],
                    ],
                    sampling_seconds: STEP,
                });
            }
            previous = current;
        }
        None
    }
}
fn sample(track: &Track, kind: SurfaceKind, position: [f32; 3]) -> Option<Surface> {
    let (height, normal, skid) = match kind {
        SurfaceKind::Ground => (0.0, [0., 1., 0.], Some(1)),
        SurfaceKind::Tracker(index) => {
            let tracker = track.trackers.get(index)?;
            let (x, z) = (position[0], -position[2]);
            if (x - tracker.x as f32).abs() > tracker.radx as f32
                || (z - tracker.z as f32).abs() > tracker.radz as f32
            {
                return None;
            }
            let dx = libm::tanf((tracker.xy as f32).to_radians());
            let dz = libm::tanf((tracker.zy as f32).to_radians());
            let legacy_y =
                tracker.y as f32 + (x - tracker.x as f32) * dx + (z - tracker.z as f32) * dz;
            if (legacy_y - tracker.y as f32).abs() > tracker.rady as f32 {
                return None;
            }
            (
                250.0 - legacy_y,
                normalize([dx, 1., -dz]),
                Some(tracker.skid),
            )
        }
    };
    Some(Surface {
        position: [position[0], height, position[2]],
        normal,
        kind,
        skid,
    })
}

#[derive(Clone, Copy, Debug)]
pub struct WallHit {
    pub tracker: usize,
    pub distance: f32,
}
impl WallHit {
    /// Recheck this same obstruction after a proposed movement. Clearing an
    /// unrelated part of the horizon must not discard a still-needed detour.
    pub(crate) fn blocks_from(
        self,
        view: super::TrackView<'_>,
        origin: [f32; 3],
        end: [f32; 3],
        margin: f32,
    ) -> bool {
        view.track.trackers.get(self.tracker).is_none_or(|wall| {
            wall_clearance_filtered(
                std::iter::once((self.tracker, wall)),
                origin,
                end,
                margin,
                |i, point| view.navigation().seam_hides_wall(view.track, i, point),
            )
            .is_some()
        })
    }
}
/// Match the solver's finite, one-sided cardinal faces before inflating a
/// safety volume. Degenerate volumes cannot pass Mad.drive's strict AABB test.
pub(super) fn approaches_wall(
    wall: &crate::legacy_physics::Tracker,
    origin: [f64; 3],
    motion: [f64; 3],
    margin: f64,
) -> bool {
    if wall.radx <= 0 || wall.rady <= 0 || wall.radz <= 0 {
        return false;
    }
    [
        (wall.xy, 0, wall.x, wall.radx, false),
        (wall.zy, 2, wall.z, wall.radz, true),
    ]
    .into_iter()
    .any(|(angle, axis, center, radius, flip)| {
        if angle.abs() != 90 {
            return false;
        }
        let source_sign = if angle < 0 { -1 } else { 1 };
        let sign = f64::from(if flip { -source_sign } else { source_sign });
        let boundary = f64::from(center - source_sign * radius) * if flip { -1.0 } else { 1.0 };
        sign * motion[axis] > 0.0 && sign * (origin[axis] - boundary) <= margin
    })
}
// Full-scan reference for qualifying the immutable wall index.
#[cfg(test)]
pub(super) fn wall_clearance(
    track: &Track,
    origin: [f32; 3],
    end: [f32; 3],
    margin: f32,
) -> Option<WallHit> {
    wall_clearance_in(track.trackers.iter().enumerate(), origin, end, margin)
}

#[cfg(test)]
pub(super) fn wall_clearance_in<'a>(
    walls: impl Iterator<Item = (usize, &'a crate::legacy_physics::Tracker)>,
    origin: [f32; 3],
    end: [f32; 3],
    margin: f32,
) -> Option<WallHit> {
    wall_clearance_filtered(walls, origin, end, margin, |_, _| false)
}

/// Keep the common directed-wall query while allowing immutable track facts
/// to reject a cap hidden by a continuous, currently occupied support seam.
pub(super) fn wall_clearance_filtered<'a>(
    walls: impl Iterator<Item = (usize, &'a crate::legacy_physics::Tracker)>,
    origin: [f32; 3],
    end: [f32; 3],
    margin: f32,
    hidden: impl Fn(usize, [f32; 3]) -> bool,
) -> Option<WallHit> {
    let delta =
        std::array::from_fn::<_, 3, _>(|axis| f64::from(end[axis]) - f64::from(origin[axis]));
    let length = libm::sqrt(delta[0] * delta[0] + delta[2] * delta[2]);
    walls
        .filter_map(|(index, wall)| {
            if !approaches_wall(wall, origin.map(f64::from), delta, f64::from(margin)) {
                return None;
            }
            let center = crate::world::position([wall.x, wall.y, wall.z]);
            let fraction = hit_fraction(
                origin.map(f64::from),
                delta,
                center.map(f64::from),
                [
                    f64::from(wall.radx) + f64::from(margin),
                    f64::from(wall.rady) + f64::from(margin),
                    f64::from(wall.radz) + f64::from(margin),
                ],
            )?;
            let point =
                std::array::from_fn(|i| (f64::from(origin[i]) + delta[i] * fraction) as f32);
            if hidden(index, point) {
                return None;
            }
            Some(WallHit {
                tracker: index,
                distance: (fraction * length) as f32,
            })
        })
        .min_by(|a, b| {
            a.distance
                .total_cmp(&b.distance)
                .then(a.tracker.cmp(&b.tracker))
        })
}
fn hit_fraction(
    origin: [f64; 3],
    delta: [f64; 3],
    center: [f64; 3],
    extent: [f64; 3],
) -> Option<f64> {
    let relative = std::array::from_fn::<_, 3, _>(|axis| origin[axis] - center[axis]);
    if relative.iter().zip(extent).all(|(v, e)| v.abs() < e) {
        // An inflated safety volume can contain a car that has not physically
        // collided. Permit movement out through the nearest face; otherwise
        // every ray reports blocked and recovery cannot leave the safety skin.
        // These are horizontal driving probes. An exit through Y is not
        // reachable while steering; choosing it traps cars beside low rails.
        let axis = (0..3)
            .filter(|&axis| axis != 1 || delta[1] != 0.0)
            .min_by(|&a, &b| {
                (extent[a] - relative[a].abs())
                    .total_cmp(&(extent[b] - relative[b].abs()))
                    .then(a.cmp(&b))
            })
            .expect("horizontal axes are always available");
        return (relative[axis] * delta[axis] <= 0.0).then_some(0.0);
    }
    let (mut enter, mut exit) = (0.0_f64, 1.0_f64);
    for axis in 0..3 {
        let low = center[axis] - extent[axis] - origin[axis];
        let high = center[axis] + extent[axis] - origin[axis];
        if delta[axis].abs() < 1e-9 {
            if low > 0.0 || high < 0.0 {
                return None;
            }
        } else {
            let a = low / delta[axis];
            let b = high / delta[axis];
            enter = enter.max(a.min(b));
            exit = exit.min(a.max(b));
            if enter > exit {
                return None;
            }
        }
    }
    Some(enter)
}

#[cfg(test)]
mod clearance_tests {
    use super::*;

    #[test]
    fn horizontal_escape_from_low_barrier_margin_does_not_require_flying_up() {
        // Vehicle is outside the physical rail, inside the AI safety margin.
        // Its nearest inflated face is vertical; it still can drive away.
        let center = [0.0, 110.0, 0.0];
        let origin = [0.0, 44.0, -50.0];
        let extent = [340.0, 235.0, 260.0];
        assert!(hit_fraction(origin, [0.0, 0.0, -600.0], center, extent).is_none());
        assert_eq!(
            hit_fraction(origin, [0.0, 0.0, 600.0], center, extent),
            Some(0.0)
        );
    }
}
