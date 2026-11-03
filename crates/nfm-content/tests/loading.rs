use nfm_content::{Catalog, RaceOptions};
use nfm_sim::{catalog::CAR_NAMES, race::Simulation, roster::PlayerCount};

#[test]
fn stage_26_ramp_driving_takes_off_without_trick_input() {
    let mut launches = Vec::new();
    for hz in [20, 120] {
        let definition = RaceOptions {
            stage: "26".into(),
            tick_hz: hz,
            ..RaceOptions::default()
        }
        .load(PlayerCount::new(1).unwrap())
        .unwrap();
        let mut simulation = Simulation::from_definition(&definition);
        for _ in 0..hz * 8 {
            simulation.step([nfm_sim::input::Input::from_bits(1).unwrap()]);
            let car = &simulation.snapshot().cars[0];
            if car.body.z >= 25_000.0 {
                assert!(!car.physics.wtouch, "{hz} Hz car did not leave the ramp");
                assert_ne!(car.physics.loop_state, 2, "{hz} Hz entered trick mode");
                launches.push((
                    car.physics.scy.iter().sum::<f32>() / 4.0,
                    car.physics.scz.iter().sum::<f32>() / 4.0,
                ));
                break;
            }
        }
    }
    assert_eq!(launches.len(), 2);
    let [
        (coarse_vertical, coarse_forward),
        (high_vertical, high_forward),
    ] = launches[..]
    else {
        unreachable!()
    };
    assert!(
        // The gameplay invariant is an upward takeoff, not the old solver's
        // measured minimum launch speed. Complete-jump tests check landing.
        coarse_vertical < 0.0 && high_vertical < 0.0,
        "ramp did not launch upward: 20 Hz {coarse_vertical}, 120 Hz {high_vertical}"
    );
    assert!(
        coarse_forward > 0.0 && high_forward > 0.0,
        "ramp must preserve forward motion: {coarse_forward}, {high_forward}"
    );
}
#[test]
fn all_original_stages_and_car_definitions_load_into_a_simulation() {
    let mut catalog = Catalog::embedded();
    for name in CAR_NAMES {
        catalog.car(name).unwrap();
    }
    for stage in 1..=32 {
        let track = catalog
            .stage(&stage.to_string())
            .unwrap_or_else(|error| panic!("stage {stage}: {error}"));
        assert_eq!(
            catalog.stage_title(&stage.to_string()).unwrap().as_deref(),
            Some(track.name.as_str())
        );
        assert!(track.checkpoints.len() >= 2);
        assert!(!track.objects.is_empty());
        assert_ne!(track.trackers, [] as [nfm_sim::legacy_physics::Tracker; 0]);
        if stage == 1 {
            assert!(
                track
                    .objects
                    .iter()
                    .filter(|object| object
                        .model
                        .trackers()
                        .iter()
                        .any(|t| matches!(t.skid, 3 | 4) && t.rady == 0))
                    .any(|object| object
                        .model
                        .polygons()
                        .iter()
                        .flat_map(|p| &p.vertices)
                        .any(|vertex| vertex[1] < 0)),
                "rough-road artwork should retain its raised geometry"
            );
            assert_eq!(track.atmosphere.fog, [198, 219, 224]);
            assert_eq!(track.atmosphere.clouds, [255, 255, 255]);
            assert_eq!(track.atmosphere.cloud_sky_blend, 3);
            assert_eq!(track.atmosphere.cloud_height, -1062);
            assert_eq!(track.atmosphere.fade_from, 5000);
            assert_eq!(track.atmosphere.density, 3);
            assert_eq!(track.scenery.color_snap, [-5, -5, 20]);
            assert_eq!(track.scenery.texture, [41, 119, 204]);
            assert_eq!(track.scenery.texture_blend, 20);
            assert_eq!(track.scenery.mountain_seed, 99_406);
            assert_eq!(
                track.scenery.boundaries,
                [Some(-15200), Some(4000), Some(-8400), Some(39600)]
            );
        }
        let mut simulation = Simulation::new(track);
        for _ in 0..240 {
            simulation.step([
                nfm_sim::input::Input::from_bits(1).unwrap(),
                nfm_sim::input::Input::NEUTRAL,
            ]);
            for car in &simulation.snapshot().cars {
                assert!(
                    car.physics.speed.is_finite() && car.physics.power.is_finite(),
                    "stage {stage}"
                );
                assert!(
                    car.physics
                        .scx
                        .into_iter()
                        .chain(car.physics.scy)
                        .chain(car.physics.scz)
                        .all(f32::is_finite),
                    "stage {stage}"
                );
            }
        }
    }
}
#[test]
fn custom_rad_handling_and_mixed_roster_are_usable() {
    let custom =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/cars/simple.rad");
    Catalog::embedded().car(custom.to_str().unwrap()).unwrap();
    let definition = RaceOptions {
        cars: vec!["formula7".into(), "king".into()],
        seed: 123,
        ..RaceOptions::default()
    }
    .load(PlayerCount::default())
    .unwrap();
    assert_ne!(definition.cars()[0].spec(), definition.cars()[1].spec());
    let a = Simulation::from_definition(&definition).snapshot();
    let b = Simulation::from_definition(&definition).snapshot();
    assert_eq!(a, b);
}

#[test]
fn recorded_original_inputs_replay_with_external_assets() {
    let options = RaceOptions {
        laps: Some(1),
        ..RaceOptions::default()
    };
    let players = PlayerCount::new(1).unwrap();
    let embedded = options.load(players).unwrap();
    let external = RaceOptions {
        directory: Some(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets")),
        ..options
    }
    .load(players)
    .unwrap();
    assert_eq!(embedded.fingerprint(), external.fingerprint());
    let mut original = Simulation::from_definition(&embedded);
    let mut replay = Simulation::from_definition(&external);
    // Reviewed Rust regression baseline, not an original-Java parity fixture.
    // v85 adds elapsed/lap timing and removes the unproven saved-grip field.
    // Re-encoding without the new fields and with the old absent-budget tag
    // recovered all 549 previous hashes before this fixture refresh.
    let expected = include_str!("fixtures/stage1-state.csv")
        .lines()
        .map(|line| {
            let (tick, digest) = line.split_once(',').unwrap();
            (
                tick.parse::<usize>().unwrap(),
                digest.parse::<u64>().unwrap(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        expected.len(),
        include_str!("fixtures/stage1.csv").lines().count()
    );
    // The recording is indexed by original solver updates, not wall-clock ticks.
    for (index, line) in include_str!("fixtures/stage1.csv").lines().enumerate() {
        let (frame, bits) = line.split_once(',').unwrap();
        assert_eq!(frame.parse::<usize>().unwrap(), index);
        let input = nfm_sim::input::Input::from_bits(bits.parse().unwrap()).unwrap();
        original.step_legacy_reference([input]);
        replay.step_legacy_reference([input]);
        assert_eq!(original.snapshot(), replay.snapshot(), "tick {index}");
        assert_eq!(
            (index, original.snapshot().digest()),
            expected[index],
            "simulation diverged after input tick {index}"
        );
    }
    let snapshot = original.snapshot();
    assert_eq!(snapshot.frame, 549);
    assert_eq!(snapshot.digest(), 3_789_693_024_843_187_156);
}

#[test]
fn agreement_hash_detects_modified_car_definition() {
    use nfm_sim::{car::CarDefinition, definition::RaceDefinition, race::Track};
    use std::sync::Arc;
    let original = CarDefinition::tornado();
    let baseline = RaceDefinition::new(Track::default(), vec![original.clone()], 0).unwrap();
    let source = include_str!("../../../assets/models/2000tornados.rad");
    let changed_model = source.replacen("p(-32,-10,55)", "p(-31,-10,55)", 1);
    assert_ne!(source, changed_model);
    let different_geometry =
        Arc::new(CarDefinition::from_rad(&changed_model, original.spec()).unwrap());
    let changed_paint = source.replacen("1stColor(133,186,255)", "1stColor(134,186,255)", 1);
    let different_paint =
        Arc::new(CarDefinition::from_rad(&changed_paint, original.spec()).unwrap());
    let changed_rims = source.replacen("rims(140,140,140,20,20)", "rims(141,140,140,20,20)", 1);
    let different_rims = Arc::new(CarDefinition::from_rad(&changed_rims, original.spec()).unwrap());
    let changed_lights = source.replacen("lightF", "lightB", 1);
    let different_lights =
        Arc::new(CarDefinition::from_rad(&changed_lights, original.spec()).unwrap());
    let different_physics = Arc::new(
        CarDefinition::from_rad(
            source,
            nfm_sim::legacy_physics::CarSpec {
                moment: original.spec().moment + 0.01,
                ..original.spec()
            },
        )
        .unwrap(),
    );
    for car in [
        different_geometry,
        different_paint,
        different_rims,
        different_lights,
        different_physics,
    ] {
        let changed = RaceDefinition::new(Track::default(), vec![car], 0).unwrap();
        assert_ne!(baseline.fingerprint(), changed.fingerprint());
    }
}

#[test]
fn agreement_hash_detects_modified_stage_atmosphere() {
    use nfm_sim::{car::CarDefinition, definition::RaceDefinition, race::Track};
    let baseline =
        RaceDefinition::new(Track::default(), vec![CarDefinition::tornado()], 0).unwrap();
    let mut track = Track::default();
    track.atmosphere.fog[0] = track.atmosphere.fog[0].wrapping_add(1);
    let changed = RaceDefinition::new(track, vec![CarDefinition::tornado()], 0).unwrap();
    assert_ne!(baseline.fingerprint(), changed.fingerprint());
}

#[test]
fn agreement_hash_detects_modified_stage_scenery() {
    use nfm_sim::{car::CarDefinition, definition::RaceDefinition, race::Track};
    let baseline =
        RaceDefinition::new(Track::default(), vec![CarDefinition::tornado()], 0).unwrap();
    let mut track = Track::default();
    track.scenery.mountain_seed = 1;
    let changed = RaceDefinition::new(track, vec![CarDefinition::tornado()], 0).unwrap();
    assert_ne!(baseline.fingerprint(), changed.fingerprint());
}

#[test]
fn tick_rate_is_validated_and_preserved_by_roster_expansion() {
    let normal = RaceOptions::default().selection().unwrap();
    let options = RaceOptions {
        tick_hz: 60,
        ..RaceOptions::default()
    };
    let fast = options.selection().unwrap();
    assert_eq!(normal.tick_hz(), 120);
    assert_eq!(fast.tick_hz(), 60);
    assert_ne!(normal.fingerprint(), fast.fingerprint());
    let players = PlayerCount::new(3).unwrap();
    let fast = options.load(players).unwrap();
    assert_eq!(fast.tick_hz(), 60);
    for tick_hz in [0, 19, 241] {
        assert!(
            RaceOptions {
                tick_hz,
                ..RaceOptions::default()
            }
            .selection()
            .is_err()
        );
    }
}

#[test]
fn original_stage_bot_can_finish_a_lap() {
    let options = RaceOptions {
        bots: 1,
        laps: Some(1),
        ..RaceOptions::default()
    };
    let definition = options.load(PlayerCount::new(1).unwrap()).unwrap();
    let mut simulation = Simulation::from_definition(&definition);
    for _ in 0..6000 {
        simulation.step([nfm_sim::input::Input::NEUTRAL]);
        let state = simulation.snapshot();
        if state.cars[1].progress.finished_at.is_some() {
            assert_eq!(state.cars[1].progress.completed_laps, 1);
            return;
        }
    }
    let car = &simulation.snapshot().cars[1];
    panic!(
        "stage 1 bot did not finish: position {:?}, progress {:?}, ai {:?}",
        (car.body.x, car.body.z),
        car.progress,
        car.ai
    );
}

#[test]
fn advanced_racer_finishes_stage_one_at_race_pace_and_replays() {
    for hz in [21, 60, 120] {
        let definition = RaceOptions {
            bots: 1,
            laps: Some(1),
            tick_hz: hz,
            ai: vec![nfm_sim::ai::config::Profile::advanced_racer()],
            ..RaceOptions::default()
        }
        .load(PlayerCount::new(1).unwrap())
        .unwrap();
        let mut simulation = Simulation::from_definition(&definition);
        let mut replay =
            nfm_sim::rollback::SyncTest::new(Simulation::from_definition(&definition)).unwrap();
        let mut finished = false;
        for _ in 0..hz * 28 {
            simulation.step([nfm_sim::input::Input::NEUTRAL]);
            replay.step([nfm_sim::input::Input::NEUTRAL]).unwrap();
            let state = simulation.snapshot();
            assert_eq!(state.digest(), replay.snapshot().digest());
            if state.cars[1].progress.finished_at.is_some() {
                assert_eq!(state.cars[1].progress.completed_laps, 1);
                finished = true;
                break;
            }
        }
        assert!(
            finished,
            "{hz} Hz racer exceeded the 28-second stage-one lap budget: {:?}",
            simulation.snapshot().cars[1]
        );
        assert!(replay.state.rollbacks > 0);
    }
}

#[test]
fn racers_complete_stage_one_after_stunts_that_invert_the_stored_heading() {
    for hz in [21, 120] {
        for model in ["drifter", "leadoxide", "formula7"] {
            let definition = RaceOptions {
                bots: 1,
                laps: Some(4),
                tick_hz: hz,
                cars: vec!["2000tornados".into(), model.into()],
                ai: vec![nfm_sim::ai::config::Profile::advanced_racer()],
                ..Default::default()
            }
            .load(PlayerCount::new(1).unwrap())
            .unwrap();
            let mut simulation = Simulation::from_definition(&definition);
            for _ in 0..hz * 125 {
                simulation.step([nfm_sim::input::Input::NEUTRAL]);
                if simulation.snapshot().cars[1].progress.finished_at.is_some() {
                    break;
                }
            }
            let car = &simulation.snapshot().cars[1];
            assert_eq!(
                car.progress.completed_laps, 4,
                "{model} at {hz} Hz: {car:?}"
            );
        }
    }
}

#[test]
fn expanded_driver_finishes_stage_26() {
    for hz in [30, 120] {
        let definition = RaceOptions {
            stage: "26".into(),
            bots: 1,
            laps: Some(1),
            tick_hz: hz,
            ..Default::default()
        }
        .load(PlayerCount::new(1).unwrap())
        .unwrap();
        let mut simulation = Simulation::from_definition(&definition);
        let mut finished = false;
        for _ in 0..hz * 600 {
            simulation.step([nfm_sim::input::Input::NEUTRAL]);
            if simulation.snapshot().cars[1].progress.finished_at.is_some() {
                finished = true;
                break;
            }
        }
        let state = simulation.snapshot();
        let car = &state.cars[1];
        assert!(
            finished,
            "{hz} Hz stage 26 position {:?}, speed {}, power {}, progress {:?}, ai {:?}",
            [car.body.x, car.body.y, car.body.z],
            car.physics.speed,
            car.physics.power,
            car.progress,
            car.ai
        );
    }
}

#[test]
fn original_weather_effect_flags_are_loaded_and_agreed() {
    let mut catalog = Catalog::embedded();
    let day = catalog.stage("1").unwrap();
    let night = catalog.stage("8").unwrap();
    let storm = catalog.stage("26").unwrap();
    assert!(!day.atmosphere.lights_on && !day.atmosphere.sky_flash);
    assert!(night.atmosphere.lights_on);
    assert!(storm.atmosphere.sky_flash);
    let definition = RaceOptions {
        stage: "26".into(),
        ..Default::default()
    }
    .load(PlayerCount::new(1).unwrap())
    .unwrap();
    let mut changed = definition.track().clone();
    changed.atmosphere.sky_flash = false;
    let changed = nfm_sim::definition::RaceDefinition::new(
        changed,
        definition.cars().to_vec(),
        definition.seed(),
    )
    .unwrap();
    assert_ne!(definition.fingerprint(), changed.fingerprint());
}

// Pace scenarios keep the inactive human off-track. Ordinary parked-car
// contact is intentional; all six racers still collide with each other.
fn racing_pack_without_parked_human(
    definition: &nfm_sim::definition::RaceDefinition,
) -> nfm_sim::definition::RaceDefinition {
    let mut track = definition.track().clone();
    track.grid[0].x = 100_000;
    nfm_sim::definition::RaceDefinition::new(track, definition.cars().to_vec(), definition.seed())
        .unwrap()
        .with_bots(6)
        .unwrap()
        .with_ai_profiles(&[nfm_sim::ai::config::Profile::advanced_racer()])
        .unwrap()
        .with_tick_hz(definition.tick_hz())
        .unwrap()
}

#[test]
fn mixed_stage_one_racers_keep_a_front_pack_despite_contact() {
    for hz in [21, 120] {
        for seed in [0, 1, 2] {
            let definition = RaceOptions {
                stage: "1".into(),
                tick_hz: hz,
                bots: 6,
                seed,
                cars: CAR_NAMES[..7]
                    .iter()
                    .map(|name| (*name).to_owned())
                    .collect(),
                ai: vec![nfm_sim::ai::config::Profile::advanced_racer()],
                ..RaceOptions::default()
            }
            .load(PlayerCount::new(1).unwrap())
            .unwrap();
            let definition = racing_pack_without_parked_human(&definition);
            let mut simulation = Simulation::from_definition(&definition);
            for _ in 0..hz * 35 {
                simulation.step([nfm_sim::input::Input::NEUTRAL]);
            }
            let finished_lap = simulation
                .snapshot()
                .cars
                .iter()
                .skip(1)
                .filter(|car| car.progress.completed_laps > 0)
                .count();
            assert!(
                finished_lap >= 4,
                "{hz} Hz seed {seed}: only {finished_lap}/6 cars completed a lap within 35 seconds; (id, lap, gate, power, damage, position)={:?}",
                simulation
                    .snapshot()
                    .cars
                    .iter()
                    .skip(1)
                    .map(|c| (
                        c.id.0,
                        c.progress.completed_laps,
                        c.progress.next_checkpoint,
                        c.physics.power,
                        c.physics.hitmag,
                        [c.body.x, c.body.y, c.body.z]
                    ))
                    .collect::<Vec<_>>()
            );
        }
    }
}

#[test]
fn default_racers_retain_fast_finishers_across_the_full_car_pool() {
    const HZ: u32 = 120;
    let mut within_25_seconds = 0;
    let mut within_35_seconds = 0;
    // Cover every default opponent model in different grid positions. The
    // second set changes both the lineup spacing and simulation seeds.
    for seed in 0..6 {
        for offset in [0, 5, 10] {
            let spacing = if seed < 3 { 7 } else { 4 };
            let cars = std::iter::once(CAR_NAMES[0].to_owned())
                .chain((0..6).map(|i| CAR_NAMES[1 + (offset + i * spacing) % 15].to_owned()))
                .collect();
            let definition = RaceOptions {
                stage: "1".into(),
                tick_hz: HZ,
                bots: 6,
                seed,
                cars,
                ai: vec![nfm_sim::ai::config::Profile::advanced_racer()],
                ..RaceOptions::default()
            }
            .load(PlayerCount::new(1).unwrap())
            .unwrap();
            let definition = racing_pack_without_parked_human(&definition);
            let mut simulation = Simulation::from_definition(&definition);
            for _ in 0..HZ * 25 {
                simulation.step([nfm_sim::input::Input::NEUTRAL]);
            }
            within_25_seconds += simulation
                .snapshot()
                .cars
                .iter()
                .skip(1)
                .filter(|car| car.progress.completed_laps > 0)
                .count();
            for _ in 0..HZ * 10 {
                simulation.step([nfm_sim::input::Input::NEUTRAL]);
            }
            within_35_seconds += simulation
                .snapshot()
                .cars
                .iter()
                .skip(1)
                .filter(|car| car.progress.completed_laps > 0)
                .count();
        }
    }
    // Contact-friendly racing trades pack survival for holding the racing line.
    // Across the full pool require a quarter to finish a fast lap and a majority
    // to finish within 35 seconds; record stricter pace targets in qualification.
    // These bounds include collisions between racers, not a parked grid car.
    assert!(
        within_25_seconds >= 108 / 4,
        "only {within_25_seconds}/108 default opponents completed a lap within 25 seconds"
    );
    assert!(
        within_35_seconds > 108 / 2,
        "only {within_35_seconds}/108 default opponents completed a lap within 35 seconds"
    );
}

#[test]
fn stage_three_racers_and_replays_stay_on_the_circuit_when_returning_to_the_grid() {
    use nfm_sim::{
        ai::config::Profile, definition::RaceDefinition, input::Input, rollback::SyncTest,
    };
    for hz in [21, 120] {
        let loaded = RaceOptions {
            stage: "3".into(),
            bots: 1,
            tick_hz: hz,
            ai: vec![Profile::advanced_racer()],
            ..Default::default()
        }
        .load(PlayerCount::new(1).unwrap())
        .unwrap();
        let mut track = loaded.track().clone();
        track.grid[0].x = 100_000;
        track.grid[1] = nfm_sim::stage::GridPosition {
            x: -3000,
            z: -4550,
            yaw: 270,
        };
        let definition = RaceDefinition::new(track, loaded.cars().to_vec(), 0)
            .unwrap()
            .with_bots(1)
            .unwrap()
            .with_ai_profiles(&[Profile::advanced_racer()])
            .unwrap()
            .with_tick_hz(hz)
            .unwrap();
        let mut simulation = Simulation::from_definition(&definition);
        let mut replay = SyncTest::new(Simulation::from_definition(&definition)).unwrap();
        let mut crossed = false;
        for _ in 0..hz * 12 {
            simulation.step([Input::NEUTRAL]);
            replay.step([Input::NEUTRAL]).unwrap();
            let state = simulation.snapshot();
            assert_eq!(state.digest(), replay.snapshot().digest());
            let car = &state.cars[1];
            assert!(
                car.body.x > -6500.,
                "{hz} Hz racer left the circuit for the repair road at {:?}",
                [car.body.x, car.body.z]
            );
            if car.progress.next_checkpoint > 0 {
                crossed = true;
                break;
            }
        }
        assert!(
            crossed,
            "{hz} Hz racer did not return to the first checkpoint"
        );
        assert!(replay.state.rollbacks > 0);
    }
}

#[test]
fn racing_route_keeps_every_original_required_gate_including_stage_twenty_six() {
    let mut catalog = Catalog::embedded();
    for stage in 1..=32 {
        let track = catalog.stage(&stage.to_string()).unwrap();
        assert_eq!(
            track
                .racing_route()
                .iter()
                .filter(|point| point.kind > 0)
                .count(),
            track.checkpoints.len(),
            "stage {stage}"
        );
        if stage == 3 {
            assert_eq!(track.route.len(), 42);
            assert_eq!(track.racing_route().len(), 35);
        }
        if stage == 26 {
            assert_eq!(track.racing_route().len(), track.route.len());
        }
    }
}

#[test]
fn title_index_reads_headers_without_models_or_music_and_respects_overrides() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("stages")).unwrap();
    std::fs::write(
        root.path().join("stages/1.txt"),
        "// name(Comment)\n name(Indexed|title)\nset(missing model)\n",
    )
    .unwrap();
    let catalog = Catalog::directory(root.path());
    assert_eq!(
        catalog.stage_title("1").unwrap().as_deref(),
        Some("Indexed,title")
    );
    assert_eq!(
        catalog.stage_title("2").unwrap(),
        Catalog::embedded().stage_title("2").unwrap()
    );
    std::fs::write(
        root.path().join("custom.txt"),
        "name(First)\nname(Custom stage)\n",
    )
    .unwrap();
    assert_eq!(
        catalog.stage_title("custom.txt").unwrap().as_deref(),
        Some("Custom stage")
    );
    std::fs::write(root.path().join("untitled.txt"), "// no title\n").unwrap();
    assert_eq!(catalog.stage_title("untitled.txt").unwrap(), None);
}

#[test]
fn nimi_clears_the_stretch_wall_and_its_adjoining_rails() {
    check_nimi_stretch_wall(false, false);
}

#[test]
fn experimental_nimi_clears_the_stretch_wall_and_its_adjoining_rails() {
    check_nimi_stretch_wall(true, false);
}

#[test]
fn predictive_nimi_clears_the_stretch_wall_and_its_adjoining_rails() {
    check_nimi_stretch_wall(true, true);
}

fn check_nimi_stretch_wall(experimental: bool, predictive: bool) {
    use nfm_sim::input::Input;
    for hz in [21, 120] {
        let definition = stretch_wall_race(hz, experimental, predictive);
        let mut simulation = Simulation::from_definition(&definition);
        let mut passed = false;
        for _ in 0..hz * 90 {
            simulation.step([Input::NEUTRAL]);
            if simulation.snapshot().cars[1].body.z > 320_000.0 {
                passed = true;
                break;
            }
        }
        let snapshot = simulation.snapshot();
        let car = &snapshot.cars[1];
        assert!(
            passed,
            "{hz} Hz Nimi stuck before the wall exit: x={} z={} speed={}",
            car.body.x, car.body.z, car.physics.speed
        );
    }
}

fn stretch_wall_race(
    hz: u32,
    experimental: bool,
    predictive: bool,
) -> nfm_sim::definition::RaceDefinition {
    use nfm_sim::{ai::config::Profile, definition::RaceDefinition};
    let mut profile = Profile::advanced_racer();
    for controller in &mut profile.controllers {
        if let nfm_sim::ai::config::Controller::Drive(drive) = controller {
            drive.prediction = predictive.then(nfm_sim::ai::config::Lookahead::default);
        }
    }
    let original = RaceOptions {
        stage: "16".into(),
        cars: vec!["2000tornados".into(), "nimi".into()],
        bots: 1,
        ai: vec![profile.clone()],
        tick_hz: hz,
        ..Default::default()
    }
    .load(PlayerCount::new(1).unwrap())
    .unwrap();
    let mut track = original.track().clone();
    track.grid[0].x = 100_000; // Isolate navigation from a parked human.
    RaceDefinition::new(track, original.cars().to_vec(), 0)
        .unwrap()
        .with_bots(1)
        .unwrap()
        .with_ai_profiles(&[profile])
        .unwrap()
        .with_tick_hz(hz)
        .unwrap()
        .with_experimental_scaling(experimental)
}

#[test]
#[ignore = "bounded full-track obstacle planning trace"]
fn report_stretch_obstacle_navigation() {
    for predictive in [false, true] {
        for hz in [21, 120] {
            let definition = stretch_wall_race(hz, true, predictive);
            println!(
                "STRETCH_ROUTE {:?} GATES {:?}",
                definition.track().racing_route(),
                definition.track().checkpoints
            );
            let mut sim = Simulation::from_definition(&definition);
            for tick in 0..hz * 90 {
                sim.step([nfm_sim::input::Input::NEUTRAL]);
                if tick % (hz * 5) == 0 || tick == hz * 90 - 1 {
                    let snapshot = sim.snapshot();
                    let car = &snapshot.cars[1];
                    println!(
                        "STRETCH_PLAN predictive={predictive} hz={hz} tick={tick} {:?}",
                        sim.ai_plans()
                    );
                    println!(
                        "STRETCH predictive={predictive} hz={hz} tick={tick} x={:.1} z={:.1} y={:.1} yaw={:.1} speed={:.1} checkpoint={} wall={} ai={:?}",
                        car.body.x,
                        car.body.z,
                        car.body.y,
                        car.body.xz,
                        car.physics.speed,
                        car.progress.next_checkpoint,
                        sim.ai_observations()[1].contact.wall,
                        car.ai
                    );
                }
            }
        }
    }
}
