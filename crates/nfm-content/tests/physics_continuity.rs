//! Drive the real game schedule and inspect every tick, rather than compare endpoints.
#[path = "../../nfm-sim/tests/support/motion.rs"]
mod motion;
use motion::MotionTrace;
use nfm_content::RaceOptions;
use nfm_sim::{input::Input, race::Simulation, roster::PlayerCount};

#[test]
fn authored_tracks_have_no_abrupt_motion_under_throttle() {
    let mut failures = Vec::new();
    for stage in [1, 2, 26] {
        for hz in [20, 21, 60, 120, 240] {
            for model in ["2000tornados", "nimi"] {
                for experimental_scaling in [false, true] {
                    let definition = RaceOptions {
                        stage: stage.to_string(),
                        cars: vec![model.into()],
                        tick_hz: hz,
                        experimental_scaling,
                        contact_history: experimental_scaling,
                        seed: 0,
                        ..Default::default()
                    }
                    .load(PlayerCount::new(1).unwrap())
                    .unwrap();
                    let mut simulation = Simulation::from_definition(&definition);
                    let mut trace = MotionTrace::new(hz);
                    let throttle = Input::from_bits(Input::UP).unwrap();
                    let snapshot = simulation.snapshot();
                    trace
                        .observe(&snapshot, &snapshot.cars[0], throttle)
                        .unwrap();
                    for _ in 0..hz * 15 {
                        simulation.step([throttle]);
                        let snapshot = simulation.snapshot();
                        if let Err(problem) = trace.observe(&snapshot, &snapshot.cars[0], throttle)
                        {
                            failures.push(format!(
                                "stage {stage}, car {model}, seed=0, {experimental_scaling:?}: {problem}"
                            ));
                            break;
                        }
                    }
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "motion discontinuities:\n{}",
        failures.join("\n")
    );
}

// Regression for the compression/velocity-sign feedback at the first stage-1
// ramp. Run the actual schedule up to entry, then examine only 250 ms of motion.
// No trick input, collisions with other cars, endpoint matching or held speed.
fn stage_one_first_ramp_entry(hz: u32) {
    stage_one_first_ramp_entry_with_grid(hz, Vec::new());
}
fn stage_one_first_ramp_entry_with_grid(hz: u32, grid: Vec<nfm_sim::stage::GridPosition>) {
    let definition = RaceOptions {
        stage: "1".into(),
        cars: vec!["2000tornados".into()],
        tick_hz: hz,
        grid,
        experimental_scaling: true,
        seed: 0,
        ..Default::default()
    }
    .load(PlayerCount::new(1).unwrap())
    .unwrap();
    let mut simulation = Simulation::from_definition(&definition);
    let throttle = Input::from_bits(Input::UP).unwrap();
    let mut reached_entry = false;
    for _ in 0..hz * 4 {
        if simulation.snapshot().cars[0].body.z >= 8_000.0 {
            reached_entry = true;
            break;
        }
        simulation.step([throttle]);
    }
    assert!(
        reached_entry,
        "{hz} Hz fixture did not reach the first ramp approach"
    );
    let mut trace = MotionTrace::new(hz);
    let mut touched_ramp = false;
    for _ in 0..=hz.div_ceil(4) {
        let snapshot = simulation.snapshot();
        let car = &snapshot.cars[0];
        trace
            .observe(&snapshot, car, throttle)
            .unwrap_or_else(|error| panic!("stage 1, Tornado Shark, seed 0: {error}"));
        let up = f64::from(car.physics.pzy).to_radians().cos()
            * f64::from(car.physics.pxy).to_radians().cos();
        assert!(
            up > 0.0,
            "stage 1 ramp entry inverted the chassis with throttle only at {hz} Hz:\n{trace}"
        );
        touched_ramp |= car.physics.pzy.abs() > 5.0;
        simulation.step([throttle]);
    }
    assert!(
        touched_ramp,
        "{hz} Hz fixture never exercised ramp rotation"
    );
}

#[test]
fn stage_one_first_ramp_does_not_invert_tornado_shark_near_source_rate() {
    stage_one_first_ramp_entry(21);
}
#[test]
fn stage_one_first_ramp_does_not_invert_tornado_shark_at_120_hz() {
    stage_one_first_ramp_entry(120);
}

#[test]
fn contact_projection_does_not_flip_nimi_against_the_stage_one_boundary() {
    // The first geometry implementation interpreted reversed projected wheel
    // endpoints as a half-turn at tick 179. This is a car-motion regression,
    // not just a test of the angle formula.
    let definition = RaceOptions {
        tick_hz: 20,
        cars: vec!["nimi".into()],
        experimental_scaling: true,
        seed: 0,
        ..Default::default()
    }
    .load(PlayerCount::new(1).unwrap())
    .unwrap();
    let mut simulation = Simulation::from_definition(&definition);
    let throttle = Input::from_bits(Input::UP).unwrap();
    let mut reached_wall = false;
    for _ in 0..200 {
        simulation.step([throttle]);
        let snapshot = simulation.snapshot();
        let car = &snapshot.cars[0];
        reached_wall |= car.body.z > 39_000.0;
        let up = f64::from(car.physics.pzy).to_radians().cos()
            * f64::from(car.physics.pxy).to_radians().cos();
        assert!(
            up > 0.0,
            "stage 1 Nimi flipped at tick {}: position={:?}, pitch={}, roll={}",
            snapshot.frame,
            car.continuous_world_position(),
            car.physics.pzy,
            car.physics.pxy
        );
    }
    assert!(reached_wall, "fixture did not exercise the stage boundary");
}

#[test]
fn nimi_does_not_teleport_at_the_stage_one_wall_at_60_hz() {
    let definition = RaceOptions {
        stage: "1".into(),
        cars: vec!["nimi".into()],
        tick_hz: 60,
        experimental_scaling: true,
        seed: 0,
        ..Default::default()
    }
    .load(PlayerCount::new(1).unwrap())
    .unwrap();
    let mut simulation = Simulation::from_definition(&definition);
    let throttle = Input::from_bits(Input::UP).unwrap();
    let mut trace = MotionTrace::new(60);
    let mut reached_wall = false;
    for _ in 0..60 * 12 {
        simulation.step([throttle]);
        let state = simulation.snapshot();
        reached_wall |= state.cars[0].body.z > 39_000.0;
        trace
            .observe(&state, &state.cars[0], throttle)
            .unwrap_or_else(|error| panic!("Nimi stage-1 wall: {error}"));
    }
    assert!(reached_wall);
}

#[test]
#[ignore = "bounded observation of Nimi's stage-1 wall contacts"]
fn trace_nimi_stage_one_wall() {
    let definition = RaceOptions {
        stage: "1".into(),
        cars: vec!["nimi".into()],
        tick_hz: 60,
        experimental_scaling: true,
        seed: 0,
        ..Default::default()
    }
    .load(PlayerCount::new(1).unwrap())
    .unwrap();
    let mut simulation = Simulation::from_definition(&definition);
    for _ in 0..565 {
        simulation.step([Input::from_bits(Input::UP).unwrap()]);
        let state = simulation.snapshot();
        let car = &state.cars[0];
        if state.frame == 540 {
            println!(
                "MODEL radius={} geometry={:?}",
                car.body.max_radius, car.body.geometry
            );
            for wall in &definition.track().trackers {
                if (wall.xy.abs() == 90 || wall.zy.abs() == 90)
                    && (f64::from(car.body.x) - f64::from(wall.x)).abs()
                        < f64::from(wall.radx) + 1000.0
                    && (f64::from(car.body.z) - f64::from(wall.z)).abs()
                        < f64::from(wall.radz) + 1000.0
                {
                    println!("WALL {wall:?}");
                }
            }
        }
        if state.frame >= 540 {
            println!(
                "WALL_TICK tick={} pos={:?} angles={:?} drive={} vx={:?} vz={:?}",
                state.frame,
                car.continuous_world_position(),
                car.continuous_world_angles(),
                car.physics.speed,
                car.physics.scx,
                car.physics.scz
            );
        }
    }
}

#[test]
fn experimental_stage_one_ramp_entries_remain_upright_from_oblique_approaches() {
    for hz in [21, 120, 240] {
        for x in [-150, 150] {
            for yaw in [-2, 2] {
                stage_one_first_ramp_entry_with_grid(
                    hz,
                    vec![nfm_sim::stage::GridPosition { x, z: 0, yaw }],
                );
            }
        }
    }
}
