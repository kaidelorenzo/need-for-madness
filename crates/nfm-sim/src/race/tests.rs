use super::*;
fn car(
    simulation: &mut Simulation,
    id: usize,
    change: impl FnOnce(&mut Body, &mut VehicleDynamics, &mut Progress),
) {
    let entity = simulation.entities[id];
    let mut query = simulation
        .world
        .query::<(&mut VehicleBody, &mut VehiclePhysics, &mut Progress)>();
    let (mut body, mut dynamics, mut progress) =
        query.get_mut(&mut simulation.world, entity).unwrap();
    change(&mut body, &mut dynamics, &mut progress);
}
fn empty_track() -> Track {
    Track {
        trackers: Vec::new(),
        ..Track::default()
    }
}
fn neutral(simulation: &mut Simulation) {
    simulation.step(vec![Input::NEUTRAL; simulation.player_count()]);
}
#[test]
fn terminal_races_freeze_all_gameplay_and_restore_can_resume_a_speculative_finish() {
    let mut simulation = Simulation::default();
    let racing = simulation.snapshot();
    for outcome in [
        Outcome::Won {
            player: PlayerId(0),
            by: Victory::Race,
        },
        Outcome::Won {
            player: PlayerId(1),
            by: Victory::Elimination,
        },
        Outcome::Draw,
    ] {
        let mut finished = racing.clone();
        finished.race.outcome = outcome;
        simulation.restore(&finished);
        for _ in 0..10 {
            simulation.step([Input::from_bits(31).unwrap(); 2]);
            finished.frame += 1;
            assert_eq!(simulation.snapshot(), finished);
        }
    }
    simulation.restore(&racing);
    simulation.step([Input::from_bits(Input::UP).unwrap(); 2]);
    assert!(!simulation.is_finished());
    assert_ne!(simulation.snapshot().cars, racing.cars);
}
#[test]
fn ordered_checkpoints_require_every_gate_and_complete_all_laps() {
    let mut simulation = Simulation::new(Track {
        checkpoints: vec![
            Checkpoint {
                x: -300,
                y: 250,
                z: 1000,
                axis: Axis::Z,
            },
            Checkpoint {
                x: -300,
                y: 250,
                z: 2000,
                axis: Axis::Z,
            },
        ],
        laps: 2,
        ..empty_track()
    });
    car(&mut simulation, 0, |body, _, _| body.z = 2000.0);
    neutral(&mut simulation);
    assert_eq!(simulation.snapshot().cars[0].progress.next_checkpoint, 0);
    for lap in 0..2 {
        car(&mut simulation, 0, |body, _, _| body.z = 1000.0);
        neutral(&mut simulation);
        assert_eq!(simulation.snapshot().cars[0].progress.next_checkpoint, 1);
        car(&mut simulation, 0, |body, _, _| body.z = 2000.0);
        neutral(&mut simulation);
        assert_eq!(
            simulation.snapshot().cars[0].progress.completed_laps,
            lap + 1
        );
    }
    assert!(simulation.snapshot().cars[0].progress.finished_at.is_some());
    assert_eq!(
        simulation.snapshot().race.outcome,
        Outcome::Won {
            player: PlayerId(0),
            by: Victory::Race
        }
    );
}
#[test]
fn repair_restores_geometry_and_damage_preserving_power_and_respecting_limits() {
    let track = Track {
        repairs: vec![crate::stage::RepairStation {
            position: [-300, 206, 0],
            rotated: false,
            special: false,
        }],
        repair_limit: Some(1),
        ..empty_track()
    };
    let mut simulation = Simulation::new(track);
    let original = CarDefinition::tornado();
    car(&mut simulation, 0, |body, dynamics, _| {
        Arc::make_mut(&mut body.polygons)[0].vertices[0][0] += 50;
        dynamics.hitmag = 1000;
        dynamics.squash = 3;
        dynamics.nbsq = 1;
        dynamics.power = 40.0;
        dynamics.speed = 50.0;
    });
    neutral(&mut simulation);
    let snapshot = simulation.snapshot();
    let driver = &snapshot.cars[0];
    assert_eq!(driver.physics.hitmag, 0);
    assert_eq!(driver.physics.squash, 0);
    assert_eq!(&driver.body.polygons, original.model().polygons());
    assert!(driver.physics.power <= 40.0 && driver.physics.power > 39.0);
    assert!(driver.physics.speed > 0.0);
    assert_eq!(driver.progress.repair.repairs, 1);
    assert_eq!(driver.progress.repair.remaining, Some(0));
    car(&mut simulation, 0, |body, _, _| body.z = 2000.0);
    neutral(&mut simulation);
    car(&mut simulation, 0, |body, dynamics, _| {
        body.z = 0.0;
        dynamics.hitmag = 2000;
    });
    neutral(&mut simulation);
    assert_eq!(simulation.snapshot().cars[0].physics.hitmag, 2000);
}
#[test]
fn elimination_and_draw_results_use_stable_player_ids() {
    let mut simulation = Simulation::new(empty_track());
    car(&mut simulation, 1, |_, dynamics, _| dynamics.dest = true);
    neutral(&mut simulation);
    assert_eq!(
        simulation.snapshot().race.outcome,
        Outcome::Won {
            player: PlayerId(0),
            by: Victory::Elimination
        }
    );
    assert_eq!(
        simulation.snapshot().race.standings,
        vec![PlayerId(0), PlayerId(1)]
    );
    let mut draw = Simulation::new(empty_track());
    for id in 0..2 {
        car(&mut draw, id, |_, dynamics, _| dynamics.dest = true);
    }
    neutral(&mut draw);
    assert_eq!(draw.snapshot().race.outcome, Outcome::Draw);
}
#[test]
fn wasted_cars_place_by_survival_time_and_replay_the_same_order() {
    let mut simulation = Simulation::with_players(empty_track(), PlayerCount::new(4).unwrap());
    car(&mut simulation, 0, |_, dynamics, progress| {
        dynamics.dest = true;
        progress.completed_laps = 1;
    });
    neutral(&mut simulation);
    let first_elimination = simulation.snapshot();
    assert_eq!(first_elimination.race.standings.last(), Some(&PlayerId(0)));
    assert_eq!(first_elimination.race.outcome, Outcome::Racing);

    car(&mut simulation, 1, |_, dynamics, _| dynamics.dest = true);
    neutral(&mut simulation);
    let second_elimination = simulation.snapshot();
    assert_eq!(
        &second_elimination.race.standings[2..],
        &[PlayerId(1), PlayerId(0)]
    );
    assert_eq!(second_elimination.race.outcome, Outcome::Racing);

    simulation.restore(&first_elimination);
    car(&mut simulation, 1, |_, dynamics, _| dynamics.dest = true);
    neutral(&mut simulation);
    assert_eq!(simulation.snapshot(), second_elimination);

    car(&mut simulation, 2, |_, dynamics, _| dynamics.dest = true);
    neutral(&mut simulation);
    let finished = simulation.snapshot();
    assert_eq!(
        finished.race.standings,
        vec![PlayerId(3), PlayerId(2), PlayerId(1), PlayerId(0)]
    );
    assert_eq!(
        finished.race.outcome,
        Outcome::Won {
            player: PlayerId(3),
            by: Victory::Elimination
        }
    );
}
#[test]
fn simultaneous_eliminations_keep_stable_placings_as_wrecks_move() {
    let mut simulation = Simulation::with_players(empty_track(), PlayerCount::new(4).unwrap());
    for id in 0..2 {
        car(&mut simulation, id, |_, dynamics, progress| {
            dynamics.dest = true;
            progress.completed_laps = u8::try_from(id).unwrap();
        });
    }
    neutral(&mut simulation);
    for tick in 0..3 {
        assert_eq!(
            &simulation.snapshot().race.standings[2..],
            &[PlayerId(0), PlayerId(1)]
        );
        car(&mut simulation, 0, |body, _, _| body.z = -10_000.0);
        car(&mut simulation, 1, |body, _, progress| {
            body.z = 10_000.0;
            progress.completed_laps = tick;
        });
        neutral(&mut simulation);
    }
}
#[test]
fn repair_and_match_state_survive_cooperative_rollback() {
    use crate::rollback::SyncTest;
    let create = || {
        let mut simulation = Simulation::new(Track {
            repairs: vec![crate::stage::RepairStation {
                position: [-300, 206, 2000],
                rotated: false,
                special: false,
            }],
            repair_limit: Some(2),
            ..empty_track()
        });
        car(&mut simulation, 0, |body, dynamics, _| {
            Arc::make_mut(&mut body.polygons)[0].vertices[0][0] += 30;
            dynamics.hitmag = 1000;
        });
        simulation
    };
    let mut reference = create();
    let mut peer = SyncTest::new(create()).unwrap();
    let up = Input::from_bits(Input::UP).unwrap();
    let remote = |frame| {
        Input::from_bits(if frame < 40 {
            Input::UP
        } else {
            Input::UP | Input::RIGHT
        })
        .unwrap()
    };
    let mut repaired = false;
    for frame in 0..140 {
        reference.step([up, remote(frame)]);
        peer.step([up, remote(frame)]).unwrap();
        repaired |= reference.snapshot().cars[0].progress.repair.repairs > 0;
    }
    assert!(repaired, "test did not cross a repair ring");
    assert!(peer.state.rollbacks > 0);
    assert_eq!(peer.snapshot(), reference.snapshot());
}
