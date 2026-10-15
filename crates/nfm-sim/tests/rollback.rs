use nfm_sim::{
    input::Input,
    race::{Simulation, Track},
    rollback::{HISTORY_FRAMES, RollbackError, Session},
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
fn reordered_late_authority_replays_exactly() {
    let mut reference = Simulation::default();
    let mut session = Session::new(Simulation::default(), 0);
    for frame in 0..1000 {
        reference.step(controls(frame));
        session.advance(controls(frame)[0]).unwrap();
        if frame >= 12 {
            // Groups arrive backwards, with retransmitted duplicates.
            if frame % 4 == 0 {
                for f in (frame - 12..frame - 8).rev() {
                    session.confirm(f, controls(f)).unwrap();
                    session.confirm(f, controls(f)).unwrap();
                }
            }
        }
    }
    for frame in 980..1000 {
        session.confirm(frame, controls(frame)).unwrap();
    }
    assert_eq!(session.snapshot(), reference.snapshot());
    assert!(session.rollbacks > 0);
    assert!(session.replayed_frames > 0);
}
#[test]
fn never_discards_unconfirmed_history() {
    let mut s = Session::new(Simulation::default(), 0);
    for _ in 0..HISTORY_FRAMES {
        s.advance(input(1)).unwrap();
    }
    let before = s.snapshot();
    assert_eq!(s.advance(input(1)), Err(RollbackError::HistoryExhausted));
    assert_eq!(s.snapshot(), before);
}
#[test]
fn reject_conflicting_and_unbounded_authority() {
    let mut s = Session::new(Simulation::default(), 0);
    s.confirm(0, [input(1), input(0)]).unwrap();
    assert_eq!(
        s.confirm(0, [input(2), input(0)]),
        Err(RollbackError::ConflictingAuthority)
    );
    assert_eq!(
        s.confirm(10000, [input(0); 2]),
        Err(RollbackError::AuthorityTooFarAhead)
    );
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
fn future_authority_is_pruned_as_simulation_advances() {
    let mut s = Session::new(Simulation::default(), 0);
    for frame in 0..1000 {
        s.confirm(frame, [input(1), input(0)]).unwrap();
        s.advance(input(1)).unwrap();
        assert_eq!(s.confirmed_through(), Some(frame));
    }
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
    let mut session = Session::new(Simulation::new(track), 0);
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
        session.advance(controls(frame)[0]).unwrap();
        damaged |= reference
            .snapshot()
            .cars
            .iter()
            .any(|car| car.physics.hitmag > 0);
        if frame >= 12 {
            session.confirm(frame - 12, controls(frame - 12)).unwrap();
        }
    }
    for frame in 168..180 {
        session.confirm(frame, controls(frame)).unwrap();
    }
    assert!(
        damaged,
        "scenario must exercise actual collision deformation"
    );
    assert_eq!(session.snapshot(), reference.snapshot());
}
