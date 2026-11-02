//! Ramp launches are ordinary support geometry plus a same-speed ballistic arc.
//! Only ramps on the intended approach are considered; no stage/car identities.
use super::super::{Observation, flight::Trajectory};
use super::{Landing, Surface, TerrainIndex, Track, WallHit, sample};

#[derive(Clone, Copy, Debug)]
pub struct RampJump {
    pub launch: Surface,
    pub landing: Landing,
}
impl TerrainIndex {
    pub fn ramp_jump(
        &self,
        track: &Track,
        car: &Observation,
        target: [f32; 3],
        wall: WallHit,
        margin: f32,
    ) -> Option<RampJump> {
        let delta = [target[0] - car.position[0], target[2] - car.position[2]];
        let length = libm::sqrtf(delta[0] * delta[0] + delta[1] * delta[1]);
        if !car.contact.supported()
            || !length.is_finite()
            || length <= 0.0
            || !car.speed.is_finite()
            || car.speed <= 0.0
            || !margin.is_finite()
            || margin < 0.0
        {
            return None;
        }
        let direction = delta.map(|v| v / length);
        let obstacle = track.trackers.get(wall.tracker)?;
        let center = crate::world::position([obstacle.x, obstacle.y, obstacle.z]);
        let beyond = (center[0] as f32 - car.position[0]) * direction[0]
            + (center[2] as f32 - car.position[2]) * direction[1]
            + direction[0].abs() * (obstacle.radx as f32 + margin)
            + direction[1].abs() * (obstacle.radz as f32 + margin);
        self.navigation
            .ramps()
            .iter()
            .flat_map(|feature| {
                feature
                    .trackers
                    .iter()
                    .map(move |&index| (feature.id, index))
            })
            .filter_map(|(feature, index)| {
                let run = self.navigation.ramp_run(
                    feature,
                    index,
                    car.position,
                    direction,
                    car.radius,
                )?;
                let point = *run.points.last()?;
                let exit = along(car.position, point, direction);
                if exit <= 0.0 || exit >= wall.distance {
                    return None;
                }
                let launch = sample(track, run.surface, point)?;
                let supported = run.approach_from(car.position, car.wheel_offset, direction)?;
                if supported.windows(2).any(|p| {
                    self.navigation
                        .clearance(track, p[0], p[1], car.radius)
                        .is_some()
                }) {
                    return None;
                }
                let grade = -(launch.normal[0] * direction[0] + launch.normal[2] * direction[1])
                    / launch.normal[1];
                if grade <= 0.0 {
                    return None;
                }
                let planar = car.speed.min(car.max_speed()) / libm::sqrtf(1.0 + grade * grade);
                let velocity = [direction[0] * planar, grade * planar, direction[1] * planar];
                let position = [point[0], launch.position[1] + car.wheel_offset, point[2]];
                let landing = self.landing(track, position, velocity, car.wheel_offset)?;
                let progress = (landing.surface.position[0] - car.position[0]) * direction[0]
                    + (landing.surface.position[2] - car.position[2]) * direction[1];
                if progress <= beyond
                    || !Trajectory::new(position, velocity, [0.; 3], 0.0).is_clear(
                        track,
                        landing.seconds,
                        car.radius.max(car.wheel_offset),
                    )
                {
                    return None;
                }
                Some((exit, RampJump { launch, landing }))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, jump)| jump)
    }
}

fn along(origin: [f32; 3], point: [f32; 3], direction: [f32; 2]) -> f32 {
    (point[0] - origin[0]) * direction[0] + (point[2] - origin[2]) * direction[1]
}
