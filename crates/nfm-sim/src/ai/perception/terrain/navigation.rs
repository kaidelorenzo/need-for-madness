//! Immutable navigation facts derived from collision geometry, never model IDs.
mod geometry;
mod run;
mod wall_groups;
use super::{SurfaceKind, Track, WallHit};
use geometry::{connections, patch};
pub(super) use run::RampRun;
use std::collections::BTreeMap;

/// A finite supporting polygon, in canonical world coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct SupportPatch {
    pub surface: SurfaceKind,
    pub boundary: Vec<[f32; 3]>,
    pub normal: [f32; 3],
    plane: [f64; 3],
}
impl SupportPatch {
    fn height(&self, point: [f64; 2]) -> f64 {
        self.plane[0] * point[0] + self.plane[1] * point[1] + self.plane[2]
    }
    fn sloped(&self) -> bool {
        self.normal[0] != 0.0 || self.normal[2] != 0.0
    }
}
/// Shared support region. A line is a seam; a polygon is an overlap.
/// Geometric width alone does not certify that a car can negotiate it.
#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceConnection {
    pub from: SurfaceKind,
    pub to: SurfaceKind,
    pub passage: Vec<[f32; 3]>,
}
/// Connected inclines with compatible uphill directions, independent of art IDs.
#[derive(Clone, Debug, PartialEq)]
pub struct RampFeature {
    /// The lowest source tracker index in this feature, stable for this track.
    pub id: usize,
    pub trackers: Vec<usize>,
}
#[derive(Default)]
pub struct NavigationMap {
    walls: Vec<usize>,
    /// Static pairs of contiguous support surfaces covered by a model cap.
    seams: Vec<Vec<(usize, usize)>>,
    pub(super) wall_groups: wall_groups::WallGroups,
    wall_cells: super::spatial::Cells<usize>,
    supports: Vec<SupportPatch>,
    connections: Vec<SurfaceConnection>,
    ramps: Vec<RampFeature>,
    lookup: BTreeMap<SurfaceKind, usize>,
    adjacency: Vec<Vec<usize>>,
}
impl NavigationMap {
    pub(super) fn new(track: &Track) -> Self {
        let walls: Vec<_> = track
            .trackers
            .iter()
            .enumerate()
            .filter_map(|(i, t)| {
                ((t.xy.abs() == 90 || t.zy.abs() == 90) && t.radx > 0 && t.rady > 0 && t.radz > 0)
                    .then_some(i)
            })
            .collect();
        let mut wall_cells = super::spatial::Cells::default();
        for &i in &walls {
            let wall = &track.trackers[i];
            let center = crate::world::position([wall.x, wall.y, wall.z]);
            let extent = [wall.radx, wall.rady, wall.radz];
            let min = [0, 2].map(|a| wall_cell(f64::from(center[a]) - f64::from(extent[a])));
            let max = [0, 2].map(|a| wall_cell(f64::from(center[a]) + f64::from(extent[a])));
            wall_cells.insert(i, min, max);
        }
        let supports: Vec<_> = track
            .trackers
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                t.xy.abs() < 90
                    && t.zy.abs() < 90
                    && t.radx > 0
                    && t.radz > 0
                    && (t.rady > 0 || (t.xy == 0 && t.zy == 0 && t.y == 250))
            })
            .map(|(i, _)| SurfaceKind::Tracker(i))
            .filter_map(|surface| patch(track, surface))
            .collect();
        let connections = connections(&supports);
        let mut walls_by_owner = BTreeMap::<usize, Vec<usize>>::new();
        for &wall in &walls {
            if let Some(owner) = track.trackers[wall].source_object {
                walls_by_owner.entry(owner).or_default().push(wall);
            }
        }
        let mut seams = vec![Vec::new(); track.trackers.len()];
        for connection in &connections {
            let (SurfaceKind::Tracker(a), SurfaceKind::Tracker(b)) =
                (connection.from, connection.to)
            else {
                continue;
            };
            for (surface, other) in [(a, b), (b, a)] {
                let Some(owner) = track.trackers[surface].source_object else {
                    continue;
                };
                for &wall in walls_by_owner.get(&owner).into_iter().flatten() {
                    if crate::legacy_physics::support_seam_pair(
                        &track.trackers[wall],
                        &track.trackers[surface],
                        &track.trackers[other],
                    ) {
                        seams[wall].push((surface, other));
                    }
                }
            }
        }
        let ramps = ramps(&supports, &connections);
        let mut lookup: BTreeMap<_, _> = supports
            .iter()
            .enumerate()
            .map(|(index, patch)| (patch.surface, index))
            .collect();
        // The infinite ground plane has connections but no finite polygon.
        lookup.insert(SurfaceKind::Ground, supports.len());
        let mut adjacency = vec![Vec::new(); supports.len() + 1];
        for (index, connection) in connections.iter().enumerate() {
            adjacency[lookup[&connection.from]].push(index);
            adjacency[lookup[&connection.to]].push(index);
        }
        Self {
            wall_groups: wall_groups::WallGroups::new(track, &walls, &wall_cells),
            walls,
            seams,
            wall_cells,
            supports,
            connections,
            ramps,
            lookup,
            adjacency,
        }
    }
    #[must_use]
    pub fn supports(&self) -> &[SupportPatch] {
        &self.supports
    }
    #[must_use]
    pub fn connections(&self) -> &[SurfaceConnection] {
        &self.connections
    }
    #[must_use]
    pub fn ramps(&self) -> &[RampFeature] {
        &self.ramps
    }
    /// A finite support; the implicit infinite ground has no polygon.
    #[must_use]
    pub fn support(&self, surface: SurfaceKind) -> Option<&SupportPatch> {
        self.lookup
            .get(&surface)
            .and_then(|&index| self.supports.get(index))
    }
    pub fn connections_from(
        &self,
        surface: SurfaceKind,
    ) -> impl Iterator<Item = &SurfaceConnection> {
        self.lookup.get(&surface).into_iter().flat_map(|&index| {
            self.adjacency[index]
                .iter()
                .map(|&connection| &self.connections[connection])
        })
    }
    /// Conservative broad phase for the local planar controller, not a route proof.
    pub(in crate::ai) fn nearby_walls<'a>(
        &'a self,
        track: &'a Track,
        position: [f32; 3],
        range: f32,
        margin: f32,
    ) -> impl Iterator<Item = (usize, &'a crate::legacy_physics::Tracker)> {
        self.walls(track).filter(move |(_, w)| {
            (position[0] - w.x as f32).abs() <= range + w.radx as f32 + margin
                && (position[2] + w.z as f32).abs() <= range + w.radz as f32 + margin
                && (position[1] - (250.0 - w.y as f32)).abs() <= w.rady as f32 + margin
        })
    }
    pub(super) fn walls<'a>(
        &'a self,
        track: &'a Track,
    ) -> impl Iterator<Item = (usize, &'a crate::legacy_physics::Tracker)> {
        self.walls
            .iter()
            .map(|&index| (index, &track.trackers[index]))
    }
    pub(in crate::ai::perception) fn clearance(
        &self,
        track: &Track,
        start: [f32; 3],
        end: [f32; 3],
        margin: f32,
    ) -> Option<WallHit> {
        let candidates = self.wall_candidates(start, end, margin);
        tracing::trace!(target: crate::ai::diagnostics::TARGET, check="wall_query",
            candidates=candidates.len() as u64, total=self.walls.len() as u64, "static wall query");
        super::wall_clearance_filtered(
            candidates.into_iter().map(|i| (i, &track.trackers[i])),
            start,
            end,
            margin,
            |i, point| self.seam_hides_wall(track, i, point),
        )
    }
    pub(in crate::ai::perception) fn seam_hides_wall(
        &self,
        track: &Track,
        wall: usize,
        world: [f32; 3],
    ) -> bool {
        let source = [world[0], 250.0 - world[1], -world[2]];
        self.seams.get(wall).is_some_and(|pairs| {
            pairs.iter().any(|&(surface, other)| {
                crate::legacy_physics::support_contains(&track.trackers[other], source)
                    && crate::legacy_physics::support_seam_height_and_span(
                        &track.trackers[wall],
                        &track.trackers[surface],
                        source,
                    )
            })
        })
    }
    fn wall_candidates(&self, start: [f32; 3], end: [f32; 3], margin: f32) -> Vec<usize> {
        if !start.iter().chain(&end).all(|v| v.is_finite()) || !margin.is_finite() || margin < 0.0 {
            return self.walls.clone();
        }
        let margin = f64::from(margin);
        let min = [0, 2].map(|a| wall_cell(f64::from(start[a].min(end[a])) - margin));
        let max = [0, 2].map(|a| wall_cell(f64::from(start[a].max(end[a])) + margin));
        self.wall_cells
            .within(min, max)
            .unwrap_or_else(|| self.walls.clone())
    }
    /// Static occupancy is separate from a directed ray: a zero-length ray
    /// cannot detect that the car starts inside an inflated safety envelope.
    pub(in crate::ai::perception) fn overlaps(
        &self,
        track: &Track,
        position: [f32; 3],
        margin: f32,
    ) -> bool {
        self.wall_candidates(position, position, margin)
            .into_iter()
            .any(|i| {
                if self.seam_hides_wall(track, i, position) {
                    return false;
                }
                let wall = &track.trackers[i];
                let center = crate::world::position([wall.x, wall.y, wall.z]);
                let extent = [wall.radx, wall.rady, wall.radz];
                (0..3).all(|axis| {
                    (f64::from(position[axis]) - f64::from(center[axis])).abs()
                        < f64::from(extent[axis]) + f64::from(margin)
                })
            })
    }
}
// Query bounds use f64 so margin expansion cannot round inward before cell selection.
fn wall_cell(value: f64) -> i32 {
    libm::floor(value / f64::from(super::CELL)) as i32
}

fn ramps(supports: &[SupportPatch], links: &[SurfaceConnection]) -> Vec<RampFeature> {
    let mut groups = petgraph::unionfind::UnionFind::new(supports.len());
    let slopes: BTreeMap<_, _> = supports
        .iter()
        .enumerate()
        .filter(|(_, p)| p.sloped())
        .filter_map(|(i, p)| match p.surface {
            SurfaceKind::Tracker(t) => Some((t, i)),
            SurfaceKind::Ground => None,
        })
        .collect();
    for link in links {
        if let (SurfaceKind::Tracker(a), SurfaceKind::Tracker(b)) = (link.from, link.to)
            && let (Some(&a), Some(&b)) = (slopes.get(&a), slopes.get(&b))
            && supports[a].normal[0] * supports[b].normal[0]
                + supports[a].normal[2] * supports[b].normal[2]
                > 0.0
        {
            groups.union(a, b);
        }
    }
    let mut features = BTreeMap::<usize, Vec<usize>>::new();
    for (tracker, index) in slopes {
        features
            .entry(groups.find(index))
            .or_default()
            .push(tracker);
    }
    let mut features: Vec<_> = features
        .into_values()
        .map(|trackers| RampFeature {
            id: trackers[0],
            trackers,
        })
        .collect();
    features.sort_by_key(|r| r.id);
    features
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "navigation/wall_tests.rs"]
mod wall_tests;
