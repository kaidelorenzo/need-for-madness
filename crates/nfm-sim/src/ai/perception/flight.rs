//! Direct chassis translation in Mad.drive, in source branch order. This local
//! estimate assumes a fixed pose; angular evolution remains solver-owned.
//! <https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L409>
mod path;
use super::Observation;
use crate::input::Input;
pub(super) use path::Trajectory;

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
    let trajectory = Trajectory::new(car.position, car.velocity, shift, hold_seconds);
    let point = |seconds| trajectory.at(seconds);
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
    fn translation_estimates_match_real_inputs_in_both_heading_frames() {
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
                    for buttons in [
                        Input::UP,
                        Input::DOWN,
                        Input::UP | Input::DOWN,
                        Input::UP | Input::DOWN | Input::LEFT,
                        Input::UP | Input::DOWN | Input::RIGHT,
                    ] {
                        let input = Input::from_bits(Input::HANDBRAKE | buttons).unwrap();
                        sim.restore(&launch);
                        sim.step([input]);
                        let snapshot = sim.snapshot();
                        let actual = snapshot.cars[0].body.world_pose().position;
                        let shift = translation(&observation, input);
                        if buttons == Input::UP || buttons == Input::DOWN {
                            // A single pitch input changes the anchor-to-body
                            // offset too. Verify actual movement and rotation,
                            // rather than treating the fixed-pose forecast as exact.
                            let axis = if buttons == Input::DOWN {
                                1
                            } else if shift[0].abs() > shift[2].abs() {
                                0
                            } else {
                                2
                            };
                            assert!(
                                (actual[axis] - baseline[axis]) * shift[axis] > 0.0,
                                "{hz} Hz {input:?} did not translate in its intended direction"
                            );
                            assert!((snapshot.cars[0].physics.pzy - pitch).abs() > 0.0);
                            continue;
                        }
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
