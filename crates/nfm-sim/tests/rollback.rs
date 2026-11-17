use nfm_sim::{
    input::Input,
    race::{Simulation, Track},
    rollback::{RollbackError, SyncTest},
};
fn input(bits: u8) -> Input {
    Input::from_bits(bits).unwrap()
}
fn controls(frame: u32) -> [Input; 2] {
    [
        input(if frame % 170 < 120 { 1 } else { 2 } | if frame % 300 > 210 { 4 } else { 0 }),
        input(u8::from(frame % 190 < 150) | if frame % 120 > 70 { 8 } else { 0 }),
    ]
}
#[test]
fn ggrs_save_load_replays_exactly() {
    let mut reference = Simulation::default();
    let mut session = SyncTest::new(Simulation::default()).unwrap();
    for frame in 0..1000 {
        reference.step(controls(frame));
        session.step(controls(frame)).unwrap();
        assert_eq!(session.snapshot(), reference.snapshot());
    }
    assert!(session.state.rollbacks > 0);
    assert!(session.state.replayed_frames > 0);
}
#[test]
fn malformed_rosters_do_not_mutate_replay_state() {
    let mut session = SyncTest::new(Simulation::default()).unwrap();
    let before = session.snapshot();
    assert!(matches!(
        session.step([input(1)]),
        Err(RollbackError::InvalidRoster)
    ));
    assert_eq!(session.snapshot(), before);
}
#[test]
fn repeated_runs_match_every_frame_and_all_values_remain_finite() {
    let mut a = Simulation::default();
    let mut b = Simulation::default();
    for frame in 0..3000 {
        a.step(controls(frame));
        b.step(controls(frame));
        let state = a.snapshot();
        assert_eq!(state, b.snapshot());
        for car in state.cars {
            assert!(car.physics.speed.is_finite());
            assert!(car.physics.power.is_finite());
            assert!(
                car.physics
                    .scx
                    .iter()
                    .chain(&car.physics.scy)
                    .chain(&car.physics.scz)
                    .all(|v| v.is_finite())
            );
        }
    }
}
#[test]
fn complete_a_race_without_a_renderer() {
    use nfm_sim::race::{Axis, Checkpoint};
    let track = Track {
        trackers: vec![],
        laps: 1,
        checkpoints: vec![Checkpoint {
            x: -300,
            z: 1000,
            axis: Axis::Z,
            y: 250,
        }],
        ..Track::default()
    };
    let mut sim = Simulation::new(track);
    for _ in 0..150 {
        sim.step([input(1), input(0)]);
    }
    let car = &sim.snapshot().cars[0];
    assert_eq!(car.progress.completed_laps, 1);
    assert!(car.progress.finished_at.is_some());
}
#[test]
fn canonical_replay_fingerprint() {
    // v108 hashes per-car collision history. Pin all eight option combinations;
    // independent Java phase fixtures qualify the source motion separately.
    let mut actual = Vec::new();
    let mut expected_digests = Vec::new();
    for (experimental_scaling, java_bug_fixes, contact_history, expected) in [
        (false, false, false, 6_464_641_082_171_798_425),
        (false, false, true, 9_895_492_902_556_184_054),
        (false, true, false, 13_238_042_437_379_541_236),
        (false, true, true, 14_213_732_758_579_560_646),
        (true, false, false, 3_188_973_278_089_288_879),
        (true, false, true, 5_636_620_705_807_567_013),
        (true, true, false, 5_495_308_630_672_441_393),
        (true, true, true, 336_843_658_049_340_840),
    ] {
        let definition =
            nfm_sim::definition::RaceDefinition::practice(nfm_sim::roster::PlayerCount::default())
                .with_experimental_scaling(experimental_scaling)
                .with_scheduled_roughness(false)
                .with_contact_history(contact_history)
                .with_java_bug_fixes(java_bug_fixes)
                .with_tick_hz(120)
                .unwrap();
        let mut simulation = Simulation::from_definition(&definition);
        for frame in 0..2000 {
            simulation.step(controls(frame));
        }
        actual.push(simulation.snapshot().digest());
        expected_digests.push(expected);
    }
    assert_eq!(
        actual, expected_digests,
        "canonical replay encoding changed"
    );
}

#[test]
fn rollback_restores_wall_damage_and_geometry() {
    let track = Track {
        trackers: vec![nfm_sim::legacy_physics::Tracker {
            source_object: None,
            x: 0,
            y: 0,
            z: 8000,
            radx: 2000,
            rady: 1000,
            radz: 100,
            xy: 0,
            zy: 90,
            skid: 0,
            damage: 3,
            notwall: false,
        }],
        ..Track::default()
    };
    // The frame-indexed control script is a six-second scenario at 30 Hz.
    let definition = nfm_sim::definition::RaceDefinition::new(
        track,
        vec![nfm_sim::car::CarDefinition::tornado(); 2],
        0,
    )
    .unwrap()
    .with_tick_hz(30)
    .unwrap();
    let mut reference = Simulation::from_definition(&definition);
    let mut session = SyncTest::new(Simulation::from_definition(&definition)).unwrap();
    let controls = |frame| {
        if frame < 70 {
            [input(1), input(1)]
        } else {
            [input(5), input(9)]
        }
    };
    let mut damaged = false;
    for frame in 0..180 {
        reference.step(controls(frame));
        session.step(controls(frame)).unwrap();
        damaged |= reference
            .snapshot()
            .cars
            .iter()
            .any(|car| car.physics.hitmag > 0);
    }
    assert!(
        damaged,
        "scenario must exercise actual collision deformation"
    );
    assert_eq!(session.snapshot(), reference.snapshot());
}

#[test]
fn experimental_scaling_replays_every_tick_and_is_distinct_from_baseline() {
    use nfm_sim::{definition::RaceDefinition, roster::PlayerCount};
    for hz in [21, 120, 240] {
        let base = RaceDefinition::practice(PlayerCount::new(2).unwrap())
            .with_tick_hz(hz)
            .unwrap();
        let mut fingerprints = Vec::new();
        for enabled in [false, true] {
            let definition = base.clone().with_experimental_scaling(enabled);
            let mut reference = Simulation::from_definition(&definition);
            let mut replay = SyncTest::new(Simulation::from_definition(&definition)).unwrap();
            for frame in 0..hz * 4 {
                reference.step(controls(frame));
                replay.step(controls(frame)).unwrap();
                assert_eq!(reference.snapshot(), replay.snapshot());
            }
            assert!(replay.state.rollbacks > 0);
            fingerprints.push(reference.snapshot().digest());
        }
        assert_ne!(
            fingerprints[0], fingerprints[1],
            "flag must exercise real physics at {hz} Hz"
        );
    }
}

#[test]
fn wheel_pair_motion_replays_every_tick_at_each_rate() {
    use nfm_sim::{definition::RaceDefinition, roster::PlayerCount};
    for hz in [21, 120, 240] {
        let base = RaceDefinition::practice(PlayerCount::new(2).unwrap())
            .with_tick_hz(hz)
            .unwrap();
        assert!(base.contact_history());
        let comparison = base.clone().with_contact_history(false);
        assert_ne!(base.fingerprint(), comparison.fingerprint());
        let definition = base;
        let mut reference = Simulation::from_definition(&definition);
        let mut replay = SyncTest::new(Simulation::from_definition(&definition)).unwrap();
        for frame in 0..hz * 4 {
            reference.step(controls(frame));
            replay.step(controls(frame)).unwrap();
            assert_eq!(reference.snapshot(), replay.snapshot());
        }
        assert!(replay.state.rollbacks > 0);
    }
}
