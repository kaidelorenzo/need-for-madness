//! Equal-state contact cases: the Rust source-step path supplies a pre-impact state; each
//! configured rate runs the real simulation from that state for the same time.
use super::{local::run_window, *};

const POSES: [(&str, f32, f32); 15] = [
    ("level", 0.0, 0.0),
    ("rear20", 0.0, 20.0),
    ("front20", 0.0, -20.0),
    ("rear45", 0.0, 45.0),
    ("rear60", 0.0, 60.0),
    ("side20", 20.0, 0.0),
    ("side60", 60.0, 0.0),
    ("combined", 40.0, 20.0),
    ("steep_combined", 75.0, 65.0),
    ("before_side", 89.9, 0.0),
    ("side", 90.0, 0.0),
    ("past_side", 90.1, 0.0),
    ("roof", 180.0, 0.0),
    ("roof_pitch", 180.0, 20.0),
    ("inverted_pitch", 0.0, 180.0),
];

pub(super) fn definition() -> RaceDefinition {
    RaceDefinition::new(Track::default(), vec![CarDefinition::tornado()], 0).unwrap()
}

pub(super) fn before_contact(definition: &RaceDefinition, roll: f32, pitch: f32) -> Snapshot {
    let mut simulation = Simulation::from_definition(definition);
    let entity = simulation.entities[0];
    {
        let mut body = simulation.world.get_mut::<VehicleBody>(entity).unwrap();
        body.y = -800.0;
        body.xy = roll;
        body.zy = pitch;
    }
    {
        let mut physics = simulation.world.get_mut::<VehiclePhysics>(entity).unwrap();
        physics.pxy = roll;
        physics.pzy = pitch;
        physics.scy = [80.0; 4];
        physics.mtouch = false;
        physics.wtouch = false;
    }
    for _ in 0..30 {
        let before = simulation.snapshot();
        simulation.step_legacy_reference([Input::NEUTRAL]);
        if simulation.snapshot().cars[0].physics.wtouch {
            assert!(!before.cars[0].physics.wtouch);
            return before;
        }
    }
    panic!("{roll}/{pitch} did not reach the ground");
}

pub(super) fn flat_angle(angle: f32) -> f32 {
    let angle = angle.rem_euclid(180.0);
    angle.min(180.0 - angle)
}

pub(super) fn flat_ground_wheel_heights(car: &CarSnapshot) -> [f32; 4] {
    use crate::legacy_physics::{cos, sin};
    let roll = car.physics.pxy;
    let pitch = car.physics.pzy;
    std::array::from_fn(|k| {
        let y = car.body.geometry.keyx[k] as f32 * sin(roll)
            + car.body.geometry.grat as f32 * cos(roll);
        car.body.y + y * cos(pitch) - car.body.geometry.keyz[k] as f32 * sin(pitch)
    })
}

#[test]
fn neutral_rear_first_landing_does_not_balance_on_one_axle() {
    let definition = definition().with_tick_hz(240).unwrap();
    let state = before_contact(&definition, 0.0, 45.0);
    let mut simulation = Simulation::from_definition(&definition);
    simulation.restore(&state);
    for _ in 0..240 * 4 {
        simulation.step([Input::NEUTRAL]);
    }
    let state = simulation.snapshot();
    let car = &state.cars[0];
    let heights = flat_ground_wheel_heights(car);
    assert!(
        heights.iter().all(|y| (250.0 - y).abs() < 5.0),
        "neutral landing left an axle hovering: heights={heights:?}, pitch={}, velocity={:?}",
        car.physics.pzy,
        car.physics.scy,
    );
}

#[test]
fn vertical_grip_does_not_cancel_gravity_above_the_ground() {
    use crate::legacy_physics::{cos, sin};
    for hz in [20, 21, 120, 240] {
        let definition = definition().with_tick_hz(hz).unwrap();
        let mut simulation = Simulation::from_definition(&definition);
        let entity = simulation.entities[0];
        {
            let mut body = simulation.world.get_mut::<VehicleBody>(entity).unwrap();
            body.zy = -25.0;
            body.y = 250.0 - body.geometry.grat as f32 * cos(body.zy)
                + body.geometry.keyz[0] as f32 * sin(body.zy);
        }
        {
            let mut physics = simulation.world.get_mut::<VehiclePhysics>(entity).unwrap();
            physics.pzy = -25.0;
            // Reproduce the source latch after prolonged partial support.
            physics.mtouch = true;
            physics.wtouch = true;
        }
        let before = flat_ground_wheel_heights(&simulation.snapshot().cars[0]);
        assert!((250.0 - before[0]).abs() < 0.001 && before[2] < 200.0);
        simulation.step([Input::NEUTRAL]);
        let state = simulation.snapshot();
        let car = &state.cars[0];
        let after = flat_ground_wheel_heights(car);
        assert!(car.physics.wtouch);
        assert!(car.physics.scy[2] > 0.0 && car.physics.scy[3] > 0.0);
        assert!(
            after[2] > before[2] && after[3] > before[3],
            "{hz} Hz: suspended axle did not descend"
        );
    }
}

#[test]
fn oblique_landings_bring_unsupported_wheels_down_across_tick_rates() {
    for (roll, pitch) in [
        (0.0, 20.0),
        (0.0, 45.0),
        (0.0, 60.0),
        (20.0, 0.0),
        (60.0, 0.0),
        (40.0, 20.0),
    ] {
        for hz in [20, 21, 30, 59, 60, 120, 144, 240] {
            let definition = definition().with_tick_hz(hz).unwrap();
            let mut simulation = Simulation::from_definition(&definition);
            simulation.restore(&before_contact(&definition, roll, pitch));
            for _ in 0..hz * 4 {
                simulation.step([Input::NEUTRAL]);
            }
            for _ in 0..hz / 2 {
                simulation.step([Input::NEUTRAL]);
                let state = simulation.snapshot();
                let car = &state.cars[0];
                let heights = flat_ground_wheel_heights(car);
                assert!(
                    heights.iter().all(|y| (250.0 - y).abs() < 5.0),
                    "{roll}/{pitch} at {hz} Hz did not remain supported: {heights:?}",
                );
            }
        }
    }
}

#[test]
fn rear_first_landing_replays_through_ggrs() {
    for hz in [120, 240] {
        let definition = definition().with_tick_hz(hz).unwrap();
        let mut state = before_contact(&definition, 0.0, 45.0);
        // Start GGRS at frame zero with the physical pre-impact state.
        state.frame = 0;
        let mut reference = Simulation::from_definition(&definition);
        reference.restore(&state);
        let mut predicted = Simulation::from_definition(&definition);
        predicted.restore(&state);
        let mut replay = crate::rollback::SyncTest::new(predicted).unwrap();
        for tick in 0..hz * 4 {
            reference.step([Input::NEUTRAL]);
            replay.step([Input::NEUTRAL]).unwrap();
            assert_eq!(
                reference.snapshot(),
                replay.snapshot(),
                "{hz} Hz tick {tick}"
            );
        }
        assert!(replay.state.rollbacks > 0);
        assert!(replay.state.replayed_frames > 0);
    }
}

#[test]
fn supported_rough_road_grip_keeps_the_source_kick_order() {
    use crate::legacy_physics::PhysicsMode;
    for skid in [3, 4] {
        let track = Track {
            trackers: vec![Tracker {
                x: 0,
                y: 250,
                z: 0,
                radx: 100_000,
                rady: 0,
                radz: 100_000,
                xy: 0,
                zy: 0,
                skid,
                damage: 1,
                notwall: false,
            }],
            ..Track::default()
        };
        for hz in [21, 120, 240] {
            for seed in 0..16 {
                let definition =
                    RaceDefinition::new(track.clone(), vec![CarDefinition::tornado()], seed)
                        .unwrap()
                        .with_tick_hz(hz)
                        .unwrap();
                let mut legacy = Simulation::from_definition(
                    &definition.clone().with_physics(PhysicsMode::Legacy),
                );
                let mut revised =
                    Simulation::from_definition(&definition.with_physics(PhysicsMode::Revised));
                for sim in [&mut legacy, &mut revised] {
                    let entity = sim.entities[0];
                    let mut body = sim.world.get_mut::<VehicleBody>(entity).unwrap();
                    body.x = 0.0;
                    body.z = 0.0;
                    body.y = 250.0 - body.geometry.grat as f32;
                    let mut physics = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
                    physics.mtouch = true;
                    physics.wtouch = true;
                    physics.speed = 200.0;
                    physics.scz = [200.0; 4];
                }
                legacy.step([Input::NEUTRAL]);
                revised.step([Input::NEUTRAL]);
                let source = legacy.snapshot();
                let actual = revised.snapshot();
                assert_eq!(
                    source.cars[0].physics.scy, actual.cars[0].physics.scy,
                    "skid {skid} hz {hz} seed {seed}"
                );
                assert_eq!(source.random, actual.random);
            }
        }
    }
}

#[test]
#[ignore = "per-tick contact investigation; not a cross-rate trajectory target"]
fn trace_rear_first_landing() {
    for hz in [21, 120, 240] {
        let definition = definition().with_tick_hz(hz).unwrap();
        let mut simulation = Simulation::from_definition(&definition);
        simulation.restore(&before_contact(&definition, 0.0, 45.0));
        for tick in 0..hz * 4 {
            simulation.step([Input::NEUTRAL]);
            let state = simulation.snapshot();
            let car = &state.cars[0];
            if tick % (hz / 10).max(1) == 0 {
                println!(
                    "CONTACT hz={hz} tick={tick} pitch={:.3} full={} any={} clock={:.3} heights={:?} vy={:?}",
                    car.physics.pzy,
                    car.physics.mtouch,
                    car.physics.wtouch,
                    car.integration.ground_contact_time,
                    flat_ground_wheel_heights(car),
                    car.physics.scy,
                );
            }
        }
    }
}

#[test]
fn shared_state_landings_settle_across_tick_rates() {
    let definition = definition();
    for (name, roll, pitch) in POSES {
        let state = before_contact(&definition, roll, pitch);
        for hz in [20, 21, 30, 59, 60, 120, 144, 240] {
            // About four seconds after the shared pre-impact state. This checks
            // settling, not agreement with the source's rebound trajectory.
            let actual = run_window(&definition, &state, 83, Some(hz), Input::NEUTRAL);
            let car = &actual.cars[0];
            assert!(
                car.physics.mtouch && car.physics.wtouch,
                "{name} at {hz} Hz did not settle"
            );
            // Settled wheel velocities must be smaller than one authored
            // gravity increment, not merely have a transient support flag.
            assert!(
                car.physics.scy.iter().all(|v| v.abs() < 7.0),
                "{name} at {hz} Hz is still bouncing: {:?}",
                car.physics.scy
            );
            assert!(
                flat_angle(car.physics.pxy) < 10.0 && flat_angle(car.physics.pzy) < 10.0,
                "{name} at {hz} Hz settled at {}/{}",
                car.physics.pxy,
                car.physics.pzy
            );
            assert!(
                [car.body.x, car.body.y, car.body.z, car.physics.speed]
                    .into_iter()
                    .chain(car.physics.scx)
                    .chain(car.physics.scy)
                    .chain(car.physics.scz)
                    .all(f32::is_finite),
                "{name} at {hz} Hz produced non-finite state"
            );
            // An endpoint can conceal repeated contact/release. Once settled,
            // a neutral car on a flat plane must remain supported and at rest
            // in height, including roof and near-edge starting orientations.
            let definition = definition.clone().with_tick_hz(hz).unwrap();
            let mut simulation = Simulation::from_definition(&definition);
            simulation.restore(&actual);
            for _ in 0..hz {
                simulation.step([Input::NEUTRAL]);
                let next = simulation.snapshot();
                let next = &next.cars[0];
                assert!(
                    next.physics.mtouch && next.physics.wtouch,
                    "{name} at {hz} Hz lost support after settling"
                );
                assert!(
                    (next.body.y - car.body.y).abs() < 1.0,
                    "{name} at {hz} Hz resumed vertical motion after settling: {} -> {}",
                    car.body.y,
                    next.body.y
                );
            }
        }
    }
}

#[test]
#[ignore = "equal-time landing diagnostic; does not assert cross-rate parity"]
fn report_short_landing_rates() {
    let definition = definition();
    println!(
        "LANDING case updates hz position_error wheel_velocity_rms_error pitch_error roll_error speed_error support_diff"
    );
    println!("LANDING_COARSE compares the same case/time with configured 20 Hz");
    println!("LANDING_REFINEMENT compares the same case/time at successive configured rates");
    for (name, roll, pitch) in POSES {
        let state = before_contact(&definition, roll, pitch);
        for updates in [1, 2, 4, 8] {
            let reference = run_window(&definition, &state, updates, None, Input::NEUTRAL);
            let coarse = run_window(&definition, &state, updates, Some(20), Input::NEUTRAL);
            let mut coarser = None;
            for hz in [20, 30, 60, 120, 240, 480, 960] {
                let actual = run_window(&definition, &state, updates, Some(hz), Input::NEUTRAL);
                let actual = &actual.cars[0];
                print_comparison("LANDING", name, updates, hz, actual, &reference.cars[0]);
                if hz != 20 {
                    print_comparison("LANDING_COARSE", name, updates, hz, actual, &coarse.cars[0]);
                }
                if let Some(coarser) = &coarser {
                    print_comparison("LANDING_REFINEMENT", name, updates, hz, actual, coarser);
                }
                coarser = Some(actual.clone());
            }
        }
    }
}

fn print_comparison(
    label: &str,
    name: &str,
    updates: u32,
    hz: u32,
    actual: &CarSnapshot,
    reference: &CarSnapshot,
) {
    let [position, velocity, pitch, speed] = super::local::errors(actual, reference);
    let roll =
        ((actual.physics.pxy - reference.physics.pxy + 180.0).rem_euclid(360.0) - 180.0).abs();
    assert!(
        [position, velocity, pitch, roll, speed]
            .into_iter()
            .all(f32::is_finite)
    );
    let support = actual.physics.mtouch != reference.physics.mtouch;
    println!(
        "{label} {name} {updates} {hz} {position:.6} {velocity:.6} {pitch:.6} {roll:.6} {speed:.6} {support}"
    );
}
