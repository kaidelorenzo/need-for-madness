//! Authored rough-road landings, independent of Java trajectory matching.
use super::*;
use crate::definition::RaceDefinition;

pub(super) fn road() -> Track {
    let object = crate::catalog::OBJECT_NAMES
        .iter()
        .position(|name| *name == "bumproad")
        .unwrap()
        + 10;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models");
    Track::parse_stage(&format!("set({object},0,0,0)\nchk(40,0,200000,0)"), |id| {
        let source = std::fs::read_to_string(
            root.join(format!("{}.rad", crate::catalog::OBJECT_NAMES[id - 10])),
        )
        .unwrap();
        Ok(Arc::new(
            crate::model::Model::parse_object(&source).unwrap(),
        ))
    })
    .unwrap()
}
fn landing(hz: u32, roll: f32, speed: f32, random_seed: u64) -> Simulation {
    landing_with_rotation(
        hz,
        roll,
        speed,
        random_seed,
        crate::legacy_physics::WheelRotation::Compression,
    )
}
fn landing_with_rotation(
    hz: u32,
    roll: f32,
    speed: f32,
    random_seed: u64,
    rotation: crate::legacy_physics::WheelRotation,
) -> Simulation {
    let definition = RaceDefinition::new(road(), vec![CarDefinition::tornado()], random_seed)
        .unwrap()
        .with_wheel_rotation(rotation)
        .with_experimental_scaling(true)
        .with_tick_hz(hz)
        .unwrap();
    let mut sim = Simulation::from_definition(&definition);
    let entity = sim.entities[0];
    {
        let mut body = sim.world.get_mut::<VehicleBody>(entity).unwrap();
        body.x = 0.0;
        body.z = 0.0;
        body.y = -100.0;
        body.xy = roll;
    }
    {
        let mut physics = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
        physics.pxy = roll;
        physics.speed = speed;
        physics.scz = [speed; 4];
        physics.mtouch = false;
        physics.wtouch = false;
    }
    sim
}
#[test]
#[ignore = "rough landing recovery investigation; prints contact/timer observations"]
fn report_rough_landing_recovery() {
    for rotation in [
        crate::legacy_physics::WheelRotation::Compression,
        crate::legacy_physics::WheelRotation::CompressionWithStretch,
    ] {
        for hz in [21, 120, 240] {
            for roll in [135.0, 180.0] {
                for speed in [0.0, 25.0, 50.0] {
                    for seed in 0..3 {
                        let mut sim = landing_with_rotation(hz, roll, speed, seed, rotation);
                        let mut support = 0;
                        let mut partial = 0;
                        let mut max_clock = 0.0_f32;
                        let mut stable = 0;
                        let mut max_stable = 0;
                        for _ in 0..hz * 6 {
                            sim.step([Input::NEUTRAL]);
                            let s = sim.snapshot();
                            let car = &s.cars[0];
                            support += u32::from(car.physics.wtouch);
                            partial += u32::from(car.physics.wtouch && !car.physics.mtouch);
                            max_clock = max_clock.max(car.integration.capsized_time);
                            let up = crate::legacy_physics::cos(car.physics.pzy)
                                * crate::legacy_physics::cos(car.physics.pxy);
                            stable = if up > 0.5 && car.physics.wtouch {
                                stable + 1
                            } else {
                                0
                            };
                            max_stable = max_stable.max(stable);
                        }
                        let s = sim.snapshot();
                        let car = &s.cars[0];
                        println!(
                            "ROUGH_LAND rotation={rotation:?} hz={hz} roll={roll} speed={speed} seed={seed} stable_s={:.3} support={support} partial={partial} max_clock={max_clock:.3} final_pitch={} final_roll={} y={} z={} vy={:?}",
                            max_stable as f32 / hz as f32,
                            car.physics.pzy,
                            car.physics.pxy,
                            car.body.y,
                            car.body.z,
                            car.physics.scy
                        );
                    }
                }
            }
        }
    }
}

fn check_slow_overturned_landing(hz: u32) {
    check_overturned_landing(hz, 135.0, 50.0, 0);
}
fn check_overturned_landing(hz: u32, roll: f32, speed: f32, random_seed: u64) {
    let mut sim = landing(hz, roll, speed, random_seed);
    let mut stable = 0;
    let mut longest = 0;
    let mut partial = 0;
    let mut clock = 0.0_f32;
    for _ in 0..hz * 6 {
        sim.step([Input::NEUTRAL]);
        let snapshot = sim.snapshot();
        let car = &snapshot.cars[0];
        partial += u32::from(car.physics.wtouch && !car.physics.mtouch);
        clock = clock.max(car.integration.capsized_time);
        let up = crate::legacy_physics::cos(car.physics.pzy)
            * crate::legacy_physics::cos(car.physics.pxy);
        stable = if up > 0.5 && car.physics.wtouch {
            stable + 1
        } else {
            0
        };
        longest = longest.max(stable);
    }
    let snapshot = sim.snapshot();
    let car = &snapshot.cars[0];
    assert!(
        longest >= hz / 2,
        "{hz} Hz inverted landing (roll={roll}, speed={speed}, seed={random_seed}) never regained half a second of supported upright driving; partial_contact_ticks={partial}, maximum_recovery_clock={clock}, final_position={:?}, pitch={}, roll={}",
        car.continuous_world_position(),
        car.physics.pzy,
        car.physics.pxy
    );
}
#[test]
fn rough_road_overturned_landing_recovers_at_21_hz() {
    check_slow_overturned_landing(21);
}
#[test]
fn rough_road_overturned_landing_recovers_at_120_hz() {
    check_slow_overturned_landing(120);
}

#[test]
#[ignore = "per-tick trace around the slow rough-road recovery operation"]
fn trace_rough_road_self_righting() {
    let mut sim = landing(120, 135.0, 50.0, 0);
    let mut previous_clock = 0.0;
    let mut remaining = 0_u32;
    for tick in 0..720 {
        sim.step([Input::NEUTRAL]);
        let snapshot = sim.snapshot();
        let car = &snapshot.cars[0];
        let clock = car.integration.capsized_time;
        if previous_clock > 28.0 && clock == 0.0 {
            remaining = 40;
        }
        if clock > 28.0 || remaining > 0 {
            println!(
                "RIGHT tick={tick} clock={clock:.3} support={}/{} capsized={} pitch={:.3} roll={:.3} speed={:.3} pos={:?} vy={:?} vz={:?}",
                car.physics.wtouch,
                car.physics.mtouch,
                car.physics.capsized,
                car.physics.pzy,
                car.physics.pxy,
                car.physics.speed,
                car.continuous_world_position(),
                car.physics.scy,
                car.physics.scz
            );
        }
        remaining = remaining.saturating_sub(1);
        previous_clock = clock;
    }
}

#[test]
fn tiny_residual_wheel_motion_retains_the_java_minimum_and_replays() {
    for hz in [21, 120, 240] {
        let definition = RaceDefinition::new(Track::default(), vec![CarDefinition::tornado()], 0)
            .unwrap()
            .with_experimental_scaling(true)
            .with_tick_hz(hz)
            .unwrap();
        let mut sim = Simulation::from_definition(&definition);
        let entity = sim.entities[0];
        sim.world.get_mut::<VehicleBody>(entity).unwrap().y = -2_000.0;
        sim.world.get_mut::<VehiclePhysics>(entity).unwrap().scy = [-0.001, 0.001, -0.001, 0.001];
        let mut predicted = Simulation::from_definition(&definition);
        predicted.restore(&sim.snapshot());
        let mut replay = crate::rollback::SyncTest::new(predicted).unwrap();
        for _ in 0..hz.div_ceil(2) {
            sim.step([Input::NEUTRAL]);
            replay.step([Input::NEUTRAL]).unwrap();
            let snapshot = sim.snapshot();
            assert!(
                snapshot == replay.snapshot(),
                "{hz} Hz tiny-motion replay diverged"
            );
            let car = &snapshot.cars[0];
            assert!(!car.physics.wtouch, "fixture reached the ground");
            assert!(car.physics.pxy.is_finite() && car.physics.pzy.is_finite());
        }
        assert!(replay.state.rollbacks > 0 && replay.state.replayed_frames > 0);
    }
}

fn check_rough_landing_launch(roll: f32, speed: f32) {
    let mut sim = landing(240, roll, speed, 0);
    let initial = sim.snapshot();
    // A slow drop with no trick input should not generate a launch more
    // than a model diameter above its original height. This is a gross motion
    // alarm, independent of the original Java trajectory or another tick rate.
    let ceiling = initial.cars[0].body.y - 2.0 * initial.cars[0].body.max_radius as f32;
    for tick in 0..240 * 6 {
        sim.step([Input::NEUTRAL]);
        let snapshot = sim.snapshot();
        let car = &snapshot.cars[0];
        assert!(
            car.body.y >= ceiling,
            "240 Hz inverted landing (roll={roll}, speed={speed}) launched above its drop-height allowance at tick {tick}: y={}, ceiling={ceiling}, pitch={}, roll={}, vy={:?}",
            car.body.y,
            car.physics.pzy,
            car.physics.pxy,
            car.physics.scy
        );
    }
}

#[test]
fn stationary_inverted_rough_landing_does_not_gain_a_large_uncommanded_launch_at_240_hz() {
    check_rough_landing_launch(180.0, 0.0);
}
#[test]
fn slow_oblique_rough_landing_does_not_gain_a_large_uncommanded_launch_at_240_hz() {
    check_rough_landing_launch(135.0, 50.0);
}

#[test]
fn tilted_free_fall_follows_wheel_velocity_without_pose_drift() {
    for hz in [21, 120, 240] {
        let definition = RaceDefinition::new(Track::default(), vec![CarDefinition::tornado()], 0)
            .unwrap()
            .with_experimental_scaling(true)
            .with_tick_hz(hz)
            .unwrap();
        let mut sim = Simulation::from_definition(&definition);
        let entity = sim.entities[0];
        {
            let mut body = sim.world.get_mut::<VehicleBody>(entity).unwrap();
            body.x = 0.0;
            body.z = 0.0;
            body.y = -5_000.0;
            body.xy = 60.0;
            body.zy = -45.0;
        }
        {
            let mut physics = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
            physics.pxy = 60.0;
            physics.pzy = -45.0;
        }
        let mut previous_y = -5_000.0;
        for tick in 0..hz.div_ceil(4) {
            sim.step([Input::NEUTRAL]);
            let snapshot = sim.snapshot();
            let car = &snapshot.cars[0];
            assert!(!car.physics.wtouch, "fixture reached a surface");
            assert!((0..4).all(|wheel| car.physics.wheel_motion_velocity(wheel)[1] > 0.0));
            assert!(
                car.body.y >= previous_y - 0.001,
                "{hz} Hz tilted car rose despite downward wheel velocities at tick {tick}: y={} -> {}, vy={:?}",
                previous_y,
                car.body.y,
                car.physics.scy
            );
            assert!(
                car.body.x.abs() < 0.05 && car.body.z.abs() < 0.05,
                "{hz} Hz tilted car drifted without horizontal wheel velocity at tick {tick}: x={}, z={}",
                car.body.x,
                car.body.z
            );
            previous_y = car.body.y;
        }
    }
}

#[test]
fn slow_inverted_landings_recover_across_rough_contact_phases() {
    for hz in [20, 21, 60, 120, 240] {
        for roll in [135.0, 180.0] {
            for speed in [0.0, 25.0, 50.0] {
                for random_seed in 0..3 {
                    check_overturned_landing(hz, roll, speed, random_seed);
                }
            }
        }
    }
}

#[test]
fn overturned_rough_landing_recovery_replays_through_ggrs() {
    for hz in [120, 240] {
        let mut reference = landing(hz, 135.0, 50.0, 0);
        let mut replay = crate::rollback::SyncTest::new(landing(hz, 135.0, 50.0, 0)).unwrap();
        for tick in 0..hz * 6 {
            reference.step([Input::NEUTRAL]);
            replay.step([Input::NEUTRAL]).unwrap();
            assert_eq!(
                reference.snapshot(),
                replay.snapshot(),
                "{hz} Hz rough recovery diverged at tick {tick}"
            );
        }
        assert!(replay.state.rollbacks > 0);
        assert!(replay.state.replayed_frames > 0);
    }
}
