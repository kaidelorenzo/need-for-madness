use nfm_sim::{
    input::Input,
    race::{Simulation, Track},
    rollback::{RollbackError, SyncTest, prediction_window},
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
fn prediction_window_stays_below_ggrs_queue_capacity_at_every_rate() {
    for hz in 30..=240 {
        let frames = prediction_window(hz);
        assert!((8..=60).contains(&frames));
        assert!((f64::from(u32::try_from(frames).unwrap()) / f64::from(hz) - 0.25).abs() < 0.025);
    }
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
fn practice_driver_completes_the_default_three_lap_race() {
    let track = Track::default();
    let mut simulation = Simulation::default();
    for _ in 0..6000 {
        let state = simulation.snapshot();
        let inputs = (0..state.cars.len())
            .map(|id| nfm_sim::race::practice_input(&state, &track, id))
            .collect::<Vec<_>>();
        simulation.step(inputs);
        if simulation
            .snapshot()
            .cars
            .iter()
            .all(|c| c.progress.finished_at.is_some())
        {
            return;
        }
    }
    panic!("practice race did not finish: {:?}", simulation.snapshot());
}
#[test]
fn canonical_replay_fingerprint() {
    let mut simulation = Simulation::default();
    for frame in 0..2000 {
        simulation.step(controls(frame));
    }
    assert_eq!(
        simulation.snapshot().digest(),
        1_221_890_063_198_756_850,
        "canonical replay changed"
    );
}

#[test]
fn rollback_restores_wall_damage_and_geometry() {
    let track = Track {
        trackers: vec![nfm_sim::legacy_physics::Tracker {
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
    let mut reference = Simulation::new(track.clone());
    let mut session = SyncTest::new(Simulation::new(track)).unwrap();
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
