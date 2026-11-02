//! Ordinary ramp approaches shared by power gathering and repair interception.
use super::{Landing, SurfaceKind, TerrainIndex, Track, sample, wall_clearance};
use crate::ai::Observation;

#[derive(Clone, Copy, Debug)]
pub struct Launch {
    pub tracker: usize,
    pub entry: [f32; 3],
    /// Valid footprint-center offsets across the chosen launch line.
    pub lateral_clearance: [f32; 2],
    pub exit: [f32; 3],
    pub origin: [f32; 3],
    pub velocity: [f32; 3],
    pub landing: Landing,
}

impl TerrainIndex {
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
        if car.speed <= 0.0 {
            return Vec::new();
        }
        track
            .trackers
            .iter()
            .enumerate()
            .filter_map(|(index, ramp)| {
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
                let grade = horizontal / normal[1];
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
                let run = [
                    (ramp.radx as f32 - offset[0].abs(), direction[0]),
                    (ramp.radz as f32 - offset[1].abs(), direction[1]),
                ]
                .into_iter()
                .filter(|(_, d)| d.abs() > f32::EPSILON)
                .map(|(extent, d)| extent / d.abs())
                .fold(ramp.rady as f32 / grade, f32::min);
                if run <= car.radius {
                    return None;
                }
                let point = |along: f32| {
                    [
                        center[0] + offset[0] + direction[0] * along,
                        center[1],
                        center[2] + offset[1] + direction[1] * along,
                    ]
                };
                let base = sample(track, SurfaceKind::Tracker(index), point(-run + 1.0))?;
                let crest = sample(track, SurfaceKind::Tracker(index), point(run - 1.0))?;
                if crest.position[1] <= base.position[1] {
                    return None;
                }
                let approach = car.speed.abs() / 7.2_f32.to_radians();
                let entry = [
                    base.position[0] - direction[0] * approach,
                    base.position[1] + car.wheel_offset,
                    base.position[2] - direction[1] * approach,
                ];
                let support = self.below(track, entry)?;
                if (entry[1] - car.wheel_offset - support.position[1]).abs() > car.wheel_offset {
                    return None;
                }
                let position = [
                    crest.position[0],
                    crest.position[1] + car.wheel_offset,
                    crest.position[2],
                ];
                if wall_clearance(track, entry, position, car.radius).is_some() {
                    return None;
                }
                let planar = car.speed / libm::sqrtf(1.0 + grade * grade);
                let velocity = [direction[0] * planar, grade * planar, direction[1] * planar];
                let landing = self.landing(track, position, velocity, car.wheel_offset)?;
                let exit = [
                    position[0] + direction[0] * car.radius * 2.0,
                    position[1],
                    position[2] + direction[1] * car.radius * 2.0,
                ];
                Some(Launch {
                    tracker: index,
                    entry,
                    lateral_clearance: [-half_width - lateral, half_width - lateral],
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
        track.trackers[0].radx = 99;
        let index = TerrainIndex::new(&track);
        assert!(
            index
                .launches(&track, &car, 12000.0, [0.0, 2000.0, -9000.0])
                .is_empty()
        );
    }
}
