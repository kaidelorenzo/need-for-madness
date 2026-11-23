//! Follow one launch lane through connected, rising support patches.
use super::{NavigationMap, SupportPatch, SurfaceKind, geometry::line_interval};

pub(in crate::ai::perception::terrain) struct RampRun {
    pub points: Vec<[f32; 3]>,
    pub normal: [f32; 3],
    pub surface: SurfaceKind,
    pub lateral_clearance: [f32; 2],
}
impl RampRun {
    /// Continue from a chosen join point or from a car already on the ramp.
    pub(in crate::ai::perception::terrain) fn approach_from(
        &self,
        position: [f32; 3],
        wheel_offset: f32,
        direction: [f32; 2],
    ) -> Option<Vec<[f32; 3]>> {
        let along = |point: [f32; 3]| {
            (point[0] - position[0]) * direction[0] + (point[2] - position[2]) * direction[1]
        };
        let next = self.points.partition_point(|&point| along(point) < 0.0);
        let first = *self.points.get(next)?;
        let support = if next == 0 {
            first
        } else {
            let before = self.points[next - 1];
            let (a, b) = (along(before), along(first));
            let fraction = -a / (b - a);
            [
                position[0],
                before[1] + (first[1] - before[1]) * fraction,
                position[2],
            ]
        };
        if (support[1] - (position[1] - wheel_offset)).abs() > wheel_offset {
            return None;
        }
        let mut points: Vec<_> = std::iter::once(position)
            .chain(
                std::iter::once(support)
                    .chain(self.points[next..].iter().copied())
                    .map(|p| [p[0], p[1] + wheel_offset, p[2]]),
            )
            .collect();
        points.dedup();
        Some(points)
    }
}
struct Lane<'a> {
    patch: &'a SupportPatch,
    range: [f32; 2],
}
impl NavigationMap {
    /// A rolling car can hold this line onto an incline and through the crest.
    /// Callers supply the existing route's direction and how far it may look.
    pub(in crate::ai) fn has_ramp_lane(
        &self,
        track: &crate::race::Track,
        car: &crate::ai::Observation,
        forward: [f32; 2],
        reach: f32,
    ) -> bool {
        let position = car.position;
        self.ramps.iter().any(|feature| {
            feature.trackers.iter().any(|&id| {
                let Some(patch) = self.support(SurfaceKind::Tracker(id)) else {
                    return false;
                };
                if !line_interval(&patch.boundary, position, forward)
                    .is_some_and(|[entry, exit]| entry <= reach && exit > 0.0)
                {
                    return false;
                }
                let Some(run) = self.ramp_run(feature.id, id, position, forward, car.radius) else {
                    return false;
                };
                let Some(points) = run.approach_from(position, car.wheel_offset, forward) else {
                    return false;
                };
                let crest = run.points.last().expect("ramp run records its crest");
                let along = |p: [f32; 3]| {
                    (p[0] - position[0]) * forward[0] + (p[2] - position[2]) * forward[1]
                };
                let start = along(run.points[0]);
                let end = along(*crest);
                let exit = [
                    crest[0] + forward[0] * car.wheelbase,
                    crest[1] + car.wheel_offset,
                    crest[2] + forward[1] * car.wheelbase,
                ];
                end - start >= car.wheelbase
                    && start <= reach
                    && points.windows(2).all(|pair| {
                        self.clearance(track, pair[0], pair[1], car.radius)
                            .is_none()
                    })
                    && self
                        .clearance(
                            track,
                            [crest[0], crest[1] + car.wheel_offset, crest[2]],
                            exit,
                            car.radius,
                        )
                        .is_none()
            })
        })
    }

    pub(in crate::ai::perception::terrain) fn ramp_run(
        &self,
        feature: usize,
        start: usize,
        origin: [f32; 3],
        direction: [f32; 2],
        radius: f32,
    ) -> Option<RampRun> {
        let feature = self.ramps.iter().find(|r| r.id == feature)?;
        let across = [-direction[1], direction[0]];
        let lanes: Vec<_> = feature
            .trackers
            .iter()
            .filter_map(|&tracker| self.support(SurfaceKind::Tracker(tracker)))
            .filter_map(|patch| {
                if patch.normal[0] * direction[0] + patch.normal[2] * direction[1] >= 0.0 {
                    return None;
                }
                let offset = |sign: f32| {
                    [
                        origin[0] + across[0] * radius * sign,
                        origin[1],
                        origin[2] + across[1] * radius * sign,
                    ]
                };
                let left = line_interval(&patch.boundary, offset(-1.0), direction)?;
                let right = line_interval(&patch.boundary, offset(1.0), direction)?;
                let range = [left[0].max(right[0]), left[1].min(right[1])];
                (range[0] < range[1]).then_some(Lane { patch, range })
            })
            .collect();
        let mut current = lanes
            .iter()
            .position(|l| l.patch.surface == SurfaceKind::Tracker(start))?;
        let mut along = lanes[current].range[0] + 1.0;
        if along >= lanes[current].range[1] {
            return None;
        }
        let point = |lane: &Lane<'_>, along: f32| {
            let (x, z) = (
                origin[0] + direction[0] * along,
                origin[2] + direction[1] * along,
            );
            [x, lane.patch.height([f64::from(x), f64::from(z)]) as f32, z]
        };
        let mut points = vec![point(&lanes[current], along)];
        let mut clearance = [f32::NEG_INFINITY, f32::INFINITY];
        for _ in 0..lanes.len() {
            let lane = &lanes[current];
            let next = lanes
                .iter()
                .enumerate()
                .filter(|(_, next)| next.range[1] > lane.range[1])
                .filter_map(|(index, next)| {
                    let seam = self.connections_from(lane.patch.surface).find(|c| {
                        (c.from == lane.patch.surface && c.to == next.patch.surface)
                            || (c.to == lane.patch.surface && c.from == next.patch.surface)
                    })?;
                    let seam = line_interval(&seam.passage, origin, direction)?;
                    let enter = seam[0].max(along).max(next.range[0]);
                    let exit = seam[1].min(lane.range[1]).min(next.range[1]);
                    (enter <= exit).then_some((index, enter.midpoint(exit)))
                })
                .max_by(|(a, _), (b, _)| {
                    lanes[*a].range[1]
                        .total_cmp(&lanes[*b].range[1])
                        .then(b.cmp(a))
                });
            let end = next.map_or(lane.range[1] - 1.0, |(_, t)| t).max(along);
            // Across a convex patch the narrowest lane section occurs at an
            // endpoint. Reserve the footprint, not an invented road width.
            for t in [along, end] {
                let width = line_interval(&lane.patch.boundary, point(lane, t), across)?;
                clearance[0] = clearance[0].max(width[0] + radius);
                clearance[1] = clearance[1].min(width[1] - radius);
            }
            points.push(point(lane, end));
            if let Some((index, t)) = next {
                current = index;
                along = t;
            } else {
                if clearance[0] > clearance[1] {
                    return None;
                }
                return Some(RampRun {
                    points,
                    normal: lane.patch.normal,
                    surface: lane.patch.surface,
                    lateral_clearance: clearance,
                });
            }
        }
        None
    }
}
