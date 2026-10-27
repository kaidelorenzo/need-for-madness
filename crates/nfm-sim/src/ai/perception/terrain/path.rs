//! A bounded visibility graph around blocking solid colliders.
//! Discover adjoining blockers from failed visibility edges, without route timers.
//! Edges are directed: the source walls have different front/back behavior.
use super::{Track, wall_clearance};

const MAX_BLOCKERS: usize = 8;

pub(in crate::ai::perception) fn detour(
    track: &Track,
    origin: [f32; 3],
    end: [f32; 3],
    margin: f32,
) -> Option<[f32; 3]> {
    let first = wall_clearance(track, origin, end, margin)?;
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
        let mut edges = vec![vec![f32::INFINITY; points.len()]; points.len()];
        let mut discovered = Vec::new();
        for a in 0..points.len() {
            for b in 0..points.len() {
                if a == b {
                    continue;
                }
                if let Some(hit) = wall_clearance(track, points[a], points[b], margin) {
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
            return Some(points[waypoint]);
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

fn shortest_path(edges: &[Vec<f32>]) -> Option<usize> {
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
            while let Some(parent) = previous[waypoint] {
                if parent == 0 {
                    return Some(waypoint);
                }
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
