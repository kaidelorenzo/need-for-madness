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

fn definition() -> RaceDefinition {
    RaceDefinition::new(Track::default(), vec![CarDefinition::tornado()], 0).unwrap()
}

fn before_contact(definition: &RaceDefinition, roll: f32, pitch: f32) -> Snapshot {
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

fn flat_angle(angle: f32) -> f32 {
    let angle = angle.rem_euclid(180.0);
    angle.min(180.0 - angle)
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
