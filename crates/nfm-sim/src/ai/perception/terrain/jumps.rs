//! Ramp launches are ordinary support geometry plus a same-speed ballistic arc.
//! Only ramps on the intended approach are considered; no stage/car identities.
use super::super::{Observation, flight::Trajectory};
use super::{Landing, Surface, SurfaceKind, TerrainIndex, Track, WallHit, sample, wall_clearance};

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
        track
            .trackers
            .iter()
            .enumerate()
            .filter_map(|(index, ramp)| {
                if ramp.radx <= 0
                    || ramp.rady <= 0
                    || ramp.radz <= 0
                    || ramp.xy.abs() == 90
                    || ramp.zy.abs() == 90
                    || (ramp.xy == 0 && ramp.zy == 0)
                {
                    return None;
                }
                let center = [ramp.x as f32, -(ramp.z as f32)];
                let extent = [ramp.radx as f32, ramp.radz as f32];
                let (enter, exit) = horizontal_interval(
                    [car.position[0], car.position[2]],
                    direction,
                    center,
                    extent,
                    length,
                )?;
                if enter > exit || exit <= 0.0 || exit >= wall.distance {
                    return None;
                }
                let point = [
                    (car.position[0] + direction[0] * exit)
                        .clamp(center[0] - extent[0], center[0] + extent[0]),
                    car.position[1],
                    (car.position[2] + direction[1] * exit)
                        .clamp(center[1] - extent[1], center[1] + extent[1]),
                ];
                let entry = [
                    (car.position[0] + direction[0] * enter)
                        .clamp(center[0] - extent[0], center[0] + extent[0]),
                    car.position[1],
                    (car.position[2] + direction[1] * enter)
                        .clamp(center[1] - extent[1], center[1] + extent[1]),
                ];
                let entrance = sample(track, SurfaceKind::Tracker(index), entry)?;
                // A projected launch is useless if the car cannot mount its
                // ramp. Restrict entrances to the current support level within
                // the car's own ground-clearance geometry.
                if (entrance.position[1] - (car.position[1] - car.wheel_offset)).abs()
                    > car.wheel_offset
                {
                    return None;
                }
                let launch = sample(track, SurfaceKind::Tracker(index), point)?;
                let grade = -(launch.normal[0] * direction[0] + launch.normal[2] * direction[1])
                    / launch.normal[1];
                if grade <= 0.0 {
                    return None;
                }
                let planar = car.speed.min(car.max_speed()) / libm::sqrtf(1.0 + grade * grade);
                let velocity = [direction[0] * planar, grade * planar, direction[1] * planar];
                let position = [point[0], launch.position[1] + car.wheel_offset, point[2]];
                let entry_body = [entry[0], entrance.position[1] + car.wheel_offset, entry[2]];
                if wall_clearance(track, car.position, entry_body, car.radius).is_some()
                    || wall_clearance(track, entry_body, position, car.radius).is_some()
                {
                    return None;
                }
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

fn horizontal_interval(
    origin: [f32; 2],
    direction: [f32; 2],
    center: [f32; 2],
    extent: [f32; 2],
    length: f32,
) -> Option<(f32, f32)> {
    let (mut enter, mut exit) = (0.0_f32, length);
    for axis in 0..2 {
        let relative = origin[axis] - center[axis];
        if direction[axis].abs() <= f32::EPSILON {
            if relative.abs() > extent[axis] {
                return None;
            }
        } else {
            let a = (-extent[axis] - relative) / direction[axis];
            let b = (extent[axis] - relative) / direction[axis];
            enter = enter.max(a.min(b));
            exit = exit.min(a.max(b));
        }
    }
    (enter <= exit).then_some((enter, exit))
}
