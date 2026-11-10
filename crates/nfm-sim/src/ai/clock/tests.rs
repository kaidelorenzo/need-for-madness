use super::*;
use crate::{definition::RaceDefinition, input::Input, roster::PlayerCount};
use std::{sync::mpsc, time::Duration};

fn definition(interval: u16) -> RaceDefinition {
    RaceDefinition::practice(PlayerCount::new(4).unwrap())
        .with_bots(3)
        .unwrap()
        .with_tick_hz(120)
        .unwrap()
        .with_ai_planning_interval(Some(interval))
        .unwrap()
}

#[test]
fn planning_period_is_an_integer_number_of_physics_ticks_and_part_of_agreement() {
    for (hz, ticks) in [(20, 1), (21, 1), (59, 3), (120, 6), (144, 7), (240, 12)] {
        let race = RaceDefinition::practice(PlayerCount::default())
            .with_tick_hz(hz)
            .unwrap();
        assert_eq!(race.ai_planning_interval_ticks(), ticks);
    }
    assert!(definition(6).with_ai_planning_interval(Some(0)).is_err());
    assert!(definition(6).with_ai_planning_interval(Some(241)).is_err());
    assert_ne!(definition(6).fingerprint(), definition(4).fingerprint());
    assert_eq!(
        definition(6).fingerprint(),
        definition(6)
            .with_ai_planning_interval(None)
            .unwrap()
            .fingerprint()
    );
    let sim = Simulation::from_definition(&definition(6));
    assert!(!sim.compatible_snapshot(&Simulation::from_definition(&definition(4)).snapshot()));
}

#[test]
fn physics_and_fast_controls_continue_while_all_planners_are_held() {
    let mut sim = Simulation::from_definition(&definition(6));
    let (release, held) = async_channel::bounded(1);
    sim.hold_ai_planning(held);
    let (completed, receive) = mpsc::channel();
    let thread = std::thread::spawn(move || {
        for _ in 0..6 {
            sim.step([Input::from_bits(Input::UP).unwrap()]);
        }
        completed.send(sim).unwrap();
    });
    let result = receive.recv_timeout(Duration::from_secs(3));
    if result.is_err() {
        let _ = release.try_send(());
    }
    let mut sim = result.expect("physics waited before the planning application tick");
    thread.join().unwrap();
    let snapshot = sim.snapshot();
    assert_eq!(snapshot.frame, 6);
    let source = snapshot.planning.pending.as_ref().unwrap();
    assert_eq!(source.state.frame, 0);
    assert_eq!(source.apply_at, 6);
    assert!(source.state.planning.pending.is_none());
    assert_eq!(
        source
            .state
            .cars
            .iter()
            .filter(|car| car.ai.is_some())
            .count(),
        3
    );
    assert!(snapshot.cars.iter().all(|car| car.physics.speed > 0.0));
    assert!(
        snapshot
            .cars
            .iter()
            .filter_map(|car| car.ai.as_ref())
            .all(|ai| ai.controller().is_some())
    );
    release.try_send(()).unwrap();
    sim.step([Input::NEUTRAL]);
    let snapshot = sim.snapshot();
    assert_eq!(snapshot.planning.last_applied, Some(6));
    assert_eq!(snapshot.planning.pending.as_ref().unwrap().apply_at, 12);
}

#[test]
fn rollback_reconstructs_frozen_jobs_and_replays_identical_states() {
    let definition = definition(6);
    let mut sim = Simulation::from_definition(&definition);
    let input = Input::from_bits(Input::UP).unwrap();
    for _ in 0..3 {
        sim.step([input]);
    }
    let saved = sim.snapshot();
    let mut expected = Vec::new();
    for _ in 3..18 {
        sim.step([input]);
        expected.push(sim.snapshot());
    }
    sim.restore(&saved);
    for state in expected {
        sim.step([input]);
        assert_eq!(sim.snapshot().digest(), state.digest());
        assert_eq!(sim.snapshot(), state);
    }
}

#[test]
fn early_and_late_completion_apply_on_the_same_tick() {
    let definition = definition(6);
    let mut early = Simulation::from_definition(&definition);
    let mut late = Simulation::from_definition(&definition);
    let (release, held) = async_channel::bounded(1);
    late.hold_ai_planning(held);
    for _ in 0..6 {
        early.step([Input::NEUTRAL]);
        late.step([Input::NEUTRAL]);
        assert_eq!(early.snapshot(), late.snapshot());
    }
    // Force early's result to completion without installing it.
    early.finish_ai_planning();
    assert_eq!(early.snapshot(), late.snapshot());
    release.try_send(()).unwrap();
    early.step([Input::NEUTRAL]);
    late.step([Input::NEUTRAL]);
    assert_eq!(early.snapshot(), late.snapshot());
}

#[test]
fn rollback_discards_work_for_a_different_future() {
    let definition = definition(6);
    let mut reused = Simulation::from_definition(&definition);
    for _ in 0..3 {
        reused.step([Input::NEUTRAL]);
    }
    let saved = reused.snapshot();
    for _ in 3..19 {
        reused.step([Input::from_bits(Input::UP).unwrap()]);
    }
    reused.restore(&saved);
    let mut rebuilt = Simulation::from_definition(&definition);
    rebuilt.restore(&saved);
    for _ in 3..25 {
        reused.step([Input::from_bits(Input::DOWN | Input::LEFT).unwrap()]);
        rebuilt.step([Input::from_bits(Input::DOWN | Input::LEFT).unwrap()]);
        assert_eq!(reused.snapshot(), rebuilt.snapshot());
    }
}

#[test]
fn application_waits_for_late_work_instead_of_selecting_a_local_fallback() {
    let mut sim = Simulation::from_definition(&definition(6));
    let (release, held) = async_channel::bounded(1);
    sim.hold_ai_planning(held);
    for _ in 0..6 {
        sim.step([Input::NEUTRAL]);
    }
    let (started, running) = mpsc::channel();
    let (finished, completed) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        started.send(()).unwrap();
        sim.step([Input::NEUTRAL]);
        finished.send(sim).unwrap();
    });
    running.recv_timeout(Duration::from_secs(3)).unwrap();
    let waiting = completed.recv_timeout(Duration::from_millis(25));
    // Always open the gate, including on assertion failure, to avoid a stuck test worker.
    let _ = release.try_send(());
    assert!(matches!(waiting, Err(mpsc::RecvTimeoutError::Timeout)));
    let sim = completed.recv_timeout(Duration::from_secs(3)).unwrap();
    worker.join().unwrap();
    assert_eq!(sim.frame(), 7);
}

#[test]
fn resetting_an_edited_scenario_between_boundaries_keeps_goal_time_correct() {
    let mut sim = Simulation::from_definition(&definition(6));
    for _ in 0..3 {
        sim.step([Input::NEUTRAL]);
    }
    let mut edited = sim.snapshot();
    edited.planning.reset();
    sim.restore(&edited);
    for _ in 3..7 {
        sim.step([Input::NEUTRAL]);
    }
    let saved = sim.snapshot();
    assert_eq!(saved.planning.last_applied, Some(3));
    let pending = saved.planning.pending.as_ref().unwrap();
    assert_eq!(pending.state.frame, 6);
    assert_eq!(pending.apply_at, 12);
    assert_eq!(pending.elapsed, 9);
}
