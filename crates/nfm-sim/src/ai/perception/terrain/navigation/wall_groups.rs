//! Connected wall volumes supply route corners; original directed faces still
//! decide every visibility edge. Grouping changes neither collision nor support.
use super::{Track, wall_cell};
use crate::ai::perception::terrain::spatial::Cells;
use std::collections::BTreeMap;

type Bounds = [[f64; 3]; 2];
#[derive(Default)]
pub(in crate::ai::perception::terrain) struct WallGroups {
    membership: Vec<usize>,
    bounds: BTreeMap<usize, Bounds>,
}
impl WallGroups {
    pub fn new(track: &Track, walls: &[usize], cells: &Cells<usize>) -> Self {
        let bounds = |i: usize| {
            let t = &track.trackers[i];
            let center = crate::world::position([t.x, t.y, t.z]).map(f64::from);
            let extent = [t.radx, t.rady, t.radz].map(f64::from);
            [
                std::array::from_fn(|a| center[a] - extent[a]),
                std::array::from_fn(|a| center[a] + extent[a]),
            ]
        };
        let mut groups = petgraph::unionfind::UnionFind::new(track.trackers.len());
        // Keep a shared interior, rather than collapsing a chain of adjacent
        // walls (or a whole track boundary) into one enclosing rectangle.
        let mut interiors: Vec<_> = (0..track.trackers.len()).map(bounds).collect();
        for &i in walls {
            let a: Bounds = bounds(i);
            let min = [0, 2].map(|axis| wall_cell(a[0][axis]));
            let max = [0, 2].map(|axis| wall_cell(a[1][axis]));
            for j in cells.within(min, max).unwrap_or_else(|| walls.to_vec()) {
                if j <= i {
                    continue;
                }
                let left = groups.find(i);
                let right = groups.find(j);
                let a = interiors[left];
                let b = interiors[right];
                let intersection: Bounds = [
                    std::array::from_fn(|axis| a[0][axis].max(b[0][axis])),
                    std::array::from_fn(|axis| a[1][axis].min(b[1][axis])),
                ];
                if (0..3).all(|axis| intersection[0][axis] < intersection[1][axis]) {
                    groups.union(left, right);
                    interiors[groups.find(left)] = intersection;
                }
            }
        }
        let membership: Vec<_> = (0..track.trackers.len()).map(|i| groups.find(i)).collect();
        let mut joined = BTreeMap::<usize, Bounds>::new();
        for &i in walls {
            let b = bounds(i);
            joined
                .entry(membership[i])
                .and_modify(|a| {
                    for axis in 0..3 {
                        a[0][axis] = a[0][axis].min(b[0][axis]);
                        a[1][axis] = a[1][axis].max(b[1][axis]);
                    }
                })
                .or_insert(b);
        }
        Self {
            membership,
            bounds: joined,
        }
    }
    pub fn feature(&self, tracker: usize) -> usize {
        self.membership[tracker]
    }
    pub fn bounds(&self, feature: usize) -> Bounds {
        self.bounds[&feature]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ai::perception::terrain::NavigationMap, legacy_physics::Tracker};
    #[test]
    fn common_interior_groups_faces_but_not_a_connected_chain() {
        let track = Track {
            trackers: [0, 150, 300, 2000]
                .into_iter()
                .map(|x| Tracker {
                    x,
                    y: 0,
                    z: 0,
                    radx: 100,
                    rady: 100,
                    radz: 100,
                    xy: 90,
                    zy: 0,
                    skid: 0,
                    damage: 1,
                    notwall: false,
                    source_object: Some(1),
                })
                .collect(),
            ..Default::default()
        };
        let navigation = NavigationMap::new(&track);
        let groups = navigation.wall_groups;
        assert_eq!(groups.feature(0), groups.feature(1));
        assert_ne!(
            groups.feature(0),
            groups.feature(2),
            "a wall chain has no shared interior"
        );
        assert_ne!(
            groups.feature(2),
            groups.feature(3),
            "art ownership does not join disjoint volumes"
        );
        assert_eq!(
            groups.bounds(groups.feature(0)),
            [[-100., 150., -100.], [250., 350., 100.]]
        );
    }
}
