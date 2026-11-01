//! A bounded visibility graph around blocking solid colliders.
//! Discover adjoining blockers from failed visibility edges, without route timers.
//! Edges are directed: the source walls have different front/back behavior.
use super::{Track, wall_clearance, wall_clearance_in};

/// First two corners of a verified local path, including the final target.
#[derive(Clone, Copy, Debug)]
pub struct Detour {
    pub waypoint: [f32; 3],
    pub following: [f32; 3],
}

const MAX_BLOCKERS: usize = 8;

pub(in crate::ai::perception) fn detour(
    track: &Track,
    origin: [f32; 3],
    end: [f32; 3],
    margin: f32,
) -> Option<Detour> {
    let first = wall_clearance(track, origin, end, margin)?;
    // Nodes use the origin/end height interval. Filter once, rather than scan
    // floors/scenery again for every directed graph edge. Keep source indices,
    // one-sided face tests, full geometry and stable tie-breaking unchanged.
    let walls: Vec<_> = wall_candidates(track, [origin[1], end[1]], margin).collect();
    let mut blockers = vec![first.tracker];
    loop {
        let mut points = vec![origin, end];
        for &index in &blockers {
            let wall = &track.trackers[index];
            let center = crate::world::position([wall.x, wall.y, wall.z]);
            // Stay outside the inflated collision volume, including its corners.
            let x = wall.radx as f32 + margin + 1.0;
            let z = wall.radz as f32 + margin + 1.0;
            for (dx, dz) in [(-x, -z), (-x, z), (x, -z), (x, z)] {
                points.push([center[0] as f32 + dx, origin[1], center[2] as f32 + dz]);
            }
        }
        // Every visibility edge lies inside the nodes' bounding rectangle.
        // Recompute after discovering blockers: new corners can extend it.
        let local: Vec<_> = local_walls(walls.iter().copied(), &points, margin).collect();
        let mut edges = vec![vec![f32::INFINITY; points.len()]; points.len()];
        let mut discovered = Vec::new();
        for a in 0..points.len() {
            for b in 0..points.len() {
                if a == b {
                    continue;
                }
                if let Some(hit) =
                    wall_clearance_in(local.iter().copied(), points[a], points[b], margin)
                {
                    if !blockers.contains(&hit.tracker) && !discovered.contains(&hit.tracker) {
                        discovered.push(hit.tracker);
                    }
                } else {
                    let dx = points[a][0] - points[b][0];
                    let dz = points[a][2] - points[b][2];
                    let cost = libm::sqrtf(dx * dx + dz * dz);
                    edges[a][b] = cost;
                }
            }
        }
        if let Some(waypoint) = shortest_path(&edges) {
            return Some(Detour {
                waypoint: points[waypoint[0]],
                following: points[waypoint[1]],
            });
        }
        // Adjoining walls can cover the first collider's corners. Include
        // their corners too, still testing every edge against all solids.
        let remaining = MAX_BLOCKERS - blockers.len();
        if discovered.is_empty() || remaining == 0 {
            return None;
        }
        blockers.extend(discovered.into_iter().take(remaining));
    }
}

fn local_walls<'a>(
    walls: impl Iterator<Item = (usize, &'a crate::legacy_physics::Tracker)>,
    points: &[[f32; 3]],
    margin: f32,
) -> impl Iterator<Item = (usize, &'a crate::legacy_physics::Tracker)> {
    let bounds = [0, 2].map(|axis| {
        points
            .iter()
            .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], p| {
                [lo.min(f64::from(p[axis])), hi.max(f64::from(p[axis]))]
            })
    });
    walls.filter(move |(_, wall)| {
        [(wall.x, wall.radx), (-wall.z, wall.radz)]
            .into_iter()
            .zip(bounds)
            .all(|((center, radius), [lo, hi])| {
                let extent = f64::from(radius) + f64::from(margin);
                f64::from(center) + extent >= lo && f64::from(center) - extent <= hi
            })
    })
}

fn wall_candidates(
    track: &Track,
    heights: [f32; 2],
    margin: f32,
) -> impl Iterator<Item = (usize, &crate::legacy_physics::Tracker)> {
    let low = f64::from(heights[0].min(heights[1]));
    let high = f64::from(heights[0].max(heights[1]));
    track.trackers.iter().enumerate().filter(move |(_, wall)| {
        let center = 250.0 - f64::from(wall.y);
        let extent = f64::from(wall.rady) + f64::from(margin);
        (wall.xy.abs() == 90 || wall.zy.abs() == 90)
            && wall.radx > 0
            && wall.rady > 0
            && wall.radz > 0
            && low <= center + extent
            && high >= center - extent
    })
}

fn shortest_path(edges: &[Vec<f32>]) -> Option<[usize; 2]> {
    let mut costs = vec![f32::INFINITY; edges.len()];
    let mut visited = vec![false; edges.len()];
    let mut previous = vec![None; edges.len()];
    costs[0] = 0.0;
    for _ in 0..edges.len() {
        let node = (0..edges.len())
            .filter(|&n| !visited[n])
            .min_by(|&a, &b| costs[a].total_cmp(&costs[b]).then(a.cmp(&b)))?;
        if !costs[node].is_finite() {
            break;
        }
        if node == 1 {
            let mut waypoint = node;
            let mut following = node;
            while let Some(parent) = previous[waypoint] {
                if parent == 0 {
                    return Some([waypoint, following]);
                }
                following = waypoint;
                waypoint = parent;
            }
            return None;
        }
        visited[node] = true;
        for next in 0..edges.len() {
            let cost = costs[node] + edges[node][next];
            if cost < costs[next] {
                costs[next] = cost;
                previous[next] = Some(node);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn compound_rails_have_clear_detours_without_crossing_their_posts() {
        for (source, post) in [
            (
                include_str!("../../../../../../assets/models/rail.rad"),
                -770.0,
            ),
            (
                include_str!("../../../../../../assets/models/spikes.rad"),
                -300.0,
            ),
        ] {
            let model = Arc::new(crate::model::Model::parse_object(source).unwrap());
            for yaw in [0, 90, 180, 270] {
                let track = Track::parse_stage(
                    &format!("set(37,0,4000,{yaw})\nchk(37,0,20000,0,1)"),
                    |_| Ok(model.clone()),
                )
                .unwrap();
                let post = if yaw >= 180 { -post } else { post };
                let (origin, end) = if yaw % 180 == 0 {
                    ([post, 44.0, 0.0], [post, 44.0, -8000.0])
                } else {
                    (
                        [-4000.0, 44.0, -4000.0 - post],
                        [4000.0, 44.0, -4000.0 - post],
                    )
                };
                assert!(
                    wall_clearance(&track, origin, end, 220.0).is_some(),
                    "yaw={yaw}"
                );
                let route = detour(&track, origin, end, 220.0)
                    .expect("compound barrier needs a route around its outside");
                let waypoint = route.waypoint;
                assert!(wall_clearance(&track, waypoint, route.following, 220.0).is_none());
                assert!(
                    wall_clearance(&track, origin, waypoint, 220.0).is_none(),
                    "{yaw}: {waypoint:?}"
                );
                assert_ne!(waypoint, end);
                // The broad phase must preserve exact face choice and distance,
                // including altitude rejection and safety-margin boundaries.
                for heights in [
                    [0.0, 0.0],
                    [44.0, 44.0],
                    [800.0, 800.0],
                    [44.0, 2000.0],
                    [2000.0, 0.0],
                ] {
                    for margin in [0.0, 220.0, 1000.0] {
                        let a = [origin[0], heights[0], origin[2]];
                        let b = [end[0], heights[1], end[2]];
                        let key = |hit: Option<super::super::WallHit>| {
                            hit.map(|hit| (hit.tracker, hit.distance.to_bits()))
                        };
                        assert_eq!(
                            key(wall_clearance(&track, a, b, margin)),
                            key(wall_clearance_in(
                                local_walls(
                                    wall_candidates(&track, heights, margin),
                                    &[a, b],
                                    margin
                                ),
                                a,
                                b,
                                margin
                            ))
                        );
                    }
                }
            }
        }
    }
}
