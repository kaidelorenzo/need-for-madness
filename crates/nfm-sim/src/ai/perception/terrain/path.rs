//! A bounded visibility graph around the first blocking solid collider.
//! Recompute from immutable geometry: no detour timer or oscillating ray preference.
use super::{Track, wall_clearance};

pub(in crate::ai::perception) fn detour(
    track: &Track,
    origin: [f32; 3],
    end: [f32; 3],
    margin: f32,
) -> Option<[f32; 3]> {
    let hit = wall_clearance(track, origin, end, margin)?;
    let wall = &track.trackers[hit.tracker];
    let center = crate::world::position([wall.x, wall.y, wall.z]);
    // Stay outside the inflated collision volume, including its corners.
    let x = wall.radx as f32 + margin + 1.0;
    let z = wall.radz as f32 + margin + 1.0;
    let corner = |dx, dz| [center[0] as f32 + dx, origin[1], center[2] as f32 + dz];
    let points = [
        origin,
        end,
        corner(-x, -z),
        corner(-x, z),
        corner(x, -z),
        corner(x, z),
    ];
    let mut edges = [[f32::INFINITY; 6]; 6];
    for a in 0..6 {
        for b in a + 1..6 {
            if wall_clearance(track, points[a], points[b], margin).is_none() {
                let dx = points[a][0] - points[b][0];
                let dz = points[a][2] - points[b][2];
                let cost = libm::sqrtf(dx * dx + dz * dz);
                edges[a][b] = cost;
                edges[b][a] = cost;
            }
        }
    }
    let mut costs = [f32::INFINITY; 6];
    let mut visited = [false; 6];
    let mut previous = [None; 6];
    costs[0] = 0.0;
    for _ in 0..6 {
        let node = (0..6)
            .filter(|&n| !visited[n])
            .min_by(|&a, &b| costs[a].total_cmp(&costs[b]).then(a.cmp(&b)))?;
        if !costs[node].is_finite() {
            break;
        }
        if node == 1 {
            let mut waypoint = node;
            while let Some(parent) = previous[waypoint] {
                if parent == 0 {
                    return Some(points[waypoint]);
                }
                waypoint = parent;
            }
            return None;
        }
        visited[node] = true;
        for next in 0..6 {
            let cost = costs[node] + edges[node][next];
            if cost < costs[next] {
                costs[next] = cost;
                previous[next] = Some(node);
            }
        }
    }
    None
}
