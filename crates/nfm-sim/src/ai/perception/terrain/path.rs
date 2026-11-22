//! A bounded visibility graph around blocking solid colliders.
//! Discover adjoining blockers from failed visibility edges, without route timers.
//! Edges are directed: the source walls have different front/back behavior.
#[cfg(test)]
use super::wall_clearance_in;
use super::{NavigationMap, Track, wall_clearance_filtered};
use petgraph::{
    algo::astar,
    graph::DiGraph,
    visit::{EdgeFiltered, EdgeRef},
};
use std::{cell::RefCell, collections::HashMap};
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

/// Exact directed visibility results, shared only while resolving one group of
/// alternatives on this immutable track at this clearance. Never rollback state.
pub(super) struct GroundRoutes<'a> {
    navigation: &'a NavigationMap,
    track: &'a Track,
    margin: f32,
    edges: HashMap<([u32; 3], [u32; 3]), Option<super::WallHit>>,
    requests: u32,
}
impl<'a> GroundRoutes<'a> {
    pub fn new(navigation: &'a NavigationMap, track: &'a Track, margin: f32) -> Self {
        Self {
            navigation,
            track,
            margin,
            edges: HashMap::new(),
            requests: 0,
        }
    }
    pub fn region(
        &mut self,
        origin: [f32; 3],
        region: &[[f32; 3]],
    ) -> Result<GroundRoute, RouteError> {
        let mut region = region.to_vec();
        region.dedup();
        if region.len() > 1 && region.first() == region.last() {
            region.pop();
        }
        find(self, origin, Target::Region(&region))
    }
    /// Choose an unobstructed destination in a run-up region. This is an
    /// opportunity, not a certified route: the driving layer owns getting there.
    pub fn approach_candidate(
        &self,
        origin: [f32; 3],
        region: &[[f32; 3]],
    ) -> Option<([f32; 3], f32)> {
        let target = Target::Region(region);
        target.check(origin, self.margin).ok()?;
        target
            .candidates(&[], origin)
            .into_iter()
            .filter(|&point| !self.navigation.overlaps(self.track, point, self.margin))
            .map(|point| (point, distance(origin, point)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }
    /// Find a visible join without constructing a detour graph. Used for
    /// opportunistic jumps; ordinary navigation still owns reaching the goal.
    pub fn direct_region(
        &mut self,
        origin: [f32; 3],
        region: &[[f32; 3]],
    ) -> Result<GroundRoute, RouteError> {
        let target = Target::Region(region);
        target.check(origin, self.margin)?;
        target
            .candidates(&[], origin)
            .into_iter()
            .filter(|&end| self.indexed_clearance(origin, end).is_none())
            .map(|end| GroundRoute {
                points: vec![end],
                length: distance(origin, end),
            })
            .min_by(|a, b| a.length.total_cmp(&b.length))
            .ok_or(RouteError::Unreachable)
    }
    /// Direct visibility has no graph-local wall subset yet. Reuse the track's
    /// static index rather than scanning every wall for each candidate join.
    fn indexed_clearance(&mut self, start: [f32; 3], end: [f32; 3]) -> Option<super::WallHit> {
        self.requests += 1;
        *self
            .edges
            .entry((start.map(f32::to_bits), end.map(f32::to_bits)))
            .or_insert_with(|| {
                self.navigation
                    .clearance(self.track, start, end, self.margin)
            })
    }
    // Broad-phase subsets may differ between routes, but must contain every
    // wall intersecting this edge. Therefore the exact result depends only on
    // its directed endpoints and this query's fixed track/clearance.
    fn clearance<'b>(
        &mut self,
        walls: impl Iterator<Item = (usize, &'b crate::legacy_physics::Tracker)>,
        start: [f32; 3],
        end: [f32; 3],
    ) -> Option<super::WallHit> {
        self.requests += 1;
        *self
            .edges
            .entry((start.map(f32::to_bits), end.map(f32::to_bits)))
            .or_insert_with(|| {
                wall_clearance_filtered(walls, start, end, self.margin, |wall, point| {
                    self.navigation.seam_hides_wall(self.track, wall, point)
                })
            })
    }
}
impl Drop for GroundRoutes<'_> {
    fn drop(&mut self) {
        tracing::trace!(target: crate::ai::diagnostics::TARGET,
            requests=self.requests, unique_edges=self.edges.len(), "ground route work");
    }
}

pub(in crate::ai::perception) fn ground_route(
    navigation: &NavigationMap,
    track: &Track,
    origin: [f32; 3],
    end: [f32; 3],
    margin: f32,
) -> Result<GroundRoute, RouteError> {
    find(
        &mut GroundRoutes::new(navigation, track, margin),
        origin,
        Target::Point(end),
    )
}
pub(in crate::ai::perception) fn ground_route_in(
    navigation: &NavigationMap,
    track: &Track,
    origin: [f32; 3],
    region: &[[f32; 3]],
    margin: f32,
) -> Result<GroundRoute, RouteError> {
    GroundRoutes::new(navigation, track, margin).region(origin, region)
}
fn find(
    query: &mut GroundRoutes<'_>,
    origin: [f32; 3],
    target: Target<'_>,
) -> Result<GroundRoute, RouteError> {
    let (navigation, track, margin) = (query.navigation, query.track, query.margin);
    let _span =
        tracing::trace_span!(target: crate::ai::diagnostics::TARGET, "ground_route").entered();
    target.check(origin, margin)?;
    let end = target.closest(origin);
    let Some(first) = query.indexed_clearance(origin, end) else {
        return Ok(GroundRoute {
            points: vec![end],
            length: distance(origin, end),
        });
    };
    // Nodes use the origin/end height interval. Filter once, rather than scan
    // floors/scenery again for every directed graph edge. Keep source indices,
    // one-sided face tests, full geometry and stable tie-breaking unchanged.
    let walls: Vec<_> = wall_candidates(navigation, track, [origin[1], end[1]], margin).collect();
    let mut blockers = vec![navigation.wall_groups.feature(first.tracker)];
    loop {
        let mut corners = Vec::new();
        for &index in &blockers {
            let [min, max] = navigation.wall_groups.bounds(index);
            // Connected faces describe one obstacle, rather than consuming the
            // route budget individually. These are candidate corners only;
            // all visibility checks still use the original directed colliders.
            let low = [0, 2].map(|axis| (min[axis] - f64::from(margin) - 1.0) as f32);
            let high = [0, 2].map(|axis| (max[axis] + f64::from(margin) + 1.0) as f32);
            for (x, z) in [
                (low[0], low[1]),
                (low[0], high[1]),
                (high[0], low[1]),
                (high[0], high[1]),
            ] {
                corners.push([x, origin[1], z]);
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
        if let Some(route) = visible_path(query, &points, target, extra_start, &local) {
            return Ok(route);
        }
        // A failed search still discovers blockers in the original exhaustive
        // order. Most successful searches never need this graph-wide scan.
        let mut discovered = Vec::new();
        for a in 0..points.len() {
            for b in 0..points.len() {
                if a != b
                    && let Some(hit) = query.clearance(local.iter().copied(), points[a], points[b])
                    && !blockers.contains(&navigation.wall_groups.feature(hit.tracker))
                    && !discovered.contains(&navigation.wall_groups.feature(hit.tracker))
                {
                    discovered.push(navigation.wall_groups.feature(hit.tracker));
                }
            }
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

fn visible_path(
    query: &mut GroundRoutes<'_>,
    points: &[[f32; 3]],
    target: Target<'_>,
    extra_start: usize,
    walls: &[(usize, &crate::legacy_physics::Tracker)],
) -> Option<GroundRoute> {
    let mut graph =
        DiGraph::<(), ()>::with_capacity(points.len(), points.len() * (points.len() - 1));
    let nodes: Vec<_> = points.iter().map(|_| graph.add_node(())).collect();
    for a in 0..points.len() {
        for b in 0..points.len() {
            if a != b {
                graph.add_edge(nodes[a], nodes[b], ());
            }
        }
    }
    // Let petgraph request visibility only for nodes A* actually expands.
    // Edge order matches the eager graph, preserving its path/tie choices.
    let result = {
        let visibility = RefCell::new(&mut *query);
        let visible = EdgeFiltered::from_fn(&graph, |edge| {
            visibility
                .borrow_mut()
                .clearance(
                    walls.iter().copied(),
                    points[edge.source().index()],
                    points[edge.target().index()],
                )
                .is_none()
        });
        astar(
            &visible,
            nodes[0],
            |n| n == nodes[1] || n.index() >= extra_start,
            |e| distance(points[e.source().index()], points[e.target().index()]),
            |n| distance(points[n.index()], target.closest(points[n.index()])),
        )
    };
    result.map(|(length, path)| GroundRoute {
        points: path
            .into_iter()
            .skip(1)
            .map(|n| points[n.index()])
            .collect(),
        length,
    })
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

    fn visibility_track() -> Track {
        Track {
            trackers: vec![crate::legacy_physics::Tracker {
                source_object: None,
                x: 0,
                y: 0,
                z: 2000,
                radx: 500,
                rady: 1000,
                radz: 100,
                xy: 0,
                zy: 90,
                skid: 0,
                damage: 1,
                notwall: false,
            }],
            ..Track::default()
        }
    }

    #[test]
    fn compound_pillar_faces_do_not_exhaust_the_obstacle_budget() {
        let mut track = Track::default();
        for row in 0..6 {
            for z in if row % 2 == 0 {
                [-200, 400]
            } else {
                [-400, 200]
            } {
                for (dx, dz, radx, radz, xy, zy) in [
                    (90, 0, 150, 96, -90, 0),
                    (-90, 0, 150, 96, 90, 0),
                    (0, -42, 150, 90, 0, 90),
                    (0, 42, 150, 90, 0, -90),
                ] {
                    track.trackers.push(crate::legacy_physics::Tracker {
                        source_object: None,
                        x: -row * 1000 + dx,
                        y: -110,
                        z: z + dz,
                        radx,
                        rady: 420,
                        radz,
                        xy,
                        zy,
                        skid: 5,
                        damage: 3,
                        notwall: false,
                    });
                }
            }
        }
        let nav = NavigationMap::new(&track);
        let origin = [700., 58., 64.];
        let end = [-14150., 58., 0.];
        let margin = 122.;
        let route = ground_route(&nav, &track, origin, end, margin)
            .expect("twelve pillars, not 48 unrelated faces");
        assert_eq!(route.destination(), end);
        let mut previous = origin;
        for &point in route.points() {
            assert!(wall_clearance(&track, previous, point, margin).is_none());
            previous = point;
        }
    }

    #[test]
    fn indexed_direct_edges_match_the_full_scan_and_share_cached_visibility() {
        let mut track = visibility_track();
        for i in 1..100 {
            let mut wall = track.trackers[0].clone();
            wall.x += i * 5000;
            track.trackers.push(wall);
        }
        let nav = NavigationMap::new(&track);
        let key =
            |hit: Option<super::super::WallHit>| hit.map(|h| (h.tracker, h.distance.to_bits()));
        for margin in [0.0, 100.0, 600.0] {
            let mut query = GroundRoutes::new(&nav, &track, margin);
            for (start, end) in [
                ([0., 200., 0.], [0., 200., -4000.]),
                ([0., 200., -4000.], [0., 200., 0.]),
                ([2000., 200., 0.], [2000., 200., -4000.]),
                ([0., 2000., 0.], [0., 2000., -4000.]),
            ] {
                let expected = wall_clearance_in(nav.walls(&track), start, end, margin);
                assert_eq!(key(query.indexed_clearance(start, end)), key(expected));
                let count = query.edges.len();
                assert_eq!(
                    key(query.clearance(nav.walls(&track), start, end)),
                    key(expected)
                );
                assert_eq!(
                    query.edges.len(),
                    count,
                    "graph and direct queries share an exact directed edge"
                );
            }
        }
    }

    #[test]
    fn run_up_candidates_leave_route_planning_to_the_selected_goal() {
        let track = visibility_track();
        let nav = NavigationMap::new(&track);
        let mut query = GroundRoutes::new(&nav, &track, 100.0);
        let origin = [0., 200., 0.];
        let region = [[-2000., 200., -4000.], [2000., 200., -4000.]];
        let (target, _) = query.approach_candidate(origin, &region).unwrap();
        assert_eq!(target, [0., 200., -4000.]);
        assert_eq!(
            query.requests, 0,
            "selection must not search a detour for every ramp"
        );
        assert!(
            nav.clearance(&track, origin, target, 100.0).is_some(),
            "a valid run-up target need not have a direct approach"
        );
        let route = query.region(origin, &region).unwrap();
        assert!(query.requests > 0);
        assert_ne!(
            route.points(),
            &[target],
            "actual navigation still resolves the intervening wall"
        );
    }

    #[test]
    fn opportunistic_joins_use_visible_lane_points_without_a_detour_search() {
        let track = visibility_track();
        let nav = NavigationMap::new(&track);
        let origin = [0., 200., 0.];
        let mut query = GroundRoutes::new(&nav, &track, 100.);
        let region = [[-2000., 200., -4000.], [2000., 200., -4000.]];
        let route = query.direct_region(origin, &region).unwrap();
        assert_eq!(route.points().len(), 1);
        assert!(
            nav.clearance(&track, origin, route.destination(), 100.)
                .is_none()
        );
        assert_eq!(
            query.requests, 3,
            "only the nearest join and lane endpoints are tested"
        );
        assert_eq!(
            query.direct_region(origin, &[[0., 200., -4000.]]),
            Err(RouteError::Unreachable)
        );
    }

    #[test]
    fn lazy_visibility_keeps_eager_a_star_ties_without_checking_the_entire_graph() {
        let track = visibility_track();
        let navigation = NavigationMap::new(&track);
        let points = [
            [0., 200., 0.],
            [0., 200., -4000.],
            [-601., 200., -2201.],
            [-601., 200., -1799.],
            [601., 200., -2201.],
            [601., 200., -1799.],
            [-20000., 200., 0.],
            [20000., 200., 0.],
        ];
        let mut eager = DiGraph::<(), f32>::new();
        let nodes: Vec<_> = points.iter().map(|_| eager.add_node(())).collect();
        for a in 0..points.len() {
            for b in 0..points.len() {
                if a != b
                    && navigation
                        .clearance(&track, points[a], points[b], 100.)
                        .is_none()
                {
                    eager.add_edge(nodes[a], nodes[b], distance(points[a], points[b]));
                }
            }
        }
        let (length, path) = astar(
            &eager,
            nodes[0],
            |n| n == nodes[1],
            |e| *e.weight(),
            |n| distance(points[n.index()], points[1]),
        )
        .unwrap();
        let expected = GroundRoute {
            points: path
                .into_iter()
                .skip(1)
                .map(|n| points[n.index()])
                .collect(),
            length,
        };
        let mut query = GroundRoutes::new(&navigation, &track, 100.);
        let walls: Vec<_> = navigation.walls(&track).collect();
        let actual = visible_path(
            &mut query,
            &points,
            Target::Point(points[1]),
            points.len(),
            &walls,
        )
        .unwrap();
        assert_eq!(actual, expected);
        assert!(query.requests < u32::try_from(points.len() * (points.len() - 1)).unwrap());
    }

    #[test]
    fn shared_routes_preserve_direction_height_and_clearance_without_stale_edges() {
        let mut track = visibility_track();
        track.trackers.push(crate::legacy_physics::Tracker {
            source_object: None,
            x: 600,
            y: -2250,
            z: 2000,
            radx: 200,
            rady: 300,
            radz: 100,
            xy: 0,
            zy: 90,
            skid: 0,
            damage: 1,
            notwall: false,
        });
        let navigation = NavigationMap::new(&track);
        for margin in [50., 300.] {
            let mut query = GroundRoutes::new(&navigation, &track, margin);
            let mut first_edges = 0;
            for repeat in 0..2 {
                for height in [200., 3000.] {
                    for reverse in [false, true] {
                        let (from, to) = if reverse { (-4000., 0.) } else { (0., -4000.) };
                        let origin = [0., height, from];
                        for width in [0., 800.] {
                            for target_height in [height, 3500.] {
                                let region =
                                    [[-width, target_height, to], [width, target_height, to]];
                                assert_eq!(
                                    query.region(origin, &region),
                                    ground_route_in(&navigation, &track, origin, &region, margin)
                                );
                            }
                        }
                        let inside = [0., height, -2000.];
                        for (a, b) in [(inside, origin), (origin, inside)] {
                            let key = |hit: Option<super::super::WallHit>| {
                                hit.map(|h| (h.tracker, h.distance.to_bits()))
                            };
                            assert_eq!(
                                key(query.clearance(navigation.walls(&track), a, b)),
                                key(navigation.clearance(&track, a, b, margin))
                            );
                        }
                    }
                }
                if repeat == 0 {
                    first_edges = query.edges.len();
                } else {
                    assert_eq!(
                        query.edges.len(),
                        first_edges,
                        "repeating identical queries needs no new visibility tests"
                    );
                }
            }
        }
    }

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
                    source_object: None,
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
