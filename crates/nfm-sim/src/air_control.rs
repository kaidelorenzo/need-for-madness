//! Read-only aerial input capabilities, shared by players and AI.
//! Mirrors Mad.drive's existing gates; this does not change its state machine.
use crate::{input::Input, legacy_physics::VehicleDynamics};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AerialControl {
    Unavailable,
    ReleaseTrickButton,
    Ready,
    Trick,
    /// Direction buttons that can start/grow recovery rotation now. Recovery
    /// has no trick translation; held directions may need releasing first.
    /// These are input permissions, not a guarantee of net rotation: passive
    /// wheel-compression response can counteract the commanded rotation.
    Recovery {
        allowed: u8,
    },
}

impl AerialControl {
    #[must_use]
    pub fn for_vehicle(physics: &VehicleDynamics, source_body_y: f32) -> Self {
        if physics.wtouch || physics.mtouch || physics.is_destroyed() {
            return Self::Unavailable;
        }
        match physics.loop_state {
            1 | 2 => Self::Trick,
            0 if physics.pushed => Self::ReleaseTrickButton,
            0 => Self::Ready,
            -1 => {
                let mut allowed = 0;
                if source_body_y < 100.0 {
                    for (button, latched) in [
                        (Input::LEFT, physics.pl),
                        (Input::RIGHT, physics.pr),
                        (Input::UP, physics.pu),
                        (Input::DOWN, physics.pd),
                    ] {
                        if !latched {
                            allowed |= button;
                        }
                    }
                }
                Self::Recovery { allowed }
            }
            _ => Self::Unavailable,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        car::CarDefinition,
        definition::RaceDefinition,
        race::{Simulation, Track},
    };
    #[test]
    fn recovery_capabilities_match_release_then_press_in_the_actual_solver() {
        for hz in [21, 120] {
            let definition = RaceDefinition::new(
                Track {
                    trackers: vec![],
                    ..Track::default()
                },
                vec![CarDefinition::tornado()],
                0,
            )
            .unwrap()
            .with_tick_hz(hz)
            .unwrap();
            let mut sim = Simulation::from_definition(&definition);
            let mut initial = sim.snapshot();
            let car = &mut initial.cars[0];
            car.body.y = -1000.0;
            car.physics.loop_state = -1;
            car.physics.mtouch = false;
            car.physics.wtouch = false;
            car.physics.pu = true;
            assert_eq!(
                AerialControl::for_vehicle(&car.physics, 100.0),
                AerialControl::Recovery { allowed: 0 }
            );
            assert_eq!(
                AerialControl::for_vehicle(&car.physics, 99.0),
                AerialControl::Recovery {
                    allowed: Input::LEFT | Input::RIGHT | Input::DOWN
                }
            );
            sim.restore(&initial);
            let up = Input::from_bits(Input::UP).unwrap();
            sim.step([up]);
            assert!(sim.snapshot().cars[0].physics.ucomp.abs() < f32::EPSILON);
            sim.step([Input::NEUTRAL]);
            let state = sim.snapshot();
            assert!(!state.cars[0].physics.pu);
            sim.step([up]);
            assert!(sim.snapshot().cars[0].physics.ucomp > 0.0);
        }
    }
    #[test]
    fn ai_releases_recovery_latches_without_braking_the_drivetrain() {
        use crate::ai::config::{Controller, Profile, Stunts};
        for hz in [21, 120] {
            let profile = Profile {
                goals: vec![],
                controllers: vec![Controller::Stunts(Stunts::default())],
            };
            let definition = RaceDefinition::new(
                Track {
                    trackers: vec![],
                    ..Track::default()
                },
                vec![CarDefinition::tornado(); 2],
                0,
            )
            .unwrap()
            .with_bots(1)
            .unwrap()
            .with_ai_profiles(&[profile])
            .unwrap()
            .with_tick_hz(hz)
            .unwrap();
            let mut sim = Simulation::from_definition(&definition);
            let mut initial = sim.snapshot();
            initial.cars[0].body.x = 100_000.0;
            let car = &mut initial.cars[1];
            car.body.y = -8000.0;
            car.body.xy = 45.0;
            car.physics.pxy = 45.0;
            car.physics.loop_state = -1;
            car.physics.mtouch = false;
            car.physics.wtouch = false;
            car.physics.speed = 200.0;
            car.physics.scz.fill(200.0);
            car.physics.pl = true;
            sim.restore(&initial);
            sim.step([Input::NEUTRAL]);
            let state = sim.snapshot();
            let car = &state.cars[1];
            assert!(!car.physics.pl);
            assert!(car.physics.lcomp.abs() < f32::EPSILON);
            assert!((car.physics.speed - 200.0).abs() < 0.001);
            sim.step([Input::NEUTRAL]);
            let state = sim.snapshot();
            let car = &state.cars[1];
            assert!(car.physics.lcomp > 0.0);
            assert!((car.physics.speed - 200.0).abs() < 0.001);
            assert_eq!(car.physics.loop_state, -1);
        }
    }
}

#[cfg(test)]
mod sustained_recovery_tests {
    use super::*;
    use crate::{
        car::CarDefinition,
        definition::RaceDefinition,
        race::{Simulation, Track},
    };

    #[test]
    fn high_recovery_keeps_rotating_with_an_unlatched_single_direction() {
        for hz in [21, 120] {
            for bank in [0.0, 45.0, 90.0, 180.0] {
                for direction in [Input::UP, Input::DOWN, Input::LEFT, Input::RIGHT] {
                    let definition = RaceDefinition::new(
                        Track {
                            trackers: vec![],
                            ..Track::default()
                        },
                        vec![CarDefinition::tornado()],
                        0,
                    )
                    .unwrap()
                    .with_tick_hz(hz)
                    .unwrap();
                    let mut sim = Simulation::from_definition(&definition);
                    let mut initial = sim.snapshot();
                    let car = &mut initial.cars[0];
                    car.body.y = -10_000.0;
                    car.body.xy = bank;
                    car.physics.pxy = bank;
                    car.physics.loop_state = -1;
                    car.physics.mtouch = false;
                    car.physics.wtouch = false;
                    sim.restore(&initial);
                    let input = Input::from_bits(direction).unwrap();
                    let mut motion = 0.0;
                    for tick in 0..hz {
                        let before = sim.snapshot();
                        sim.step([input]);
                        let after = sim.snapshot();
                        let car = &after.cars[0];
                        assert!(car.body.y < 100.0);
                        assert!(
                            matches!(AerialControl::for_vehicle(&car.physics, car.body.y), AerialControl::Recovery { allowed } if allowed & direction != 0)
                        );
                        if tick >= hz / 2 {
                            let previous = &before.cars[0];
                            motion += (car.physics.pxy - previous.physics.pxy).abs()
                                + (car.physics.pzy - previous.physics.pzy).abs()
                                + (car.body.xz - previous.body.xz).abs();
                        }
                    }
                    assert!(
                        motion > 10.0,
                        "hz={hz} bank={bank} direction={direction} motion={motion}"
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod counterrotation_tests {
    use super::*;
    use crate::{
        car::CarDefinition,
        definition::RaceDefinition,
        race::{Simulation, Track},
    };

    #[test]
    fn permitted_recovery_can_balance_existing_wheel_momentum_without_rotating() {
        for hz in [21, 120] {
            for direction in [Input::LEFT, Input::RIGHT] {
                let definition = RaceDefinition::new(
                    Track {
                        trackers: vec![],
                        ..Track::default()
                    },
                    vec![CarDefinition::tornado()],
                    1,
                )
                .unwrap()
                .with_tick_hz(hz)
                .unwrap();
                let mut sim = Simulation::from_definition(&definition);
                let mut initial = sim.snapshot();
                let car = &mut initial.cars[0];
                car.body.y = -8000.0;
                car.body.xy = 45.0;
                car.physics.pxy = 45.0;
                car.physics.loop_state = -1;
                car.physics.wtouch = false;
                car.physics.mtouch = false;
                car.physics.scy = [-10.0, 10.0, -10.0, 10.0];
                sim.restore(&initial);
                let mut late_motion = 0.0;
                for tick in 0..hz * 2 {
                    let before = sim.snapshot();
                    sim.step([Input::from_bits(direction).unwrap()]);
                    let after = sim.snapshot();
                    let car = &after.cars[0];
                    assert!(car.body.y < 100.0);
                    assert!(
                        matches!(AerialControl::for_vehicle(&car.physics, car.body.y), AerialControl::Recovery {allowed} if allowed & direction != 0)
                    );
                    if tick > hz {
                        late_motion += (car.physics.pxy - before.cars[0].physics.pxy).abs();
                    }
                }
                let state = sim.snapshot();
                let physics = &state.cars[0].physics;
                assert!(
                    physics.lcomp.max(physics.rcomp) >= 19.0,
                    "input was accepted"
                );
                assert!(
                    late_motion < 2.0,
                    "passive wheel response balances the accepted control: {late_motion}"
                );
            }
        }
    }
}
