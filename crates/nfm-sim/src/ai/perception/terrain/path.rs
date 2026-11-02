//! A bounded visibility graph around blocking solid colliders.
//! Discover adjoining blockers from failed visibility edges, without route timers.
//! Edges are directed: the source walls have different front/back behavior.
use super::{NavigationMap, Track, wall_clearance_in};
use petgraph::{algo::astar, graph::DiGraph};
mod target;
use target::Target;

/// A geometric route through open ground. Vehicle feasibility is checked separately.
#[derive(Clone, Debug, PartialEq)]
pub struct GroundRoute {
    /// All corners after the origin, ending at the requested destination.
    points: Vec<[f32; 3]>,
    pub length: f32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RouteError {
    #[error("navigation requires finite positions and non-negative clearance")]
    InvalidRequest,
    #[error("the bounded route search exhausted its obstacle budget")]
    SearchBudget,
    #[error("no route was found through the explored geometry")]
    Unreachable,
}
impl GroundRoute {
    #[must_use]
    pub fn points(&self) -> &[[f32; 3]] {
        &self.points
    }

    #[must_use]
    pub fn waypoint(&self) -> [f32; 3] {
        self.points[0]
    }
    #[must_use]
    pub fn destination(&self) -> [f32; 3] {
        self.points[self.points.len() - 1]
    }
    #[must_use]
    pub fn following(&self) -> [f32; 3] {
        self.points[1.min(self.points.len() - 1)]
    }
}

const MAX_BLOCKERS: usize = 8;

pub(in crate::ai::perception) fn ground_route(
    navigation: &NavigationMap,
    track: &Track,
    origin: [f32; 3],
    end: [f32; 3],
    margin: f32,
) -> Result<GroundRoute, RouteError> {
    find(navigation, track, origin, Target::Point(end), margin)
}
pub(in crate::ai::perception) fn ground_route_in(
    navigation: &NavigationMap,
    track: &Track,
    origin: [f32; 3],
    region: &[[f32; 3]],
    margin: f32,
) -> Result<GroundRoute, RouteError> {
    let mut region = region.to_vec();
    region.dedup();
    if region.len() > 1 && region.first() == region.last() {
        region.pop();
    }
    find(navigation, track, origin, Target::Region(&region), margin)
}
fn find(
    navigation: &NavigationMap,
    track: &Track,
    origin: [f32; 3],
    target: Target<'_>,
    margin: f32,
) -> Result<GroundRoute, RouteError> {
    target.check(origin, margin)?;
    let end = target.closest(origin);
    let Some(first) = navigation.clearance(track, origin, end, margin) else {
        return Ok(GroundRoute {
            points: vec![end],
            length: distance(origin, end),
        });
    };
    // Nodes use the origin/end height interval. Filter once, rather than scan
    // floors/scenery again for every directed graph edge. Keep source indices,
    // one-sided face tests, full geometry and stable tie-breaking unchanged.
    let walls: Vec<_> = wall_candidates(navigation, track, [origin[1], end[1]], margin).collect();
    let mut blockers = vec![first.tracker];
    loop {
        let mut corners = Vec::new();
        for &index in &blockers {
            let wall = &track.trackers[index];
            let center = crate::world::position([wall.x, wall.y, wall.z]);
            // Stay outside the inflated collision volume, including its corners.
            let x = wall.radx as f32 + margin + 1.0;
            let z = wall.radz as f32 + margin + 1.0;
            for (dx, dz) in [(-x, -z), (-x, z), (x, -z), (x, z)] {
                corners.push([center[0] as f32 + dx, origin[1], center[2] as f32 + dz]);
            }
        }
        let goals = target.candidates(&corners, origin);
        // Preserve point-route node order; extra region goals follow the corners.
        let mut points = vec![origin, goals[0]];
        points.extend_from_slice(&corners);
        let extra_start = points.len();
        points.extend_from_slice(&goals[1..]);
        // Every visibility edge lies inside the nodes' bounding rectangle.
        // Recompute after discovering blockers: new corners can extend it.
        let local: Vec<_> = local_walls(walls.iter().copied(), &points, margin).collect();
        let mut graph = DiGraph::<(), f32>::new();
        let nodes: Vec<_> = points.iter().map(|_| graph.add_node(())).collect();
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
                    graph.add_edge(nodes[a], nodes[b], distance(points[a], points[b]));
                }
            }
        }
        if let Some((length, path)) = astar(
            &graph,
            nodes[0],
            |n| n == nodes[1] || n.index() >= extra_start,
            |e| *e.weight(),
            |n| distance(points[n.index()], target.closest(points[n.index()])),
        ) {
            return Ok(GroundRoute {
                points: path
                    .into_iter()
                    .skip(1)
                    .map(|n| points[n.index()])
                    .collect(),
                length,
            });
        }
        // Adjoining walls can cover the first collider's corners. Include
        // their corners too, still testing every edge against all solids.
        let remaining = MAX_BLOCKERS - blockers.len();
        if discovered.is_empty() {
            return Err(RouteError::Unreachable);
        }
        if remaining == 0 {
            return Err(RouteError::SearchBudget);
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

fn wall_candidates<'a>(
    navigation: &'a NavigationMap,
    track: &'a Track,
    heights: [f32; 2],
    margin: f32,
) -> impl Iterator<Item = (usize, &'a crate::legacy_physics::Tracker)> {
    let low = f64::from(heights[0].min(heights[1]));
    let high = f64::from(heights[0].max(heights[1]));
    navigation.walls(track).filter(move |(_, wall)| {
        let center = 250.0 - f64::from(wall.y);
        let extent = f64::from(wall.rady) + f64::from(margin);
        low <= center + extent && high >= center - extent
    })
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    libm::hypotf(a[0] - b[0], a[2] - b[2])
}

#[cfg(test)]
mod tests {
    use super::super::wall_clearance;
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
                let route = ground_route(&NavigationMap::new(&track), &track, origin, end, 220.0)
                    .expect("compound barrier needs a route around its outside");
                let waypoint = route.waypoint();
                assert!(wall_clearance(&track, waypoint, route.following(), 220.0).is_none());
                assert!(
                    wall_clearance(&track, origin, waypoint, 220.0).is_none(),
                    "{yaw}: {waypoint:?}"
                );
                assert_ne!(waypoint, end);
                let full: Vec<_> = std::iter::once(origin)
                    .chain(route.points().iter().copied())
                    .collect();
                assert!(
                    full.windows(2)
                        .all(|p| wall_clearance(&track, p[0], p[1], 220.0).is_none())
                );
                let length: f32 = full.windows(2).map(|p| distance(p[0], p[1])).sum();
                assert!((length - route.length).abs() < 0.01);
                assert_eq!(
                    ground_route(&NavigationMap::new(&track), &track, origin, end, 220.0).unwrap(),
                    route
                );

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
                                    wall_candidates(
                                        &NavigationMap::new(&track),
                                        &track,
                                        heights,
                                        margin
                                    ),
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

#[cfg(test)]
mod route_contracts {
    use super::*;
    #[test]
    fn ordinary_direct_routes_are_explicit_and_invalid_requests_are_rejected() {
        let track = Track::default();
        let map = NavigationMap::new(&track);
        let end = [0.0, 44.0, -1000.0];
        let route = ground_route(&map, &track, [0.0, 44.0, 0.0], end, 65.0).unwrap();
        assert_eq!(route.points(), &[end]);
        assert!((route.length - 1000.0).abs() < f32::EPSILON);
        assert_eq!(
            ground_route(&map, &track, [f32::NAN, 0.0, 0.0], end, 65.0),
            Err(RouteError::InvalidRequest)
        );
        assert_eq!(
            ground_route(&map, &track, [0.0; 3], end, -1.0),
            Err(RouteError::InvalidRequest)
        );
    }
}

#[cfg(test)]
mod region_contracts {
    use super::*;
    fn enclosed_center() -> Track {
        Track {
            trackers: [(90, 0), (-90, 0), (0, 90), (0, -90)]
                .map(|(xy, zy)| crate::legacy_physics::Tracker {
                    x: 0,
                    y: 0,
                    z: 2000,
                    radx: 300,
                    rady: 1000,
                    radz: 300,
                    xy,
                    zy,
                    skid: 0,
                    damage: 3,
                    notwall: false,
                })
                .to_vec(),
            ..Track::default()
        }
    }
    #[test]
    fn an_obstructed_preferred_point_does_not_block_an_entire_goal_region() {
        let track = enclosed_center();
        let map = NavigationMap::new(&track);
        let origin = [0.0, 44.0, 0.0];
        assert_eq!(
            ground_route(&map, &track, origin, [0.0, 44.0, -2000.0], 55.0),
            Err(RouteError::Unreachable)
        );
        let mut region = vec![
            [-900.0, 44.0, -2000.0],
            [900.0, 44.0, -2000.0],
            [900.0, 44.0, -4000.0],
            [-900.0, 44.0, -4000.0],
        ];
        for _ in 0..2 {
            let route = ground_route_in(&map, &track, origin, &region, 55.0).unwrap();
            let end = route.destination();
            assert!(end[0].abs() <= 900.0 && (-4000.0..=-2000.0).contains(&end[2]));
            let path: Vec<_> = std::iter::once(origin)
                .chain(route.points().iter().copied())
                .collect();
            assert!(
                path.windows(2)
                    .all(|p| map.clearance(&track, p[0], p[1], 55.0).is_none())
            );
            assert_eq!(
                route,
                ground_route_in(&map, &track, origin, &region, 55.0).unwrap()
            );
            region.reverse();
        }
    }
    #[test]
    fn regions_include_the_current_position_and_reject_invalid_geometry() {
        let track = Track::default();
        let map = NavigationMap::new(&track);
        let region = [
            [0.0, 44.0, 0.0],
            [100.0, 44.0, 0.0],
            [100.0, 44.0, 100.0],
            [0.0, 44.0, 100.0],
        ];
        let origin = [50.0, 44.0, 50.0];
        let route = ground_route_in(&map, &track, origin, &region, 55.0).unwrap();
        assert_eq!(route.destination(), origin);
        assert!(route.length.abs() < f32::EPSILON);
        assert_eq!(
            ground_route_in(&map, &track, origin, &[], 55.0),
            Err(RouteError::InvalidRequest)
        );
        let mut nonhorizontal = region;
        nonhorizontal[0][1] = 100.0;
        assert_eq!(
            ground_route_in(&map, &track, origin, &nonhorizontal, 55.0),
            Err(RouteError::InvalidRequest)
        );
        let concave = [
            [0.0, 44.0, 0.0],
            [100.0, 44.0, 0.0],
            [25.0, 44.0, 25.0],
            [100.0, 44.0, 100.0],
            [0.0, 44.0, 100.0],
        ];
        assert_eq!(
            ground_route_in(&map, &track, origin, &concave, 55.0),
            Err(RouteError::InvalidRequest)
        );
    }
}
