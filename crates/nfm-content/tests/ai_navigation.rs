//! Short real-physics recovery cases, separate from whole-race pace budgets.
#[path = "support/vehicle_sample.rs"]
mod vehicle_sample;
use nfm_content::RaceOptions;
use nfm_sim::{
    ai::config::{Goal, Profile},
    definition::RaceDefinition,
    input::Input,
    race::{Simulation, Snapshot},
    rollback::{RollbackState, SyncTest},
    roster::PlayerCount,
};
use vehicle_sample::VehicleSample;

fn initial_pair(definition: &RaceDefinition, snapshot: Snapshot) -> (RollbackState, SyncTest) {
    let cell = ggrs::GameStateCell::default();
    cell.save(0, Some(snapshot), None);
    let mut sim = RollbackState::new(Simulation::from_definition(definition));
    sim.apply(vec![ggrs::GgrsRequest::LoadGameState {
        cell: cell.clone(),
        frame: 0,
    }])
    .unwrap();
    let mut replay = SyncTest::new(Simulation::from_definition(definition)).unwrap();
    replay
        .state
        .apply(vec![ggrs::GgrsRequest::LoadGameState { cell, frame: 0 }])
        .unwrap();
    (sim, replay)
}

fn pillar_definition(hz: u32) -> std::sync::Arc<RaceDefinition> {
    let mut profile = Profile::advanced_racer();
    profile.goals.retain(|g| matches!(g, Goal::Race(_)));
    RaceOptions {
        stage: "17".into(),
        bots: 1,
        tick_hz: hz,
        cars: vec!["2000tornados".into(), "leadoxide".into()],
        ai: vec![profile],
        ..Default::default()
    }
    .load(PlayerCount::new(1).unwrap())
    .unwrap()
}

fn pillar_start(definition: &RaceDefinition, offset: f32, yaw: f32) -> Snapshot {
    let mut start = Simulation::from_definition(definition).snapshot();
    start.cars[0].body.x = 100_000.0;
    let c = &mut start.cars[1];
    c.progress.next_checkpoint = 1;
    c.body.x = -9000.0;
    c.body.z = 37239.0 + offset;
    c.body.y = 250.0 - f32::from(i16::try_from(c.body.geometry.grat).unwrap());
    c.body.xz = yaw;
    c.physics.power = 98.0;
    c.physics.xtpower = 210;
    c.physics.wtouch = true;
    c.physics.mtouch = true;
    c.physics.trcnt = 10;
    start
}

/// The source's wheel probes, for these upright stationary starting poses.
fn pillar_overlaps(definition: &RaceDefinition, start: &Snapshot) -> Vec<usize> {
    let body = &start.cars[1].body;
    let (sin, cos) = body.xz.to_radians().sin_cos();
    let wheels: [[f32; 3]; 4] = std::array::from_fn(|k| {
        let x = f32::from(i16::try_from(body.geometry.keyx[k]).unwrap());
        let z = f32::from(i16::try_from(body.geometry.keyz[k]).unwrap());
        [
            body.x + x * cos - z * sin,
            250.0,
            body.z + x * sin + z * cos,
        ]
    });
    definition
        .track()
        .trackers
        .iter()
        .enumerate()
        .filter_map(|(i, t)| {
            let center = [t.x, t.y, t.z];
            let extent = [t.radx, t.rady, t.radz];
            ((t.xy.abs() == 90 || t.zy.abs() == 90)
                && wheels.iter().any(|p| {
                    (0..3).all(|a| {
                        (f64::from(p[a]) - f64::from(center[a])).abs() < f64::from(extent[a])
                    })
                }))
            .then_some(i)
        })
        .collect()
}

#[test]
fn an_already_overlapping_pillar_start_escapes_and_replays() {
    let hz = 120;
    let def = pillar_definition(hz);
    let mut start = pillar_start(&def, -400.0, 60.0);
    start.cars[1].body.x = -9700.0;
    assert!(
        !pillar_overlaps(&def, &start).is_empty(),
        "the old damage-free fixture starts inside a pillar face"
    );
    let (mut sim, mut replay) = initial_pair(&def, start);
    let mut escaped = false;
    for _ in 0..hz * 8 {
        sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
            inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
        }])
        .unwrap();
        replay.step([Input::NEUTRAL]).unwrap();
        let snapshot = sim.snapshot();
        assert_eq!(snapshot, replay.snapshot());
        let car = &snapshot.cars[1];
        assert!(car.progress.eliminated_at.is_none());
        if car.body.x < -12000.0 {
            escaped = true;
            break;
        }
    }
    assert!(
        escaped,
        "escape the existing contact rather than requiring a damage-free approach"
    );
    assert!(replay.state.rollbacks > 0);
}

#[test]
fn lead_oxide_leaves_displaced_pillar_approaches_without_damage() {
    for hz in [21, 120] {
        let definition = pillar_definition(hz);
        for (offset, yaw) in [
            (-400.0, 60.0),
            (-400.0, 90.0),
            (-400.0, 120.0),
            (-100.0, 60.0),
            (-100.0, 90.0),
            (-100.0, 120.0),
            (400.0, 90.0),
        ] {
            let start = pillar_start(&definition, offset, yaw);
            assert!(
                pillar_overlaps(&definition, &start).is_empty(),
                "clear approach fixture: hz={hz} offset={offset} yaw={yaw}"
            );
            let (mut sim, mut replay) = initial_pair(&definition, start);
            let mut cleared = false;
            for tick in 0..hz * 8 {
                sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
                    inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
                }])
                .unwrap();
                replay.step([Input::NEUTRAL]).unwrap();
                let state = sim.snapshot();
                assert_eq!(state, replay.snapshot());
                let c = &state.cars[1];
                assert_eq!(
                    c.physics.hitmag, 0,
                    "offset={offset} yaw={yaw}: must use physical clearance"
                );
                if c.body.x < -12000.0 {
                    cleared = true;
                    println!(
                        "PILLAR_ESCAPE,{hz},{offset},{yaw},{:.3}",
                        f64::from(tick + 1) / f64::from(hz)
                    );
                    break;
                }
            }
            assert!(
                cleared,
                "offset={offset} yaw={yaw}: trapped before the pillar row"
            );
        }
    }
}

#[test]
fn racers_reapproach_a_missed_gate_without_orbiting_the_old_line() {
    for hz in [21, 120] {
        for model in ["drifter", "formula7", "2000tornados", "leadoxide"] {
            for (checkpoint, x, z, yaw, vx, vz) in [
                (1, -4116.0, -4843.0, -18.0, 60.0, 190.0),
                (0, 0.0, 28850.0, 0.0, 0.0, 200.0),
            ] {
                let mut profile = Profile::advanced_racer();
                profile.goals.retain(|g| matches!(g, Goal::Race(_)));
                let definition = RaceOptions {
                    stage: "1".into(),
                    bots: 1,
                    tick_hz: hz,
                    cars: vec!["2000tornados".into(), model.into()],
                    ai: vec![profile],
                    ..RaceOptions::default()
                }
                .load(PlayerCount::new(1).unwrap())
                .unwrap();
                let mut start = Simulation::from_definition(&definition).snapshot();
                start.cars[0].body.x = 100_000.0;
                let car = &mut start.cars[1];
                car.progress.next_checkpoint = checkpoint;
                car.body.x = x;
                car.body.z = z;
                car.body.y = 250.0 - f32::from(i16::try_from(car.body.geometry.grat).unwrap());
                car.body.xz = yaw;
                car.physics.speed = 200.0;
                car.physics.scx.fill(vx);
                car.physics.scz.fill(vz);
                car.physics.power = 98.0;
                car.physics.xtpower = 210;
                car.physics.wtouch = true;
                car.physics.mtouch = true;
                let (mut sim, mut replay) = initial_pair(&definition, start);
                let mut collected = false;
                for tick in 0..hz * 8 {
                    sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
                        inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
                    }])
                    .unwrap();
                    replay.step([Input::NEUTRAL]).unwrap();
                    assert_eq!(sim.snapshot(), replay.snapshot());
                    if sim.snapshot().cars[1].progress.next_checkpoint != checkpoint {
                        println!(
                            "REACQUIRE hz={hz} model={model} gate={checkpoint} seconds={:.3}",
                            f64::from(tick + 1) / f64::from(hz)
                        );
                        collected = true;
                        break;
                    }
                }
                assert!(
                    collected,
                    "{model} at {hz} Hz must reapproach and collect gate {checkpoint}"
                );
            }
        }
    }
}

#[test]
fn nimi_carries_speed_through_the_first_stage_26_ramp_in_a_full_grid() {
    let definition = RaceOptions {
        stage: "26".into(),
        cars: [
            "2000tornados",
            "masheen",
            "nimi",
            "formula7",
            "king",
            "radicalone",
            "drmonster",
        ]
        .map(str::to_owned)
        .to_vec(),
        bots: 6,
        tick_hz: 120,
        seed: 0,
        ..RaceOptions::default()
    }
    .load(PlayerCount::new(1).unwrap())
    .unwrap();
    for input in [Input::NEUTRAL, Input::from_bits(Input::UP).unwrap()] {
        let mut sim = Simulation::from_definition(&definition);
        for _ in 0..3 * definition.tick_hz() {
            sim.step([input]);
        }
        let snapshot = sim.snapshot();
        let nimi = &snapshot.cars[2];
        assert!(
            nimi.body.z > 3800.0 && nimi.physics.speed > 75.0,
            "Nimi must carry speed through the first ramp: z={} speed={}",
            nimi.body.z,
            nimi.physics.speed
        );
        assert_eq!(nimi.physics.hitmag, 0, "Nimi must clear the ramp cleanly");
    }
}

#[test]
fn vertigo_racing_line_clears_the_half_pipe_turn_and_takes_the_lower_shortcut() {
    for hz in [21, 120] {
        let definition = RaceOptions {
            stage: "26".into(),
            cars: vec!["2000tornados".into(), "radicalone".into()],
            bots: 1,
            tick_hz: hz,
            ..RaceOptions::default()
        }
        .load(PlayerCount::new(1).unwrap())
        .unwrap();
        for (gate, [x, z], passed, seconds) in [
            (6, [-11_500.0, 1050.0], 7, 8),
            (11, [-28_700.0, 12_250.0], 13, 14),
        ] {
            let mut snapshot = Simulation::from_definition(&definition).snapshot();
            snapshot.cars[0].body.x = 100_000.0;
            let car = &mut snapshot.cars[1];
            car.progress.next_checkpoint = gate;
            car.body.x = x;
            car.body.z = z;
            car.body.xz = 270.0;
            car.body.y = 250.0 - f32::from(i16::try_from(car.body.geometry.grat).unwrap());
            car.physics.speed = 85.0;
            car.physics.scx.fill(car.physics.speed);
            car.physics.power = 90.0;
            car.physics.mtouch = true;
            car.physics.wtouch = true;
            let (mut sim, mut replay) = initial_pair(&definition, snapshot);
            for _ in 0..hz * seconds {
                sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
                    inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
                }])
                .unwrap();
                replay.step([Input::NEUTRAL]).unwrap();
                let state = sim.snapshot();
                let racer = &state.cars[1];
                assert_eq!(racer.physics.hitmag, 0, "{hz} Hz near gate {gate}");
                if racer.progress.next_checkpoint >= passed {
                    break;
                }
            }
            let state = sim.snapshot();
            assert_eq!(state, replay.snapshot());
            let racer = &state.cars[1];
            assert_eq!(
                racer.progress.next_checkpoint, passed,
                "{hz} Hz from gate {gate}: ({}, {})",
                racer.body.x, racer.body.z
            );
        }
    }
}

#[test]
fn nimi_keeps_racing_through_ramps_and_around_the_stretch_wall() {
    use nfm_sim::ai::config::{Controller, Lookahead};
    for hz in [21, 120] {
        for experimental in [false, true] {
            for predictive in [false, true] {
                for (checkpoint, start_z, exit_z) in
                    [(5, 292_000.0, 320_000.0), (3, 185_000.0, 200_000.0)]
                {
                    let mut profile = Profile::advanced_racer();
                    for controller in &mut profile.controllers {
                        if let Controller::Drive(drive) = controller {
                            drive.prediction = predictive.then(Lookahead::default);
                        }
                    }
                    let definition = RaceOptions {
                        stage: "16".into(),
                        bots: 1,
                        tick_hz: hz,
                        cars: vec!["2000tornados".into(), "nimi".into()],
                        ai: vec![profile],
                        ..RaceOptions::default()
                    }
                    .load(PlayerCount::new(1).unwrap())
                    .unwrap()
                    .as_ref()
                    .clone()
                    .with_experimental_scaling(experimental);
                    let mut start = Simulation::from_definition(&definition).snapshot();
                    start.cars[0].body.x = 100_000.0;
                    let car = &mut start.cars[1];
                    car.progress.next_checkpoint = checkpoint;
                    car.body.x = 0.0;
                    car.body.z = start_z;
                    car.body.y = 250.0 - f32::from(i16::try_from(car.body.geometry.grat).unwrap());
                    car.physics.speed = 200.0;
                    car.physics.scz.fill(200.0);
                    car.physics.power = 98.0;
                    car.physics.xtpower = 210;
                    car.physics.wtouch = true;
                    car.physics.mtouch = true;
                    let (mut sim, mut replay) = initial_pair(&definition, start);
                    let mut passed = false;
                    for _ in 0..hz * 20 {
                        sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
                            inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
                        }])
                        .unwrap();
                        replay.step([Input::NEUTRAL]).unwrap();
                        let snapshot = sim.snapshot();
                        assert_eq!(snapshot, replay.snapshot());
                        if snapshot.cars[1].body.z > exit_z {
                            passed = true;
                            assert!(snapshot.cars[1].progress.eliminated_at.is_none());
                            break;
                        }
                    }
                    assert!(
                        passed,
                        "hz={hz} experimental={experimental} predictive={predictive}: approach from z={start_z} failed"
                    );
                }
            }
        }
    }
}

#[test]
fn racers_clear_checkpoint_posts_instead_of_driving_into_them_forever() {
    use nfm_sim::race::Axis;
    for hz in [21, 120] {
        for model in ["2000tornados", "nimi"] {
            for gate in [0, 1] {
                // ±650 puts the center inside the capture opening while a
                // wheel can still clip a pole. ±820 starts on the pole itself.
                for (offset, distance, already_collected) in [
                    (-650.0, 1000.0, false),
                    (-820.0, 180.0, false),
                    (-820.0, 180.0, true),
                    (0.0, 180.0, false),
                    (650.0, 1000.0, false),
                    (820.0, 180.0, false),
                    (820.0, 180.0, true),
                ] {
                    let mut profile = Profile::advanced_racer();
                    profile.goals.retain(|g| matches!(g, Goal::Race(_)));
                    let definition = RaceOptions {
                        stage: "1".into(),
                        bots: 1,
                        tick_hz: hz,
                        cars: vec!["2000tornados".into(), model.into()],
                        ai: vec![profile],
                        ..Default::default()
                    }
                    .load(PlayerCount::new(1).unwrap())
                    .unwrap();
                    let checkpoint = &definition.track().checkpoints[gate];
                    let center = [
                        f32::from(i16::try_from(checkpoint.x).unwrap()),
                        f32::from(i16::try_from(checkpoint.z).unwrap()),
                    ];
                    let mut start = Simulation::from_definition(&definition).snapshot();
                    start.cars[0].body.x = 100_000.0;
                    let car = &mut start.cars[1];
                    car.progress.next_checkpoint = if already_collected {
                        (gate + 1) % definition.track().checkpoints.len()
                    } else {
                        gate
                    };
                    car.progress.completed_laps = u8::from(
                        already_collected && gate + 1 == definition.track().checkpoints.len(),
                    );
                    let (dx, dz, yaw, vx, vz) = match checkpoint.axis {
                        Axis::Z => (offset, -distance, 0.0, 0.0, 160.0),
                        Axis::X => (-distance, offset, 270.0, 160.0, 0.0),
                    };
                    car.body.x = center[0] + dx;
                    car.body.z = center[1] + dz;
                    car.body.xz = yaw;
                    car.body.y = 250.0 - f32::from(i16::try_from(car.body.geometry.grat).unwrap());
                    car.physics.speed = 160.0;
                    car.physics.scx.fill(vx);
                    car.physics.scz.fill(vz);
                    car.physics.power = 98.0;
                    car.physics.xtpower = 210;
                    car.physics.wtouch = true;
                    car.physics.mtouch = true;
                    let (mut sim, mut replay) = initial_pair(&definition, start);
                    let mut cleared = false;
                    let mut touched = false;
                    for tick in 0..hz * 8 {
                        sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
                            inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
                        }])
                        .unwrap();
                        replay.step([Input::NEUTRAL]).unwrap();
                        let snapshot = sim.snapshot();
                        assert_eq!(snapshot, replay.snapshot());
                        let car = &snapshot.cars[1];
                        touched |= car.touching_wall();
                        let beyond = match checkpoint.axis {
                            Axis::Z => car.body.z - center[1],
                            Axis::X => car.body.x - center[0],
                        };
                        if beyond > 1000.0 {
                            println!(
                                "POST_ESCAPE hz={hz} model={model} gate={gate} offset={offset} distance={distance} already_collected={already_collected} touched={touched} seconds={:.3}",
                                f64::from(tick + 1) / f64::from(hz)
                            );
                            cleared = true;
                            break;
                        }
                    }
                    assert!(
                        cleared,
                        "{model} hz={hz} gate={gate} offset={offset} distance={distance} already_collected={already_collected}: stuck at checkpoint"
                    );
                }
            }
        }
    }
}

#[test]
fn power_plans_keep_stage_sevens_first_checkpoint_on_the_first_approach() {
    for hz in [21, 120] {
        for model in ["2000tornados", "nimi", "leadoxide", "formula7"] {
            let base = RaceOptions {
                stage: "7".into(),
                tick_hz: hz,
                bots: 1,
                cars: vec!["2000tornados".into(), model.into()],
                ai: vec![Profile::advanced_racer()],
                ..Default::default()
            }
            .load(PlayerCount::new(1).unwrap())
            .unwrap();
            let mut track = base.track().clone();
            track.grid[0].x = 1_000_000;
            let definition = RaceDefinition::new(track, base.cars().to_vec(), base.seed())
                .unwrap()
                .with_bots(1)
                .unwrap()
                .with_ai_profiles(&[Profile::advanced_racer()])
                .unwrap()
                .with_tick_hz(hz)
                .unwrap();
            let mut sim = Simulation::from_definition(&definition);
            let mut replay = SyncTest::new(Simulation::from_definition(&definition)).unwrap();
            let gate = &definition.track().checkpoints[0];
            let mut collected = false;
            let mut settled = false;
            // First-pass reliability is separate from the lap-pace contracts.
            for tick in 1..=hz * 35 {
                let before = sim.snapshot();
                sim.step([Input::NEUTRAL]);
                replay.step([Input::NEUTRAL]).unwrap();
                let state = sim.snapshot();
                assert!(
                    state == replay.snapshot(),
                    "{hz} Hz {model}: replay differs"
                );
                let car = &state.cars[1];
                assert!(car.progress.last_collision.is_none());
                if !collected {
                    assert_ne!(
                        car.ai.as_ref().and_then(nfm_sim::ai::AiState::controller),
                        Some(nfm_sim::ai::ControllerKind::Recovery),
                        "{hz} Hz {model}: a clear first approach must not stall into recovery"
                    );
                }
                if !collected && car.progress.next_checkpoint != 0 {
                    collected = true;
                    println!(
                        "FIRST_PASS,{hz},{model},{:.3}",
                        f64::from(tick) / f64::from(hz)
                    );
                }
                if collected
                    && car.physics.mtouch
                    && car.physics.trcnt == 10
                    && !car.physics.capsized
                {
                    settled = true;
                    break;
                }
                assert!(
                    collected
                        || f64::from(before.cars[1].body.z) >= f64::from(gate.z)
                        || f64::from(car.body.z) < f64::from(gate.z),
                    "{hz} Hz {model} tick {tick}: missed first gate at x={} y={} z={}",
                    car.body.x,
                    car.body.y,
                    car.body.z
                );
            }
            assert!(collected, "{hz} Hz {model}: never collected the first gate");
            assert!(
                settled,
                "{hz} Hz {model}: must also settle upright after collection"
            );
        }
    }
}

#[test]
fn sideways_upright_landings_turn_back_to_the_gate_without_parking() {
    use nfm_sim::ai::ControllerKind;
    for hz in [21, 120] {
        let definition = straight_nimi_definition(hz);
        for heading in [-105.0_f32, -90.0, -75.0, 75.0, 90.0, 105.0] {
            for half_turn in [false, true] {
                let mut start = Simulation::from_definition(&definition).snapshot();
                start.cars[0].body.x = 100_000.0;
                let car = &mut start.cars[1];
                let tilt = if half_turn { 180.0 } else { 0.0 };
                car.body.x = 0.0;
                car.body.z = 0.0;
                car.body.y = 250.0 - f32::from(i16::try_from(car.body.geometry.grat).unwrap());
                car.body.xz = heading - tilt;
                car.body.xy = tilt;
                car.body.zy = tilt;
                car.physics.pxy = tilt;
                car.physics.pzy = tilt;
                car.physics.speed = 20.0;
                car.physics
                    .scx
                    .fill(if heading > 0.0 { -20.0 } else { 20.0 });
                car.physics.scz.fill(0.0);
                car.physics.scy.fill(0.0);
                car.physics.power = 98.0;
                car.physics.xtpower = 210;
                car.physics.wtouch = true;
                car.physics.mtouch = true;
                car.physics.trcnt = 10;
                let (mut sim, mut replay) = initial_pair(&definition, start);
                let mut collected = false;
                for tick in 1..=hz * 6 {
                    sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
                        inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
                    }])
                    .unwrap();
                    replay.step([Input::NEUTRAL]).unwrap();
                    let state = sim.snapshot();
                    assert!(
                        state == replay.snapshot(),
                        "{hz} Hz heading={heading} half_turn={half_turn}: rollback differs"
                    );
                    let car = &state.cars[1];
                    assert_ne!(
                        car.ai.as_ref().unwrap().controller(),
                        Some(ControllerKind::Recovery),
                        "{hz} Hz heading={heading} half_turn={half_turn} tick={tick}: empty-road turn stalled"
                    );
                    if car.progress.next_checkpoint != 0 {
                        collected = true;
                        break;
                    }
                }
                assert!(
                    collected,
                    "{hz} Hz heading={heading} half_turn={half_turn}: failed to turn through the gate"
                );
            }
        }
    }
}

#[test]
fn recorded_nimi_landing_rejoins_without_waiting_for_stall_recovery() {
    let recorded: VehicleSample =
        toml::from_str(include_str!("fixtures/nimi-stage7-landing.toml")).unwrap();
    let provenance = recorded.provenance();
    let definition = RaceOptions {
        stage: "7".into(),
        cars: vec!["2000tornados".into(), "nimi".into()],
        bots: 1,
        tick_hz: recorded.hz,
        ai: vec![Profile::advanced_racer()],
        ..Default::default()
    }
    .load(PlayerCount::new(1).unwrap())
    .unwrap();
    let mut start = Simulation::from_definition(&definition).snapshot();
    start.cars[0].body.x = 1_000_000.0;
    recorded.apply(&mut start, 1);
    // Fresh AI and integration memory isolate the physical landing from the
    // old decision history. The fixture preserves all source drivetrain channels.
    let (mut sim, mut replay) = initial_pair(&definition, start);
    let mut collected = false;
    for tick in 1..=recorded.hz * 6 {
        sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
            inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
        }])
        .unwrap();
        replay.step([Input::NEUTRAL]).unwrap();
        let state = sim.snapshot();
        assert!(
            state == replay.snapshot(),
            "{provenance} tick {tick}: recorded landing rollback differs"
        );
        let car = &state.cars[1];
        assert_ne!(
            car.ai.as_ref().unwrap().controller(),
            Some(nfm_sim::ai::ControllerKind::Recovery),
            "tick {tick}: safe landing degenerated into a parking trap"
        );
        assert_eq!(
            car.physics.hitmag, 0,
            "{provenance} tick {tick}: rejoining caused damage"
        );
        if car.progress.next_checkpoint != 0 {
            println!(
                "RECORDED_REJOIN,{:.3},{}",
                f64::from(tick) / f64::from(recorded.hz),
                provenance
            );
            collected = true;
            break;
        }
    }
    assert!(
        collected,
        "recorded landing must resume racing through its checkpoint"
    );
}

fn straight_nimi_definition(hz: u32) -> RaceDefinition {
    use nfm_sim::race::{Axis, Checkpoint, Track};
    let base = RaceOptions {
        stage: "7".into(),
        cars: vec!["2000tornados".into(), "nimi".into()],
        bots: 1,
        tick_hz: hz,
        ..Default::default()
    }
    .load(PlayerCount::new(1).unwrap())
    .unwrap();
    let mut profile = Profile::advanced_racer();
    profile.goals.retain(|goal| matches!(goal, Goal::Race(_)));
    RaceDefinition::new(
        Track {
            trackers: vec![],
            route: vec![],
            checkpoints: vec![
                Checkpoint {
                    x: 0,
                    y: 250,
                    z: 8000,
                    axis: Axis::Z,
                },
                Checkpoint {
                    x: 0,
                    y: 250,
                    z: -8000,
                    axis: Axis::Z,
                },
            ],
            ..Default::default()
        },
        base.cars().to_vec(),
        0,
    )
    .unwrap()
    .with_bots(1)
    .unwrap()
    .with_ai_profiles(&[profile])
    .unwrap()
    .with_tick_hz(hz)
    .unwrap()
}

#[test]
#[ignore = "trace a clear displaced pillar approach, including selected route and applied inputs"]
fn report_displaced_pillar_contact() {
    use std::fmt::Write;
    let hz = 120;
    let def = pillar_definition(hz);
    let start = pillar_start(&def, -100.0, 120.0);
    let (mut sim, _) = initial_pair(&def, start);
    let mut csv = String::from("tick,x,z,yaw,speed,input,damage,wall\n");
    let mut states = String::new();
    let mut reported_contact = false;
    for tick in 1..=hz * 8 {
        sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
            inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
        }])
        .unwrap();
        let snapshot = sim.snapshot();
        let car = &snapshot.cars[1];
        writeln!(
            csv,
            "{tick},{},{},{},{},{},{},{}",
            car.body.x,
            car.body.z,
            car.body.xz,
            car.physics.speed,
            sim.simulation().last_inputs()[1].bits(),
            car.physics.hitmag,
            car.touching_wall()
        )
        .unwrap();
        writeln!(states, "tick={tick} {:?}", car.ai).unwrap();
        if !reported_contact && car.physics.hitmag > 0 {
            reported_contact = true;
            println!(
                "first contact tick={tick} pos={:?} yaw={} damage={}",
                car.world_pose().position,
                car.body.xz,
                car.physics.hitmag
            );
        }
        if car.body.x < -12000.0 {
            println!("escaped tick={tick} damage={}", car.physics.hitmag);
            break;
        }
    }
    std::fs::write(std::env::temp_dir().join("nfm-pillar-contact.csv"), csv).unwrap();
    std::fs::write(
        std::env::temp_dir().join("nfm-pillar-contact-states.txt"),
        states,
    )
    .unwrap();
}

#[test]
fn masheen_sets_up_and_launches_a_vertigo_ambush() {
    use nfm_sim::ai::GoalKind;
    use nfm_sim::race::PlayerId;

    for hz in [21, 120] {
        let definition = RaceOptions {
            stage: "26".into(),
            cars: vec!["2000tornados".into(), "masheen".into()],
            bots: 1,
            tick_hz: hz,
            ai: vec![Profile::advanced_ambusher()],
            ..RaceOptions::default()
        }
        .load(PlayerCount::new(1).unwrap())
        .unwrap();
        let grounded = |player: (f32, f32, f32), bot: (f32, f32, f32)| {
            let mut start = Simulation::from_definition(&definition).snapshot();
            for (car, (x, z, yaw)) in start.cars.iter_mut().zip([player, bot]) {
                car.body.x = x;
                car.body.z = z;
                car.body.xz = yaw;
                car.body.y = 250.0 - f32::from(i16::try_from(car.body.geometry.grat).unwrap());
                car.physics.mtouch = true;
                car.physics.wtouch = true;
                car.physics.xtpower = 210;
            }
            start
        };
        // The player is beyond the first gate but out of attack range. Use a
        // position on the opening straight, before Masheen gets to the turn.
        let mut start = grounded((0.0, 54_900.0, 270.0), (0.0, 42_000.0, 0.0));
        start.cars[0].progress.next_checkpoint = 1;
        let (mut sim, mut replay) = initial_pair(&definition, start);
        for _ in 0..12 * hz {
            sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
                inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
            }])
            .unwrap();
            replay.step([Input::NEUTRAL]).unwrap();
        }
        let state = sim.snapshot();
        assert_eq!(state, replay.snapshot());
        let bot = &state.cars[1];
        assert_eq!(
            bot.ai.as_ref().unwrap().goal(),
            Some(GoalKind::Ambush(PlayerId(0)))
        );
        assert!(
            (bot.body.x + 14_000.0).hypot(bot.body.z - 48_000.0) <= 350.0
                && bot.physics.speed.abs() < 2.0,
            "{hz} Hz: x={} z={} speed={}",
            bot.body.x,
            bot.body.z,
            bot.physics.speed
        );
        // At the other opening trap, meet a player moving toward the car.
        let mut start = grounded((-5600.0, 3000.0, 0.0), (-5600.0, 8000.0, 180.0));
        let player = &mut start.cars[0];
        player.progress.next_checkpoint = 2;
        player.physics.speed = 65.0;
        player.physics.scz.fill(65.0);
        let (mut sim, mut replay) = initial_pair(&definition, start);
        let mut attacked = false;
        for _ in 0..4 * hz {
            sim.apply(vec![ggrs::GgrsRequest::AdvanceFrame {
                inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
            }])
            .unwrap();
            replay.step([Input::NEUTRAL]).unwrap();
            let state = sim.snapshot();
            attacked |=
                state.cars[1].ai.as_ref().unwrap().goal() == Some(GoalKind::Combat(PlayerId(0)));
            if state.cars[0].progress.last_collision.is_some() {
                break;
            }
        }
        let state = sim.snapshot();
        assert_eq!(state, replay.snapshot());
        assert!(attacked, "{hz} Hz: Masheen must launch at the player");
        assert!(
            state.cars[0].progress.last_collision.is_some(),
            "{hz} Hz: Masheen must reach the player. bot=({}, {})",
            state.cars[1].body.x,
            state.cars[1].body.z
        );
    }
}
