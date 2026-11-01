//! Small, car-specific movement estimates shared by planning and control.
//! Predictions guide normal inputs; they never alter physics or grant abilities.
use super::config::Maneuver;
use super::{Observation, heading_error};
use crate::input::Input;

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
}

pub(super) fn maneuver(
    car: &Observation,
    hz: u32,
    maneuver: Maneuver,
    degrees: f32,
    budget_ms: u16,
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
        if returning && (target - angle).abs() < 15.0 && rate.abs() < 3.0 {
            return Some(ManeuverEstimate {
                seconds: f64::from(tick) / f64::from(hz),
                input_seconds: f64::from(net * sign) / f64::from(hz),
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
    let error = heading_error(car.pose, target);
    if error > i32::from(deadzone) {
        Input::LEFT
    } else if error < -i32::from(deadzone) {
        Input::RIGHT
    } else {
        0
    }
}

/// Follow a finite approach segment with a speed-dependent lookahead. This
/// preserves its arrival direction instead of orbiting a point while trying
/// to satisfy position and heading simultaneously. The caller owns clearance.
pub(super) fn segment_target(car: &Observation, start: [i32; 2], end: [i32; 2]) -> [i32; 2] {
    let d = [f64::from(end[0] - start[0]), f64::from(end[1] - start[1])];
    let length = libm::sqrt(d[0] * d[0] + d[1] * d[1]);
    if length < 1.0 {
        return end;
    }
    let along = ((f64::from(car.position[0]) - f64::from(start[0])) * d[0]
        + (f64::from(car.position[2]) - f64::from(start[1])) * d[1])
        / length;
    let target = (along + preview_distance(car)).clamp(0.0, length);
    [
        (f64::from(start[0]) + d[0] * target / length) as i32,
        (f64::from(start[1]) + d[1] * target / length) as i32,
    ]
}

pub(super) fn preview_distance(car: &Observation) -> f64 {
    let speed = f64::from(car.velocity[0].hypot(car.velocity[2]));
    // Path-following policy, not an ideal turning radius. Chassis velocity is
    // stored per authored update; convert it to a 400 ms preview horizon.
    (speed * f64::from(crate::race::LEGACY_UPDATES_PER_SECOND) * 0.4)
        .max(f64::from(car.radius) * 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::race::{Simulation, Track};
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
