//! Direct chassis translation in Mad.drive, in source branch order. This local
//! estimate assumes a fixed pose; angular evolution remains solver-owned.
//! <https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L409>
use super::Observation;
use crate::input::Input;

/// Closest predicted body-center approach to a point in canonical coordinates.
/// This is a short fixed-pose ballistic estimate, not a collision-free path.
#[derive(Clone, Copy, Debug)]
pub struct FlightApproach {
    pub position: [f32; 3],
    pub seconds: f32,
    pub distance: f32,
}

pub(super) fn approach(
    car: &Observation,
    target: [f32; 3],
    input: Input,
    hold_seconds: f32,
    horizon_seconds: f32,
) -> Option<FlightApproach> {
    if !hold_seconds.is_finite()
        || !horizon_seconds.is_finite()
        || horizon_seconds <= 0.0
        || target.iter().any(|v| !v.is_finite())
    {
        return None;
    }
    let horizon = horizon_seconds.min(8.0);
    let shift = translation(car, input);
    let point = |seconds: f32| {
        let updates = seconds * crate::race::LEGACY_UPDATES_PER_SECOND;
        let held = seconds.min(hold_seconds.max(0.0)) * crate::race::LEGACY_UPDATES_PER_SECOND;
        std::array::from_fn(|axis| {
            car.position[axis] + car.velocity[axis] * updates + shift[axis] * held
                - if axis == 1 {
                    3.5 * updates * updates
                } else {
                    0.0
                }
        })
    };
    let mut best = (0.0, f32::INFINITY);
    let (mut start, mut end, mut samples) = (0.0, horizon, 32);
    // Search both sides of the ballistic arc, then refine the best interval.
    // Work is bounded independently of simulation Hz and the target's distance.
    for _ in 0..3 {
        let step = (end - start) / samples as f32;
        for sample in 0..=samples {
            let seconds = start + sample as f32 * step;
            let position: [f32; 3] = point(seconds);
            let distance = position
                .iter()
                .zip(target)
                .map(|(a, b)| (a - b) * (a - b))
                .sum();
            if distance < best.1 {
                best = (seconds, distance);
            }
        }
        start = (best.0 - step).max(0.0);
        end = (best.0 + step).min(horizon);
        samples = 8;
    }
    Some(FlightApproach {
        position: point(best.0),
        seconds: best.0,
        distance: libm::sqrtf(best.1),
    })
}

pub(super) fn translation(car: &Observation, input: Input) -> [f32; 3] {
    if !input.pressed(Input::HANDBRAKE) {
        return [0.; 3];
    }
    let inverted = |angle: f32| ((angle + 180.0).rem_euclid(360.0) - 180.0).abs() > 90.0;
    let pitch_sign = if inverted(car.attitude[1]) { -1.0 } else { 1.0 };
    let roll_sign = if inverted(car.attitude[0]) { -1.0 } else { 1.0 };
    let yaw = (car.pose.yaw - if pitch_sign < 0.0 { 180.0 } else { 0.0 }).to_radians();
    let strength = car.handling.airc as f32;
    let mut shift = [0.; 3];
    if input.pressed(Input::UP) {
        shift[0] = -strength * libm::sinf(yaw) * roll_sign;
        shift[2] = -strength * libm::cosf(yaw) * roll_sign;
    }
    if input.pressed(Input::DOWN) {
        shift[1] = strength;
    }
    // Left/right replace the horizontal shift; they do not add to Up's boost.
    for (button, direction) in [(Input::LEFT, -1.0), (Input::RIGHT, 1.0)] {
        if input.pressed(button) {
            shift[0] = strength * libm::cosf(yaw) * pitch_sign * direction;
            shift[2] = -strength * libm::sinf(yaw) * pitch_sign * direction;
        }
    }
    shift
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{definition::RaceDefinition, race::Simulation, roster::PlayerCount};

    #[test]
    fn translation_estimates_match_real_combined_inputs_in_both_heading_frames() {
        for hz in [21, 120] {
            let definition = RaceDefinition::practice(PlayerCount::new(1).unwrap())
                .with_tick_hz(hz)
                .unwrap();
            for yaw in [0.0, 90.0] {
                for (roll, pitch) in [(0.0, 0.0), (180.0, 180.0)] {
                    let mut sim = Simulation::from_definition(&definition);
                    let mut launch = sim.snapshot();
                    let car = &mut launch.cars[0];
                    car.body.x = 0.0;
                    car.body.y = -8000.0;
                    car.body.z = 0.0;
                    car.body.xz = yaw;
                    car.body.xy = -roll;
                    car.body.zy = pitch;
                    car.physics.pxy = -roll;
                    car.physics.pzy = pitch;
                    car.physics.mtouch = false;
                    car.physics.wtouch = false;
                    car.physics.gtouch = false;
                    sim.restore(&launch);
                    sim.step([Input::from_bits(Input::HANDBRAKE).unwrap()]);
                    let observation = sim.ai_observations()[0].clone();
                    let baseline = sim.snapshot().cars[0].body.world_pose().position;
                    for lateral in [0, Input::LEFT, Input::RIGHT] {
                        let input =
                            Input::from_bits(Input::HANDBRAKE | Input::UP | Input::DOWN | lateral)
                                .unwrap();
                        sim.restore(&launch);
                        sim.step([input]);
                        let actual = sim.snapshot().cars[0].body.world_pose().position;
                        let shift = translation(&observation, input);
                        for axis in 0..3 {
                            let expected =
                                shift[axis] * crate::race::LEGACY_UPDATES_PER_SECOND / hz as f32;
                            assert!(
                                (actual[axis] - baseline[axis] - expected).abs() <= 2.0,
                                "{hz} Hz yaw={yaw} pose=({roll},{pitch}) input={input:?} axis={axis}: actual={} expected={expected}",
                                actual[axis] - baseline[axis]
                            );
                        }
                    }
                }
            }
        }
    }
}
