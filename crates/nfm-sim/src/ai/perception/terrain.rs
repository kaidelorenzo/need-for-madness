//! Read-only support geometry for AI estimates; never resolves or modifies collisions.
use crate::race::{LEGACY_UPDATES_PER_SECOND, Track};
use std::collections::BTreeMap;
mod path;
pub(super) use path::detour;
const CELL: f32 = 2_000.0;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceKind {
    Ground,
    Tracker(usize),
    Mesh(usize),
}
#[derive(Clone, Copy, Debug)]
pub struct Surface {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub kind: SurfaceKind,
    /// Authored skid class, not a coefficient of friction.
    pub skid: Option<u8>,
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
    cells: BTreeMap<(i32, i32), Vec<SurfaceKind>>,
    large: Vec<SurfaceKind>,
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
        let mut index = Self::default();
        for (i, t) in track.trackers.iter().enumerate() {
            if t.xy.abs() != 90 && t.zy.abs() != 90 {
                index.insert(
                    SurfaceKind::Tracker(i),
                    [t.x as f32 - t.radx as f32, -(t.z as f32 + t.radz as f32)],
                    [t.x as f32 + t.radx as f32, -(t.z as f32 - t.radz as f32)],
                );
            }
        }
        for (i, t) in track.surfaces.iter().enumerate() {
            let xs = t.vertices.map(|v| v[0] as f32);
            let zs = t.vertices.map(|v| -(v[2] as f32));
            index.insert(
                SurfaceKind::Mesh(i),
                [
                    xs.into_iter().fold(f32::INFINITY, f32::min),
                    zs.into_iter().fold(f32::INFINITY, f32::min),
                ],
                [
                    xs.into_iter().fold(f32::NEG_INFINITY, f32::max),
                    zs.into_iter().fold(f32::NEG_INFINITY, f32::max),
                ],
            );
        }
        index
    }
    fn insert(&mut self, kind: SurfaceKind, min: [f32; 2], max: [f32; 2]) {
        let (x0, x1, z0, z1) = (cell(min[0]), cell(max[0]), cell(min[1]), cell(max[1]));
        if (i64::from(x1) - i64::from(x0) + 1) * (i64::from(z1) - i64::from(z0) + 1) > 4096 {
            self.large.push(kind);
            return;
        }
        for x in x0..=x1 {
            for z in z0..=z1 {
                self.cells.entry((x, z)).or_default().push(kind);
            }
        }
    }
    pub fn below(&self, track: &Track, position: [f32; 3]) -> Option<Surface> {
        let mut result = (position[1] >= 0.0).then_some(Surface {
            position: [position[0], 0.0, position[2]],
            normal: [0., 1., 0.],
            kind: SurfaceKind::Ground,
            skid: Some(0),
        });
        let local = self.cells.get(&(cell(position[0]), cell(position[2])));
        for &kind in local.into_iter().flatten().chain(&self.large) {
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
        let point = |seconds: f32| {
            let time = seconds * LEGACY_UPDATES_PER_SECOND;
            let held = seconds.min(hold_seconds) * LEGACY_UPDATES_PER_SECOND;
            [
                position[0] + velocity[0] * time + translation[0] * held,
                position[1] + velocity[1] * time - 3.5 * time * time - wheel_offset
                    + translation[1] * held,
                position[2] + velocity[2] * time + translation[2] * held,
            ]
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
        SurfaceKind::Ground => (0.0, [0., 1., 0.], Some(0)),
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
        SurfaceKind::Mesh(index) => {
            let triangle = track.surfaces.get(index)?;
            let height = triangle.height_at(position[0], -position[2])?;
            let [first, second, third] = triangle
                .vertices
                .map(|v| [v[0] as f32, 250.0 - v[1] as f32, -(v[2] as f32)]);
            let ab: [f32; 3] = std::array::from_fn(|i| second[i] - first[i]);
            let ac: [f32; 3] = std::array::from_fn(|i| third[i] - first[i]);
            let mut normal = normalize([
                ab[1] * ac[2] - ab[2] * ac[1],
                ab[2] * ac[0] - ab[0] * ac[2],
                ab[0] * ac[1] - ab[1] * ac[0],
            ]);
            if normal[1] < 0.0 {
                normal = normal.map(|v| -v);
            }
            (250.0 - height, normal, None)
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
pub(super) fn wall_clearance(
    track: &Track,
    origin: [f32; 3],
    end: [f32; 3],
    margin: f32,
) -> Option<WallHit> {
    let delta = [f64::from(end[0] - origin[0]), f64::from(end[2] - origin[2])];
    let length = libm::sqrt(delta[0] * delta[0] + delta[1] * delta[1]);
    track
        .trackers
        .iter()
        .enumerate()
        .filter_map(|(index, wall)| {
            if wall.xy.abs() != 90 && wall.zy.abs() != 90 {
                return None;
            }
            let center = crate::world::position([wall.x, wall.y, wall.z]);
            if (origin[1] - center[1] as f32).abs() > wall.rady as f32 + margin {
                return None;
            }
            let fraction = hit_fraction(
                [f64::from(origin[0]), f64::from(origin[2])],
                delta,
                [f64::from(center[0]), f64::from(center[2])],
                [
                    f64::from(wall.radx) + f64::from(margin),
                    f64::from(wall.radz) + f64::from(margin),
                ],
            )?;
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
    origin: [f64; 2],
    delta: [f64; 2],
    center: [f64; 2],
    extent: [f64; 2],
) -> Option<f64> {
    let relative = [origin[0] - center[0], origin[1] - center[1]];
    if relative[0].abs() < extent[0] && relative[1].abs() < extent[1] {
        // An inflated safety volume can contain a car that has not physically
        // collided. Permit movement out through the nearest face; otherwise
        // every ray reports blocked and recovery cannot leave the safety skin.
        let axis = usize::from(extent[1] - relative[1].abs() < extent[0] - relative[0].abs());
        return (relative[axis] * delta[axis] <= 0.0).then_some(0.0);
    }
    let (mut enter, mut exit) = (0.0_f64, 1.0_f64);
    for axis in 0..2 {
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
