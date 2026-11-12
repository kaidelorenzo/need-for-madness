//! Direct chassis translation in Mad.drive, in source branch order. This local
//! estimate assumes a fixed pose; angular evolution remains solver-owned.
//! <https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L409>
mod path;
use super::Observation;
use crate::input::Input;
pub(in crate::ai) use path::Trajectory;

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
    Some(closest(&trajectory, 0.0, horizon, |position| {
        (
            false,
            position
                .iter()
                .zip(target)
                .map(|(a, b)| (a - b) * (a - b))
                .sum(),
        )
    }))
}

/// Intercept the actual thin ring envelope, rather than a sphere expanded by
/// vehicle radius. Restrict the search to its horizontal slab first.
pub(super) fn repair_approach(
    car: &Observation,
    station: &crate::stage::RepairStation,
    input: Input,
    hold: f32,
    horizon: f32,
) -> Option<FlightApproach> {
    if !hold.is_finite() || !horizon.is_finite() || horizon <= 0.0 {
        return None;
    }
    let horizon = horizon.min(8.0);
    let target = crate::world::position(station.position).map(|v| v as f32);
    let axis = if station.rotated { 0 } else { 2 };
    let radial = 2 - axis;
    let shift = translation(car, input);
    let trajectory = Trajectory::new(car.position, car.velocity, shift, hold);
    let split = hold.clamp(0.0, horizon);
    [(0.0, split, shift[axis]), (split, horizon, 0.0)]
        .into_iter()
        .filter_map(|(start, end, translation)| {
            if end <= start {
                return None;
            }
            let speed = (car.velocity[axis] + translation) * crate::race::LEGACY_UPDATES_PER_SECOND;
            let offset = trajectory.at(start)[axis] - target[axis];
            let (enter, exit) = if speed.abs() <= f32::EPSILON {
                if offset.abs() >= 200.0 {
                    return None;
                }
                (start, end)
            } else {
                let a = start + (-200.0 - offset) / speed;
                let b = start + (200.0 - offset) / speed;
                (start.max(a.min(b)), end.min(a.max(b)))
            };
            if enter > exit {
                return None;
            }
            let mut hit = closest(&trajectory, enter, exit, |p| {
                let outside = !crate::rules::inside_repair_at([p[0], 250.0 - p[1], -p[2]], station);
                (
                    outside,
                    (p[radial] - target[radial]).powi(2) + (p[1] - target[1]).powi(2),
                )
            });
            hit.distance = libm::sqrtf(
                hit.position
                    .iter()
                    .zip(target)
                    .map(|(a, b)| (a - b) * (a - b))
                    .sum(),
            );
            crate::rules::inside_repair_at(
                [hit.position[0], 250.0 - hit.position[1], -hit.position[2]],
                station,
            )
            .then_some(hit)
        })
        .min_by(|a, b| a.seconds.total_cmp(&b.seconds))
}

fn closest(
    trajectory: &Trajectory,
    start: f32,
    end: f32,
    score: impl Fn([f32; 3]) -> (bool, f32),
) -> FlightApproach {
    let mut best = (start, (true, f32::INFINITY));
    let (mut from, mut to, mut samples) = (start, end, 32);
    // Search both sides of the ballistic arc, then refine the best interval.
    // Work is bounded independently of simulation Hz and target distance.
    for _ in 0..3 {
        let step = (to - from) / samples as f32;
        for sample in 0..=samples {
            let seconds = from + sample as f32 * step;
            let value = score(trajectory.at(seconds));
            if value < best.1 {
                best = (seconds, value);
            }
        }
        from = (best.0 - step).max(start);
        to = (best.0 + step).min(end);
        samples = 8;
    }
    FlightApproach {
        position: trajectory.at(best.0),
        seconds: best.0,
        distance: libm::sqrtf(best.1.1),
    }
}

pub(in crate::ai) fn translation(car: &Observation, input: Input) -> [f32; 3] {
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
    fn repair_search_uses_the_ring_slab_instead_of_only_the_closest_center_point() {
        use crate::{definition::RaceDefinition, race::Simulation, roster::PlayerCount};
        let mut sim =
            Simulation::from_definition(&RaceDefinition::practice(PlayerCount::new(1).unwrap()));
        sim.step([Input::NEUTRAL]);
        let mut car = sim.ai_observations()[0].clone();
        car.position = [-550.0, 1000.0, 0.0];
        car.velocity = [100.0, 0.0, 100.0];
        let station = crate::stage::RepairStation {
            position: [0, -750, -1000],
            rotated: false,
            special: false,
        };
        let nearest = approach(&car, [0., 1000., 1000.], Input::NEUTRAL, 0., 1.5).unwrap();
        assert!(!crate::rules::inside_repair_at(
            [
                nearest.position[0],
                250. - nearest.position[1],
                -nearest.position[2]
            ],
            &station
        ));
        let hit = repair_approach(&car, &station, Input::NEUTRAL, 0., 1.5).unwrap();
        assert!(crate::rules::inside_repair_at(
            [hit.position[0], 250. - hit.position[1], -hit.position[2]],
            &station
        ));
    }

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
