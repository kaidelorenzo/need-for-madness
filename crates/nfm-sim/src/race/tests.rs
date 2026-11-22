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
fn unanimous_restart_restores_the_seeded_grid_and_counts_down_without_resetting_ticks() {
    let definition = crate::definition::RaceDefinition::practice(PlayerCount::default())
        .with_bots(1)
        .unwrap();
    // One human plus one bot: only the human votes.
    let mut simulation = Simulation::from_definition(&definition);
    let initial = simulation.snapshot();
    let up = Input::from_bits(Input::UP).unwrap();
    for _ in 0..10 {
        simulation.step([up]);
    }
    let frame = simulation.frame();
    simulation.step([up.with_restart(0)]);
    let restarted = simulation.snapshot();
    assert_eq!(restarted.frame, frame + 1);
    assert_eq!(restarted.race.restart.round, 1);
    assert_eq!(restarted.cars, initial.cars);
    assert_eq!(restarted.random, initial.random);
    assert_eq!(
        restarted
            .race
            .restart
            .label(simulation.tick_hz())
            .as_deref(),
        Some("3")
    );
    for _ in 0..simulation.tick_hz() * 3 {
        simulation.step([up]);
    }
    assert_eq!(simulation.snapshot().cars, initial.cars);
    assert_eq!(simulation.snapshot().random, initial.random);
    assert_eq!(
        simulation
            .snapshot()
            .race
            .restart
            .label(simulation.tick_hz())
            .as_deref(),
        Some("GO!")
    );
    simulation.step([up]);
    assert_ne!(simulation.snapshot().cars, initial.cars);
}
#[test]
fn finished_races_require_every_human_and_ignore_votes_for_earlier_rounds() {
    let mut simulation = Simulation::default();
    let mut finished = simulation.snapshot();
    finished.race.outcome = Outcome::Won {
        player: PlayerId(0),
        by: Victory::Race,
    };
    simulation.restore(&finished);
    let vote = Input::NEUTRAL.with_restart(0);
    simulation.step([vote, Input::NEUTRAL]);
    assert!(simulation.is_finished());
    assert_eq!(simulation.snapshot().race.restart.votes.len(), 1);
    simulation.step([Input::NEUTRAL, vote]);
    assert!(!simulation.is_finished());
    assert_eq!(simulation.snapshot().race.restart.round, 1);
    for _ in 0..10 {
        simulation.step([vote; 2]);
    }
    assert_eq!(simulation.snapshot().race.restart.round, 1);
    assert!(simulation.snapshot().race.restart.votes.is_empty());
    simulation.step([Input::NEUTRAL.with_restart(1); 2]);
    assert_eq!(simulation.snapshot().race.restart.round, 2);
}
#[test]
fn restart_votes_and_countdown_replay_through_ggrs() {
    let mut reference = Simulation::default();
    let mut replay = crate::rollback::SyncTest::new(Simulation::default()).unwrap();
    let up = Input::from_bits(Input::UP).unwrap();
    for frame in 0..160 {
        let inputs = [
            if frame == 5 { up.with_restart(0) } else { up },
            if frame == 17 { up.with_restart(0) } else { up },
        ];
        reference.step(inputs);
        replay.step(inputs).unwrap();
        assert_eq!(replay.snapshot(), reference.snapshot());
    }
    assert_eq!(reference.snapshot().race.restart.round, 1);
    assert!(replay.state.rollbacks > 0);
}
#[test]
fn terminal_races_keep_simulating_but_ignore_driving_inputs() {
    let mut simulation = Simulation::default();
    let up = Input::from_bits(Input::UP).unwrap();
    for _ in 0..10 {
        simulation.step([up; 2]);
    }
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
        let mut neutral = Simulation::default();
        neutral.restore(&finished);
        for _ in 0..10 {
            simulation.step([Input::from_bits(31).unwrap(); 2]);
            neutral.step([Input::NEUTRAL; 2]);
            assert_eq!(simulation.snapshot(), neutral.snapshot());
        }
        assert_eq!(simulation.frame(), finished.frame + 10);
        assert_ne!(simulation.snapshot().cars, finished.cars);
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
    car(&mut simulation, 0, |body, dynamics, progress| {
        Arc::make_mut(&mut body.polygons)[0].vertices[0][0] += 50;
        dynamics.hitmag = 1000;
        dynamics.face_wear = vec![
            crate::legacy_physics::FaceWear {
                accumulated: 45,
                displayed: 31,
            };
            body.polygons.len()
        ]
        .into();
        progress.last_collision = Some(CollisionCredit {
            player: PlayerId(0),
            frame: 0,
        });
        dynamics.squash = 3;
        dynamics.nbsq = 1;
        dynamics.power = 40.0;
        dynamics.speed = 50.0;
    });
    neutral(&mut simulation);
    let snapshot = simulation.snapshot();
    let driver = &snapshot.cars[0];
    assert_eq!(driver.physics.hitmag, 0);
    assert!(driver.physics.face_wear.is_empty());
    assert!(driver.progress.last_collision.is_none());
    assert!(driver.progress.wasted_by.is_none());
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
fn elimination_results_award_a_winner_even_when_the_last_cars_tie() {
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
    let result = draw.snapshot();
    assert_eq!(
        result.race.outcome,
        Outcome::Won {
            player: result.race.standings[0],
            by: Victory::Elimination
        }
    );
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
    let before = simulation.snapshot();
    neutral(&mut simulation);
    let after = simulation.snapshot();
    let tied_order = after.race.standings[2..].to_vec();
    simulation.restore(&before);
    neutral(&mut simulation);
    assert_eq!(simulation.snapshot(), after);
    for tick in 0..3 {
        assert_eq!(
            &simulation.snapshot().race.standings[2..],
            tied_order.as_slice()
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
fn tied_finishes_and_eliminations_can_choose_either_player_and_replay_identically() {
    for finish in [false, true] {
        let mut winners = [false; 2];
        for seed in 0..32 {
            let mut simulation = Simulation::new(empty_track());
            simulation.world.resource_mut::<SimulationRandom>().0 = PhysicsRandom::new(seed);
            for id in 0..2 {
                car(&mut simulation, id, |_, dynamics, progress| {
                    if finish {
                        progress.finished_at = Some(0);
                    } else {
                        dynamics.dest = true;
                    }
                });
            }
            let before = simulation.snapshot();
            neutral(&mut simulation);
            let after = simulation.snapshot();
            let winner = after.race.standings[0];
            assert_eq!(
                after.race.outcome,
                Outcome::Won {
                    player: winner,
                    by: if finish {
                        Victory::Race
                    } else {
                        Victory::Elimination
                    },
                }
            );
            winners[usize::from(winner.0)] = true;
            simulation.restore(&before);
            neutral(&mut simulation);
            assert_eq!(simulation.snapshot(), after);
        }
        assert_eq!(winners, [true, true]);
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

#[test]
fn reserve_readout_follows_fractional_solver_time_at_each_rate() {
    for hz in [30, 60, 120, 240] {
        let definition = crate::definition::RaceDefinition::new(
            Track {
                trackers: vec![],
                ..Track::default()
            },
            vec![CarDefinition::tornado()],
            0,
        )
        .unwrap()
        .with_tick_hz(hz)
        .unwrap();
        let mut sim = Simulation::from_definition(&definition);
        let entity = sim.entities[0];
        assert_eq!(sim.snapshot().cars[0].power_reserve_seconds(), 0.0);
        sim.world.get_mut::<VehiclePhysics>(entity).unwrap().xtpower = 200;
        let full = 200.0 / LEGACY_UPDATES_PER_SECOND;
        assert!((sim.snapshot().cars[0].power_reserve_seconds() - full).abs() < 0.0001);
        // At rest, the original solver retains its protection reserve.
        for _ in 0..hz {
            sim.step([Input::NEUTRAL]);
        }
        assert!((sim.snapshot().cars[0].power_reserve_seconds() - full).abs() < 0.0001);
        let mut elapsed = 0.0;
        for _ in 0..hz {
            let before = sim.snapshot().cars[0].power_reserve_seconds();
            sim.step([Input::from_bits(Input::UP).unwrap()]);
            let after = sim.snapshot().cars[0].power_reserve_seconds();
            let consumed = before - after;
            if consumed > 0.00001 {
                assert!((consumed - 1.0 / hz as f32).abs() < 0.0001);
                elapsed += consumed;
            }
        }
        assert!(
            elapsed > 0.5,
            "reserve must count down while driving at {hz} Hz"
        );
        // Rendering restored snapshots reads the same fractional reserve.
        let saved = sim.snapshot();
        let remaining = saved.cars[0].power_reserve_seconds();
        sim.step([Input::from_bits(Input::UP).unwrap()]);
        sim.restore(&saved);
        assert_eq!(sim.snapshot().cars[0].power_reserve_seconds(), remaining);
    }
}

#[test]
fn wasting_credit_expires_in_elapsed_time_at_every_tick_rate() {
    for hz in [20, 21, 60, 120, 240] {
        let credit = CollisionCredit {
            player: PlayerId(2),
            frame: 100,
        };
        let duration = 70 * 53 * hz / 1100;
        assert_eq!(credit.player_at(100 + duration, hz), Some(PlayerId(2)));
        assert_eq!(credit.player_at(101 + duration, hz), None);
        assert_eq!(credit.player_at(99, hz), None);
    }
}

#[test]
fn physical_contacts_record_credit_and_elimination_freezes_only_recent_contacts() {
    use bevy_ecs::system::RunSystemOnce;
    for hz in [21, 120] {
        let definition = crate::definition::RaceDefinition::new(
            empty_track(),
            vec![crate::car::CarDefinition::tornado(); 3],
            1,
        )
        .unwrap()
        .with_tick_hz(hz)
        .unwrap();
        let mut simulation = Simulation::from_definition(&definition);
        for slot in 0..3 {
            car(&mut simulation, slot, |body, physics, _| {
                body.x = if slot == 2 { 100_000.0 } else { 0.0 };
                body.y = 0.0;
                body.z = if slot == 1 { 100.0 } else { 0.0 };
                physics.speed = if slot == 0 { 200.0 } else { 0.0 };
                physics.scz.fill(physics.speed);
            });
        }
        let before = simulation.snapshot();
        simulation.world.run_system_once(super::collide).unwrap();
        let collided = simulation.snapshot();
        assert_eq!(
            collided.cars[0].progress.last_collision.unwrap().player,
            PlayerId(1)
        );
        assert_eq!(
            collided.cars[1].progress.last_collision.unwrap().player,
            PlayerId(0)
        );
        assert_eq!(collided.cars[2].progress.last_collision, None);
        simulation.restore(&before);
        simulation.world.run_system_once(super::collide).unwrap();
        assert_eq!(
            simulation.snapshot(),
            collided,
            "contact bookkeeping replays exactly"
        );
        for expired in [false, true] {
            let mut snapshot = collided.clone();
            snapshot.frame += if expired { 70 * 53 * hz / 1100 + 1 } else { 1 };
            snapshot.cars[1].physics.dest = true;
            simulation.restore(&snapshot);
            simulation
                .world
                .run_system_once(crate::rules::update_results)
                .unwrap();
            let result = simulation.snapshot();
            assert_eq!(
                result.cars[1].progress.wasted_by,
                (!expired).then_some(PlayerId(0))
            );
            assert!(result.cars[1].progress.eliminated_at.is_some());
            let mut restored = Simulation::from_definition(&definition);
            restored.restore(&result);
            assert_eq!(restored.snapshot(), result);
            assert_eq!(restored.snapshot().digest(), result.digest());
        }
    }
}
