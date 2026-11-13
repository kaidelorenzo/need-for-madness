//! Small, car-specific movement estimates shared by planning and control.
//! Predictions guide normal inputs; they never alter physics or grant abilities.
use super::config::Maneuver;
use super::{Observation, heading_error};
use crate::input::Input;

pub(super) const MANEUVER_ANGLE_TOLERANCE: f32 = 15.0;

pub(super) fn stopping_rotation(rate: f32, deceleration: f32) -> f32 {
    rate * rate.abs() / (2.0 * deceleration)
}

pub(super) fn air_acceleration(car: &Observation, maneuver: Maneuver) -> f32 {
    car.handling.airs * if maneuver.roll() { 2.0 } else { 0.5 }
}

/// One-axis feedback rollout, including both stored opposing actuator channels.
/// Ground contacts and coupled attitude/terrain evolution remain outside this
/// bounded estimate; landing time and a separate safety margin constrain it.
pub(super) struct ManeuverEstimate {
    pub seconds: f64,
    pub input_seconds: f64,
    pub degrees: f32,
}

pub(super) fn maneuver(
    car: &Observation,
    hz: u32,
    maneuver: Maneuver,
    degrees: f32,
    budget_ms: u16,
) -> Option<ManeuverEstimate> {
    estimate_maneuver(car, hz, maneuver, degrees, budget_ms, false)
}

/// Time to earn a useful rotation, without assuming there is time for a full loop.
/// The live landing controller owns the return, including contact recovery.
pub(super) fn stunt_opportunity(
    car: &Observation,
    hz: u32,
    maneuver: Maneuver,
    budget_ms: u16,
) -> Option<ManeuverEstimate> {
    estimate_maneuver(
        car,
        hz,
        maneuver,
        if maneuver.tabletop() { 135.0 } else { 90.0 },
        budget_ms,
        true,
    )
}
fn estimate_maneuver(
    car: &Observation,
    hz: u32,
    maneuver: Maneuver,
    degrees: f32,
    budget_ms: u16,
    opportunity: bool,
) -> Option<ManeuverEstimate> {
    let pitch = !maneuver.roll();
    let sign = maneuver.direction() as f32;
    let mut channels = if pitch {
        [car.air_control[3], car.air_control[2]]
    } else {
        [car.air_control[0], car.air_control[1]]
    };
    let projection = if pitch {
        libm::cosf(car.attitude[0].to_radians())
    } else {
        1.0
    };
    if projection.abs() < 0.5 {
        return None;
    }
    let h = crate::race::LEGACY_UPDATES_PER_SECOND / hz as f32;
    let acceleration = air_acceleration(car, maneuver);
    let mut angle = 0.0;
    let mut net = 0.0;
    let mut target = degrees * sign;
    let mut returning = !maneuver.tabletop();
    for tick in 0..super::ticks(budget_ms, hz) {
        let rate = (channels[0] - channels[1]) * projection;
        if !returning && angle * sign > 135.0 {
            returning = true;
            target = 0.0;
        }
        if (opportunity && angle * sign > degrees)
            || (!opportunity
                && returning
                && (target - angle).abs() < MANEUVER_ANGLE_TOLERANCE
                && rate.abs() < 3.0)
        {
            return Some(ManeuverEstimate {
                seconds: f64::from(tick) / f64::from(hz),
                input_seconds: f64::from(net * sign) / f64::from(hz),
                degrees: angle,
            });
        }
        let error = if returning {
            target - angle - stopping_rotation(rate, acceleration)
        } else {
            sign * 360.0
        };
        let positive = error * projection > 0.0;
        net += if positive { 1.0 } else { -1.0 };
        let onset = if pitch {
            (10.0 + (-car.velocity[1] + 7.0 * tick as f32 * h + 50.0) / 20.0).clamp(5.0, 10.0)
                * car.handling.airs
        } else {
            5.0
        };
        for (index, channel) in channels.iter_mut().enumerate() {
            if (index == 0) == positive {
                if *channel == 0.0 {
                    *channel = onset;
                }
                if *channel < 20.0 {
                    *channel = (*channel + acceleration * h).min(20.0);
                }
            } else {
                let floor = if pitch { -2.0 } else { 0.0 };
                if *channel != 0.0 && *channel > floor {
                    *channel = (*channel - acceleration * h).max(floor);
                }
            }
        }
        angle += (channels[0] - channels[1]) * projection * h;
    }
    None
}

/// Normal arcade steering. The planner owns the path; do not replace the
/// solver's slip/grip dynamics with an ideal bicycle turning-circle model.
pub(super) fn steer(car: &Observation, target: [i32; 2], deadzone: u16) -> u8 {
    // The source solver reverses yaw response when driving speed is negative.
    // This also occurs after a backwards landing, before throttle stops it.
    let error = heading_error(car.pose, target) * if car.speed < 0.0 { -1 } else { 1 };
    // Releasing the wheel does not instantly remove yaw: Mad.drive recenters
    // wxz over subsequent updates. Integrate that remaining wheel angle using
    // the source release rate and speed-dependent yaw denominator.
    let release = if car.speed.abs() < 10.0 {
        1.0
    } else {
        (car.handling.turn * 2) as f32
    };
    if release > 0.0 {
        let coast =
            stopping_rotation(car.steering, release) / steering_denominator(car.speed).abs();
        if error as f32 * coast > 0.0 && coast.abs() >= error.unsigned_abs() as f32 {
            return 0;
        }
    }
    if error > i32::from(deadzone) {
        Input::LEFT
    } else if error < -i32::from(deadzone) {
        Input::RIGHT
    } else {
        0
    }
}

/// Mad.drive's wheel-angle to yaw-rate conversion, in authored update units.
pub(super) fn steering_denominator(speed: f32) -> f32 {
    ((3600.0 / speed.powi(2)) as i32 as f32).max(5.0) * if speed < 0.0 { -1.0 } else { 1.0 }
}

/// Shared feedback controller for actual driving and proposed approaches.
pub(super) fn drive(
    car: &Observation,
    target: [i32; 2],
    speed: f32,
    deadzone: u16,
    handbrake: bool,
) -> Input {
    let throttle = if car.speed > speed + 3.0 {
        Input::DOWN
    } else {
        Input::UP
    };
    super::input(
        throttle | steer(car, target, deadzone) | if handbrake { Input::HANDBRAKE } else { 0 },
    )
}

pub(super) fn preview_distance(car: &Observation) -> f64 {
    let speed = f64::from(car.velocity[0].hypot(car.velocity[2]));
    // Path-following policy, not an ideal turning radius. Chassis velocity is
    // stored per authored update; convert it to a 400 ms preview horizon.
    (speed * f64::from(crate::race::LEGACY_UPDATES_PER_SECOND) * 0.4)
        .max(f64::from(car.radius) * 2.0)
}

/// Source wheel-angle onset plus the time to change chassis heading.
pub(super) fn turn_seconds(car: &Observation, degrees: f64) -> f64 {
    if degrees <= f64::EPSILON || car.handling.turn <= 0 {
        return 0.0;
    }
    let clock = f64::from(crate::race::LEGACY_UPDATES_PER_SECOND);
    let onset = 36.0 / (f64::from(car.handling.turn) * clock);
    let denominator = steering_denominator(car.powered_speed().max(car.speed.abs())).abs();
    degrees * f64::from(denominator) / (36.0 * clock) + onset * 0.5
}

/// Full-grip lower bound on matching the outgoing horizontal velocity.
/// Mad.drive clips each component separately, so use the largest component
/// correction rather than an invented isotropic cornering acceleration.
pub(super) fn tyre_alignment_seconds(car: &Observation, outgoing: [f64; 2], surface: f32) -> f64 {
    let grip = (car.handling.grip * surface).max(car.handling.minimum_grip);
    if grip <= 0.0 {
        return 0.0;
    }
    let speed = f64::from(car.speed.abs());
    let correction = [car.velocity[0], car.velocity[2]]
        .into_iter()
        .zip(outgoing)
        .map(|(v, d)| (d * speed - f64::from(v)).abs())
        .fold(0.0_f64, f64::max);
    correction / (f64::from(grip) * f64::from(crate::race::LEGACY_UPDATES_PER_SECOND))
}

/// Ground staging estimate before a required launch direction. Turning the
/// chassis does not immediately align tyre velocity, so reserve both responses.
pub(super) fn alignment_distance(car: &Observation, direction: [f32; 2], surface: f32) -> f32 {
    let yaw = libm::atan2(-f64::from(direction[0]), -f64::from(direction[1])).to_degrees();
    let angle = (yaw - f64::from(car.pose.yaw) + 180.0).rem_euclid(360.0) - 180.0;
    let seconds = turn_seconds(car, angle.abs())
        + tyre_alignment_seconds(car, direction.map(f64::from), surface);
    let travel = car.speed.abs().max(car.velocity[0].hypot(car.velocity[2]));
    (f64::from(travel) * f64::from(crate::race::LEGACY_UPDATES_PER_SECOND) * seconds) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::race::{Simulation, Track};
    #[test]
    fn grip_alignment_estimate_matches_real_lateral_settling() {
        for hz in [21, 120] {
            let def = crate::definition::RaceDefinition::new(
                Track {
                    trackers: vec![crate::legacy_physics::Tracker {
                        source_object: None,
                        x: 0,
                        y: 250,
                        z: 0,
                        radx: 100_000,
                        rady: 0,
                        radz: 100_000,
                        xy: 0,
                        zy: 0,
                        skid: 0,
                        damage: 1,
                        notwall: true,
                    }],
                    ..Track::default()
                },
                vec![crate::car::CarDefinition::tornado()],
                0,
            )
            .unwrap()
            .with_tick_hz(hz)
            .unwrap();
            let mut sim = Simulation::from_definition(&def);
            sim.step([Input::NEUTRAL]);
            let mut observed = sim.ai_observations()[0].clone();
            observed.speed = 200.0;
            observed.velocity = [100.0, 0.0, -200.0];
            let expected = tyre_alignment_seconds(&observed, [0.0, -1.0], 1.0);
            let mut seed = sim.snapshot();
            let c = &mut seed.cars[0];
            c.body.y = 250.0 - c.body.geometry.grat as f32;
            c.body.xy = 0.0;
            c.body.zy = 0.0;
            c.physics.pxy = 0.0;
            c.physics.pzy = 0.0;
            c.physics.scy.fill(0.0);
            c.body.xz = 0.0;
            c.body.wxz = 0.0;
            c.physics.speed = 200.0;
            c.physics.scx.fill(100.0);
            c.physics.scz.fill(200.0);
            c.physics.txz = 0.0;
            c.physics.power = 98.0;
            c.physics.mtouch = true;
            c.physics.wtouch = true;
            sim.restore(&seed);
            let mut settled = None;
            for tick in 1..=hz {
                sim.step([super::super::input(Input::UP)]);
                if sim.snapshot().cars[0]
                    .physics
                    .scx
                    .iter()
                    .all(|v| v.abs() < 0.001)
                {
                    settled = Some(f64::from(tick) / f64::from(hz));
                    break;
                }
            }
            let actual = settled.expect("sideways grip correction");
            assert!(
                actual >= expected - 0.001 && actual - expected <= 1.0 / f64::from(hz) + 0.001,
                "{hz} Hz: expected {expected}, actual {actual}"
            );
        }
    }
    #[test]
    fn pending_wheel_angle_releases_instead_of_requesting_more_turn() {
        let mut sim = Simulation::default();
        sim.step([Input::NEUTRAL; 2]);
        let mut car = sim.ai_observations()[0].clone();
        car.speed = 200.0;
        car.pose.yaw = 0.0;
        car.pose.position = [0.0; 3];
        car.steering = 36.0;
        car.handling.turn = 4;
        let target = [-1740, -9848]; // Ten degrees to the left.
        assert_eq!(
            steer(&car, target, 3),
            0,
            "stored steering already carries the turn past this heading"
        );
        car.steering = 0.0;
        assert_eq!(steer(&car, target, 3), Input::LEFT);
        car.steering = -36.0;
        assert_eq!(
            steer(&car, target, 3),
            Input::LEFT,
            "opposing wheel angle must not suppress the new turn"
        );
    }

    #[test]
    fn roll_budget_matches_real_feedback_across_handling_and_rates() {
        use crate::{car::CarDefinition, definition::RaceDefinition};
        for airs in [0.3, 1.0, 1.8] {
            let mut spec = crate::legacy_physics::TORNADO;
            spec.airs = airs;
            let car = std::sync::Arc::new(
                CarDefinition::from_rad(
                    include_str!("../../../../assets/models/2000tornados.rad"),
                    spec,
                )
                .unwrap(),
            );
            let definition = RaceDefinition::new(Track::default(), vec![car], 0).unwrap();
            for hz in [21, 120, 240] {
                let definition = definition.clone().with_tick_hz(hz).unwrap();
                let mut sim = Simulation::from_definition(&definition);
                let mut initial = sim.snapshot();
                initial.cars[0].body.y = -100_000.0;
                initial.cars[0].physics.wtouch = false;
                initial.cars[0].physics.mtouch = false;
                sim.restore(&initial);
                sim.step([Input::NEUTRAL]);
                let estimate = maneuver(
                    &sim.ai_observations()[0],
                    hz,
                    Maneuver::RollLeft,
                    360.0,
                    3000,
                )
                .expect("feasible roll");
                let mut actual = None;
                for tick in 0..hz * 3 {
                    let state = sim.snapshot();
                    let car = &state.cars[0];
                    let angle = -car.physics.pxy;
                    let rate = car.physics.lcomp - car.physics.rcomp;
                    if (360.0 - angle).abs() < 15.0 && rate.abs() < 3.0 {
                        actual = Some(f64::from(tick) / f64::from(hz));
                        break;
                    }
                    let error = 360.0 - angle - stopping_rotation(rate, 2.0 * airs);
                    sim.step([Input::from_bits(
                        Input::HANDBRAKE
                            | if error > 0.0 {
                                Input::LEFT
                            } else {
                                Input::RIGHT
                            },
                    )
                    .unwrap()]);
                }
                let actual = actual.expect("real feedback completed roll");
                assert!(
                    (actual - estimate.seconds).abs() < 1.0 / f64::from(hz),
                    "airs={airs} hz={hz} predicted={} actual={actual}",
                    estimate.seconds
                );
            }
        }
    }
}

#[cfg(test)]
mod reverse_tests {
    use super::*;
    use crate::{
        ai::heading_error,
        car::CarDefinition,
        definition::RaceDefinition,
        race::{PlayerId, Simulation, Track},
    };

    #[test]
    fn feedback_steers_toward_the_target_while_braking_a_reverse_landing() {
        for hz in [21, 120] {
            for half_turn in [false, true] {
                for side in [-1.0, 1.0] {
                    let def = RaceDefinition::new(
                        Track {
                            trackers: vec![],
                            ..Default::default()
                        },
                        vec![CarDefinition::tornado()],
                        0,
                    )
                    .unwrap()
                    .with_tick_hz(hz)
                    .unwrap();
                    let mut sim = Simulation::from_definition(&def);
                    sim.step([Input::NEUTRAL]);
                    let mut state = sim.snapshot();
                    let car = &mut state.cars[0];
                    car.body.x = 0.0;
                    car.body.z = 0.0;
                    car.body.xz = 0.0;
                    car.physics.speed = -180.0;
                    car.physics.scx.fill(0.0);
                    car.physics.scz.fill(if half_turn { 180.0 } else { -180.0 });
                    car.physics.mtouch = true;
                    car.physics.wtouch = true;
                    car.physics.gtouch = true;
                    if half_turn {
                        car.body.xy = 180.0;
                        car.body.zy = 180.0;
                        car.physics.pxy = 180.0;
                        car.physics.pzy = 180.0;
                    }
                    sim.restore(&state);
                    let observe = |sim: &Simulation| {
                        sim.ai_observations()[0].with_motion(&sim.forecast(PlayerId(0)).unwrap())
                    };
                    let target = [
                        (side * 3000.0) as i32,
                        if half_turn { 10000 } else { -10000 },
                    ];
                    let initial = heading_error(observe(&sim).pose, target).unsigned_abs();
                    for _ in 0..crate::ai::ticks(250, hz) {
                        let current = observe(&sim);
                        let control = drive(&current, target, 300.0, 3, false);
                        sim.step([control]);
                    }
                    let current = observe(&sim);
                    assert!(
                        current.speed < 0.0,
                        "isolate steering while still reversing"
                    );
                    let after = heading_error(current.pose, target).unsigned_abs();
                    assert!(
                        after < initial,
                        "{hz} Hz half_turn={half_turn} side={side}: heading error {initial}->{after}"
                    );
                }
            }
        }
    }
}
