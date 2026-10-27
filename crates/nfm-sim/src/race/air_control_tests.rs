//! Actual free-flight controls: release must not create an unintended turn.
use super::*;
use crate::definition::RaceDefinition;

const RATES: [u32; 7] = [20, 21, 59, 60, 120, 144, 240];

fn airborne(hz: u32, experimental: bool, loop_state: i32, controls: [f32; 4]) -> Simulation {
    let definition = RaceDefinition::practice(PlayerCount::new(1).unwrap())
        .with_tick_hz(hz)
        .unwrap()
        .with_experimental_scaling(experimental);
    let mut sim = Simulation::from_definition(&definition);
    let entity = sim.entities[0];
    sim.world.get_mut::<VehicleBody>(entity).unwrap().y = -1_000_000.0;
    let mut physics = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
    physics.mtouch = false;
    physics.wtouch = false;
    physics.loop_state = loop_state;
    [physics.ucomp, physics.dcomp, physics.lcomp, physics.rcomp] = controls;
    sim
}

fn rotation_rate(sim: &mut Simulation, hz: u32, pitch: bool) -> f32 {
    let before = sim.snapshot();
    sim.step([Input::NEUTRAL]);
    let after = sim.snapshot();
    let a = &before.cars[0].physics;
    let b = &after.cars[0].physics;
    assert!(!b.wtouch && !b.mtouch, "fixture must remain airborne");
    let change = if pitch { b.pzy - a.pzy } else { b.pxy - a.pxy };
    change / (LEGACY_UPDATES_PER_SECOND / hz as f32)
}

#[test]
fn down_release_uses_its_own_momentum_after_up_has_settled() {
    for hz in RATES {
        for experimental in [false, true] {
            let mut sim = airborne(hz, experimental, 2, [-2.0, 4.0, 0.0, 0.0]);
            let first = rotation_rate(&mut sim, hz, true);
            for _ in 0..hz {
                sim.step([Input::NEUTRAL]);
            }
            let last = rotation_rate(&mut sim, hz, true);
            let down = sim.snapshot().cars[0].physics.dcomp;
            if experimental {
                assert!(down <= 0.0, "{hz} Hz Down never released: {down}");
                assert!(
                    last.abs() < first.abs() / 2.0,
                    "{hz} Hz pitch did not slow after releasing Down: {first} -> {last}"
                );
            } else {
                assert!(
                    (down - 4.0).abs() < 1e-6,
                    "reproduce the source's stuck control"
                );
                assert!((last - first).abs() < 0.001);
            }
        }
    }
}

#[test]
fn released_down_cannot_accelerate_pitch_in_the_opposite_direction_forever() {
    for hz in RATES {
        for experimental in [false, true] {
            let mut sim = airborne(hz, experimental, 2, [0.0, 0.1, 0.0, 0.0]);
            for _ in 0..hz * 2 {
                sim.step([Input::NEUTRAL]);
            }
            let rate = rotation_rate(&mut sim, hz, true);
            if experimental {
                assert!(
                    rate.abs() <= 2.01,
                    "{hz} Hz released pitch ran away: {rate}"
                );
            } else {
                assert!(
                    rate.abs() > 10.0,
                    "reproduce unbounded source release: {rate}"
                );
            }
        }
    }
}

#[test]
fn release_does_not_leave_roll_or_recovery_rotation_after_crossing_zero() {
    for hz in RATES {
        for (loop_state, control) in [(2, 2), (2, 3), (-1, 0), (-1, 1), (-1, 2), (-1, 3)] {
            for experimental in [false, true] {
                let mut controls = [0.0; 4];
                controls[control] = 0.1;
                let mut sim = airborne(hz, experimental, loop_state, controls);
                for _ in 0..hz {
                    sim.step([Input::NEUTRAL]);
                }
                let rate = rotation_rate(&mut sim, hz, control < 2);
                if experimental {
                    assert!(
                        rate.abs() < 0.001,
                        "{hz} Hz loop={loop_state} control={control}: released car still turns at {rate}"
                    );
                } else {
                    assert!(
                        rate.abs() > 0.01,
                        "fixture must reproduce residual rotation"
                    );
                }
            }
        }
    }
}

#[test]
fn held_controls_reach_their_bound_without_tick_sized_overshoot() {
    for hz in RATES {
        for control in 0..4 {
            let mut controls = [0.0; 4];
            controls[control] = 19.9;
            let mut sim = airborne(hz, true, 2, controls);
            let bits = [Input::UP, Input::DOWN, Input::LEFT, Input::RIGHT][control];
            let input = Input::from_bits(bits).unwrap();
            for _ in 0..hz {
                sim.step([input]);
            }
            let before = sim.snapshot();
            sim.step([input]);
            let after = sim.snapshot();
            let a = &before.cars[0].physics;
            let b = &after.cars[0].physics;
            let value = [b.ucomp, b.dcomp, b.lcomp, b.rcomp][control];
            assert!(
                (value - 20.0).abs() < 1e-6,
                "{hz} Hz control={control} overshot to {value}"
            );
            let angle = if control < 2 {
                b.pzy - a.pzy
            } else {
                b.pxy - a.pxy
            };
            let rate = angle.abs() / (LEGACY_UPDATES_PER_SECOND / hz as f32);
            assert!((rate - 20.0).abs() < 0.01, "actual held rotation: {rate}");
        }
    }
}

#[test]
fn simultaneous_pitch_controls_remain_balanced_through_release() {
    for hz in RATES {
        let mut sim = airborne(hz, true, 2, [0.0; 4]);
        let both = Input::from_bits(Input::UP | Input::DOWN).unwrap();
        for frame in 0..hz * 4 {
            sim.step([if frame < hz { both } else { Input::NEUTRAL }]);
            let snapshot = sim.snapshot();
            let physics = &snapshot.cars[0].physics;
            assert!((physics.ucomp - physics.dcomp).abs() < 1e-6);
            assert!(
                physics.pzy.abs() < 0.001,
                "{hz} Hz combined flight inputs acquired unintended pitch on release"
            );
        }
    }
}

#[test]
fn airborne_control_bounds_and_release_replay_through_rollback() {
    for hz in RATES {
        let controls = [-2.0, 4.0, 0.1, 0.0];
        let mut reference = airborne(hz, true, 2, controls);
        let mut replay = crate::rollback::SyncTest::new(airborne(hz, true, 2, controls)).unwrap();
        let held = Input::from_bits(Input::UP | Input::DOWN | Input::LEFT).unwrap();
        for frame in 0..hz * 4 {
            let input = if frame < hz { held } else { Input::NEUTRAL };
            reference.step([input]);
            replay.step([input]).unwrap();
            assert_eq!(
                reference.snapshot().digest(),
                replay.snapshot().digest(),
                "{hz} Hz air-control rollback diverged at frame {frame}"
            );
        }
        assert!(replay.state.rollbacks > 0);
    }
}
