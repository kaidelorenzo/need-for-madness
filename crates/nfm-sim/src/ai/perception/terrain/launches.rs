//! Ordinary ramp approaches shared by power gathering and repair interception.
use super::{Landing, SurfaceKind, TerrainIndex, Track, sample};
use crate::ai::Observation;

#[derive(Clone, Copy, Debug)]
pub struct Launch {
    /// Connected ramp feature; several collision surfaces may share this ID.
    pub ramp: usize,
    pub tracker: usize,
    pub entry: [f32; 3],
    /// Ground approach cost estimate. Candidate queries use straight-line
    /// distance; reachability queries return a routed distance. Neither certifies motion.
    pub approach_distance: f32,
    /// Valid footprint-center offsets across the chosen launch line.
    pub lateral_clearance: [f32; 2],
    pub exit: [f32; 3],
    pub origin: [f32; 3],
    pub velocity: [f32; 3],
    pub landing: Landing,
}

#[derive(Clone, Copy)]
enum ApproachSearch {
    Candidate,
    Visible,
    Reachable,
}

impl TerrainIndex {
    /// Recheck the same ramp with a different takeoff heading and line.
    pub fn angled_launch(
        &self,
        track: &Track,
        car: &Observation,
        launch: &Launch,
        line: [f32; 3],
        direction: [f32; 2],
    ) -> Option<Launch> {
        // Leave room to settle on the diagonal heading before ramp contact
        // constrains grip.
        const SETTLE_DISTANCE: f32 = 2000.0;
        let run =
            self.navigation
                .ramp_run(launch.ramp, launch.tracker, line, direction, car.radius)?;
        let base = run.points[0];
        let crest = *run.points.last()?;
        let along =
            |a: [f32; 3], b: [f32; 3]| (b[0] - a[0]) * direction[0] + (b[2] - a[2]) * direction[1];
        let forward = launch.velocity[0].hypot(launch.velocity[2]);
        let original = [launch.velocity[0] / forward, launch.velocity[2] / forward];
        let lost_crest = (launch.origin[0] - crest[0]) * original[0]
            + (launch.origin[2] - crest[2]) * original[1];
        if along(base, crest) < car.wheelbase || lost_crest > car.wheelbase {
            return None;
        }
        let setback = crate::ai::motion::alignment_distance(
            car,
            direction,
            self.grip_at(track, car.position),
        )
        .max(car.wheelbase)
            + SETTLE_DISTANCE;
        let entry = [
            base[0] - direction[0] * setback,
            base[1] + car.wheel_offset,
            base[2] - direction[1] * setback,
        ];
        if along(car.position, entry) <= 0.0
            || self
                .navigation
                .clearance(track, car.position, entry, car.radius)
                .is_some()
        {
            return None;
        }
        let support = self.below(track, entry)?;
        if (entry[1] - car.wheel_offset - support.position[1]).abs() > car.wheel_offset {
            return None;
        }
        let supported = run.approach_from(entry, car.wheel_offset, direction)?;
        if supported.windows(2).any(|p| {
            self.navigation
                .clearance(track, p[0], p[1], car.radius)
                .is_some()
        }) {
            return None;
        }
        let grade = -(run.normal[0] * direction[0] + run.normal[2] * direction[1]) / run.normal[1];
        let planar = car.speed / libm::sqrtf(1.0 + grade * grade);
        let velocity = [direction[0] * planar, grade * planar, direction[1] * planar];
        let origin = [crest[0], crest[1] + car.wheel_offset, crest[2]];
        let landing = self.landing(track, origin, velocity, car.wheel_offset)?;
        let exit = [
            origin[0] + direction[0] * car.radius * 2.0,
            origin[1],
            origin[2] + direction[1] * car.radius * 2.0,
        ];
        Some(Launch {
            entry,
            origin,
            velocity,
            exit,
            landing,
            approach_distance: (entry[0] - car.position[0]).hypot(entry[2] - car.position[2]),
            lateral_clearance: run.lateral_clearance,
            ..*launch
        })
    }

    #[allow(
        clippy::too_many_lines,
        reason = "One bounded geometry query keeps ramp admission and launch estimates together"
    )]
    pub fn launches(
        &self,
        track: &Track,
        car: &Observation,
        range: f32,
        alignment: [f32; 3],
    ) -> Vec<Launch> {
        self.launches_using(track, car, range, alignment, ApproachSearch::Reachable)
    }
    pub fn launch_candidates(
        &self,
        track: &Track,
        car: &Observation,
        range: f32,
        alignment: [f32; 3],
    ) -> Vec<Launch> {
        self.launches_using(track, car, range, alignment, ApproachSearch::Candidate)
    }
    pub fn visible_launches(
        &self,
        track: &Track,
        car: &Observation,
        range: f32,
        alignment: [f32; 3],
    ) -> Vec<Launch> {
        self.launches_using(track, car, range, alignment, ApproachSearch::Visible)
            .into_iter()
            .filter(|launch| {
                crate::ai::perception::flight::Trajectory::new(
                    launch.origin,
                    launch.velocity,
                    [0.; 3],
                    0.0,
                )
                .is_clear(
                    track,
                    launch.landing.seconds,
                    car.radius.max(car.wheel_offset),
                )
            })
            .collect()
    }
    #[allow(
        clippy::too_many_lines,
        reason = "One geometry query preserves the shared ramp/landing admission order"
    )]
    fn launches_using(
        &self,
        track: &Track,
        car: &Observation,
        range: f32,
        alignment: [f32; 3],
        search: ApproachSearch,
    ) -> Vec<Launch> {
        let _span =
            tracing::trace_span!(target: crate::ai::diagnostics::TARGET, "launch_query").entered();
        if car.speed <= 0.0 {
            return Vec::new();
        }
        let surface = self.grip_at(track, car.position);
        let mut routes = super::path::GroundRoutes::new(&self.navigation, track, car.radius);
        self.navigation
            .ramps()
            .iter()
            .flat_map(|feature| {
                feature
                    .trackers
                    .iter()
                    .map(move |&tracker| (feature.id, tracker))
            })
            .filter_map(|(feature, index)| {
                let ramp = &track.trackers[index];
                if ramp.xy.abs() >= 90
                    || ramp.zy.abs() >= 90
                    || (ramp.xy == 0 && ramp.zy == 0)
                    || ramp.radx <= 0
                    || ramp.rady <= 0
                    || ramp.radz <= 0
                {
                    return None;
                }
                let center = crate::world::position([ramp.x, ramp.y, ramp.z]).map(|v| v as f32);
                let dx = center[0] - car.position[0];
                let dz = center[2] - car.position[2];
                if dx * dx + dz * dz > range * range {
                    return None;
                }
                let normal = sample(track, SurfaceKind::Tracker(index), center)?.normal;
                let horizontal = libm::sqrtf(normal[0] * normal[0] + normal[2] * normal[2]);
                if horizontal <= 0.0 || normal[1] <= 0.0 {
                    return None;
                }
                let direction = [-normal[0] / horizontal, -normal[2] / horizontal];
                let across = [-direction[1], direction[0]];
                let half_width = [(ramp.radx as f32, across[0]), (ramp.radz as f32, across[1])]
                    .into_iter()
                    .filter(|(_, d)| d.abs() > f32::EPSILON)
                    .map(|(extent, d)| extent / d.abs())
                    .fold(f32::INFINITY, f32::min)
                    // Extents are half-widths, so reserve one footprint radius
                    // per edge. Two radii reject lanes wider than the vehicle.
                    - car.radius;
                if half_width <= 0.0 {
                    return None;
                }
                let lateral = ((alignment[0] - center[0]) * across[0]
                    + (alignment[2] - center[2]) * across[1])
                    .clamp(-half_width, half_width);
                let offset = across.map(|v| v * lateral);
                let line = [center[0] + offset[0], center[1], center[2] + offset[1]];
                let run = self
                    .navigation
                    .ramp_run(feature, index, line, direction, car.radius)?;
                let base = run.points[0];
                let setback = crate::ai::motion::alignment_distance(car, direction, surface);
                let approach = (car.speed.abs() / 7.2_f32.to_radians()).max(setback);
                let entry = [
                    base[0] - direction[0] * approach,
                    base[1] + car.wheel_offset,
                    base[2] - direction[1] * approach,
                ];
                // Joining nearer the slope is valid only once heading and tyre
                // motion can settle before the climb. A closest-point query
                // must not erase the staging distance it was given.
                let join_limit = [
                    base[0] - direction[0] * setback,
                    entry[1],
                    base[2] - direction[1] * setback,
                ];
                let at = |point: [f32; 3], lateral: f32| {
                    [
                        point[0] + across[0] * lateral,
                        entry[1],
                        point[2] + across[1] * lateral,
                    ]
                };
                let region = [
                    at(entry, run.lateral_clearance[0]),
                    at(entry, run.lateral_clearance[1]),
                    at(join_limit, run.lateral_clearance[1]),
                    at(join_limit, run.lateral_clearance[0]),
                ];
                // A fully reserved run-up leaves a lateral segment, not an
                // area. Keep that valid target when its center is obstructed.
                let region = if approach > setback {
                    &region[..]
                } else {
                    &region[..2]
                };
                // Preserve the caller's requested launch alignment when it is
                // reachable. Otherwise a different part of the usable lane is
                // valid; the nominal entry is never a compulsory waypoint.
                let preferred = [entry, join_limit];
                let mut route_to = |region: &[[f32; 3]]| match search {
                    ApproachSearch::Candidate => routes.approach_candidate(car.position, region),
                    ApproachSearch::Visible => routes
                        .direct_region(car.position, region)
                        .ok()
                        .map(|r| (r.destination(), r.length)),
                    ApproachSearch::Reachable => routes
                        .region(car.position, region)
                        .ok()
                        .map(|r| (r.destination(), r.length)),
                };
                let (join, approach_distance) =
                    route_to(&preferred).or_else(|| route_to(region))?;
                let shift = (join[0] - entry[0]) * across[0] + (join[2] - entry[2]) * across[1];
                let line = [
                    line[0] + across[0] * shift,
                    line[1],
                    line[2] + across[1] * shift,
                ];
                let run = self
                    .navigation
                    .ramp_run(feature, index, line, direction, car.radius)?;
                let crest = *run.points.last()?;
                // The tangent launch model assumes both axles can be supported
                // on the climb. A short prop/edge may kick one wheel, but is
                // not evidence of the full-speed takeoff predicted below.
                if run
                    .points
                    .windows(2)
                    .map(|pair| {
                        let a = pair[0];
                        let b = pair[1];
                        libm::sqrtf(
                            (b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2),
                        )
                    })
                    .sum::<f32>()
                    < car.wheelbase
                {
                    return None;
                }
                let support = self.below(track, join)?;
                if (join[1] - car.wheel_offset - support.position[1]).abs() > car.wheel_offset {
                    return None;
                }
                let position = [crest[0], crest[1] + car.wheel_offset, crest[2]];
                let supported = run.approach_from(join, car.wheel_offset, direction)?;
                if supported.windows(2).any(|pair| {
                    self.navigation
                        .clearance(track, pair[0], pair[1], car.radius)
                        .is_some()
                }) {
                    return None;
                }
                let grade =
                    -(run.normal[0] * direction[0] + run.normal[2] * direction[1]) / run.normal[1];
                let planar = car.speed / libm::sqrtf(1.0 + grade * grade);
                let velocity = [direction[0] * planar, grade * planar, direction[1] * planar];
                let landing = self.landing(track, position, velocity, car.wheel_offset)?;
                let exit = [
                    position[0] + direction[0] * car.radius * 2.0,
                    position[1],
                    position[2] + direction[1] * car.radius * 2.0,
                ];
                Some(Launch {
                    ramp: feature,
                    tracker: index,
                    entry: join,
                    approach_distance,
                    lateral_clearance: run.lateral_clearance,
                    exit,
                    origin: position,
                    velocity,
                    landing,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        definition::RaceDefinition, input::Input, legacy_physics::Tracker, race::Simulation,
        roster::PlayerCount,
    };

    #[test]
    fn an_opposing_approach_cannot_join_at_the_slopes_base() {
        let mut sim = Simulation::default();
        sim.step([Input::NEUTRAL; 2]);
        let mut car = sim.ai_observations()[0].clone();
        car.position = [1000.0, car.wheel_offset, -4000.0];
        car.radius = 100.0;
        car.speed = 200.0;
        car.power = 98.0;
        let track = Track {
            trackers: vec![Tracker {
                source_object: None,
                x: 0,
                y: -327,
                z: 5000,
                radx: 1000,
                rady: 1000,
                radz: 1000,
                xy: 0,
                zy: -30,
                skid: 0,
                damage: 1,
                notwall: false,
            }],
            ..Default::default()
        };
        let index = TerrainIndex::new(&track);
        let target = [0.0, 2000.0, -9000.0];
        car.pose.yaw = 0.0;
        car.velocity = [0.0, 0.0, -200.0];
        let aligned = index.launch_candidates(&track, &car, 12000.0, target)[0];
        car.pose.yaw = 180.0;
        car.velocity = [0.0, 0.0, 200.0];
        let opposed = index.launch_candidates(&track, &car, 12000.0, target)[0];
        assert!(
            opposed.entry[2] > aligned.entry[2] + car.radius * 2.0,
            "an opposing heading/velocity needs room behind the ramp: {aligned:?} {opposed:?}"
        );
        // Facing the ramp alone must not discard sideways or opposite momentum.
        car.pose.yaw = 0.0;
        let sliding = index.launch_candidates(&track, &car, 12000.0, target)[0];
        assert!(sliding.entry[2] > aligned.entry[2] + car.radius * 2.0);
        // The reserved staging line still admits a different lateral join when
        // its nominal center is blocked; it must not become an invalid polygon.
        let mut blocked = track.clone();
        blocked.trackers.push(Tracker {
            source_object: None,
            x: opposed.entry[0] as i32,
            y: 200,
            z: -opposed.entry[2] as i32,
            radx: 50,
            rady: 500,
            radz: 50,
            xy: 0,
            zy: 90,
            skid: 0,
            damage: 1,
            notwall: false,
        });
        car.pose.yaw = 180.0;
        let alternatives =
            TerrainIndex::new(&blocked).launch_candidates(&blocked, &car, 12000.0, target);
        assert!(
            !alternatives.is_empty(),
            "keep the unblocked part of the staging line"
        );
        assert!(
            alternatives
                .iter()
                .all(|l| l.entry[0].abs() > car.radius + 50.0)
        );
    }

    #[test]
    fn a_launch_lane_requires_one_vehicle_radius_of_side_clearance() {
        let mut sim =
            Simulation::from_definition(&RaceDefinition::practice(PlayerCount::new(1).unwrap()));
        sim.step([Input::NEUTRAL]);
        let mut car = sim.ai_observations()[0].clone();
        car.position = [0.0, car.wheel_offset, 0.0];
        car.speed = 200.0;
        car.radius = 100.0;
        let mut track = Track {
            trackers: vec![Tracker {
                source_object: None,
                x: 0,
                y: -327,
                z: 5000,
                radx: 150,
                rady: 1000,
                radz: 1000,
                xy: 0,
                zy: -30,
                skid: 0,
                damage: 1,
                notwall: false,
            }],
            ..Track::default()
        };
        let index = TerrainIndex::new(&track);
        let candidates = index.launches(&track, &car, 12000.0, [0.0, 2000.0, -9000.0]);
        assert!(
            !candidates.is_empty(),
            "a 300 cm lane fits a 200 cm diameter footprint"
        );
        assert!(
            candidates
                .iter()
                .all(|launch| launch.origin[0].abs() <= 50.0)
        );
        car.wheelbase = 3000.0;
        assert!(
            index
                .launches(&track, &car, 12000.0, [0.0, 2000.0, -9000.0])
                .is_empty(),
            "a climb shorter than the axle span cannot establish the estimated tangent launch"
        );
        car.wheelbase = 200.0;
        track.trackers[0].radx = 99;
        let index = TerrainIndex::new(&track);
        assert!(
            index
                .launches(&track, &car, 12000.0, [0.0, 2000.0, -9000.0])
                .is_empty()
        );
    }
}

#[cfg(test)]
mod landing_safety_tests {
    use super::*;
    use crate::{input::Input, legacy_physics::Tracker, race::Simulation};

    #[test]
    fn opportunistic_jump_rejects_a_wall_on_its_landing_arc() {
        let mut sim = Simulation::default();
        sim.step([Input::NEUTRAL; 2]);
        let mut car = sim.ai_observations()[0].clone();
        car.position = [0.0, car.wheel_offset, 0.0];
        car.speed = 200.0;
        car.radius = 100.0;
        let mut track = Track {
            trackers: vec![Tracker {
                source_object: None,
                x: 0,
                y: -327,
                z: 5000,
                radx: 500,
                rady: 1000,
                radz: 1000,
                xy: 0,
                zy: -30,
                skid: 0,
                damage: 1,
                notwall: false,
            }],
            ..Default::default()
        };
        let launch =
            TerrainIndex::new(&track).visible_launches(&track, &car, 12000.0, car.position)[0];
        let hit = crate::ai::perception::flight::Trajectory::new(
            launch.origin,
            launch.velocity,
            [0.; 3],
            0.0,
        )
        .at(launch.landing.seconds * 0.8);
        track.trackers.push(Tracker {
            source_object: None,
            x: hit[0] as i32,
            y: 250 - hit[1] as i32,
            z: -hit[2] as i32,
            radx: 500,
            rady: 300,
            radz: 20,
            xy: 0,
            zy: 90,
            skid: 0,
            damage: 3,
            notwall: false,
        });
        let blocked = TerrainIndex::new(&track);
        assert!(
            !blocked
                .launches(&track, &car, 12000.0, car.position)
                .is_empty(),
            "specialized flight planners may still find another path from this ramp"
        );
        assert!(
            blocked
                .visible_launches(&track, &car, 12000.0, car.position)
                .is_empty(),
            "an ordinary power jump must not commit to a wall on the descent"
        );
    }
}
