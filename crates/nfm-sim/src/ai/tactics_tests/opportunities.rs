//! Counterfactual tactical choices, rather than pack win/survival thresholds.
use super::*;

fn barrier(width: i32) -> crate::legacy_physics::Tracker {
    crate::legacy_physics::Tracker {
        source_object: None,
        x: 0,
        y: 0,
        z: 1500,
        radx: width,
        rady: 2000,
        radz: 100,
        xy: 0,
        zy: 90,
        skid: 0,
        damage: 1,
        notwall: false,
    }
}
fn arena(hz: u32, rule: TargetRule, wall: crate::legacy_physics::Tracker) -> RaceDefinition {
    let profile = combat_profile(Combat {
        target: rule,
        max_intercept_ms: Some(5000),
        pursuit_ms: 4000,
        ..Default::default()
    });
    let track = Track {
        trackers: vec![wall],
        ..Default::default()
    };
    RaceDefinition::new(track, vec![CarDefinition::tornado(); 3], 0)
        .unwrap()
        .with_bots(1)
        .unwrap()
        .with_ai_profiles(&[profile])
        .unwrap()
        .with_tick_hz(hz)
        .unwrap()
        .with_ai_planning_interval(Some(u16::try_from(hz).unwrap()))
        .unwrap()
}

#[test]
fn a_racing_attack_prefers_a_clear_contact_over_a_nearer_blocked_target() {
    for hz in [21, 120] {
        for rule in [
            TargetRule::Opportunity,
            TargetRule::Finish,
            TargetRule::Nearest,
            TargetRule::RaceThreat,
        ] {
            let def = arena(hz, rule, barrier(600));
            let mut sim = Simulation::from_definition(&def);
            let mut state = sim.snapshot();
            place(&mut state, 0, 0.0, 3000.0, 0.0);
            place(&mut state, 1, 2500.0, 3000.0, 0.0);
            place(&mut state, 2, 0.0, 0.0, 0.0);
            sim.restore(&state);
            sim.step([Input::NEUTRAL; 2]);
            assert_eq!(
                goal(&sim),
                Some(match rule {
                    TargetRule::Opportunity | TargetRule::Finish => GoalKind::Combat(PlayerId(1)),
                    TargetRule::Nearest => GoalKind::Combat(PlayerId(0)),
                    TargetRule::RaceThreat => GoalKind::Race,
                    _ => unreachable!(),
                }),
                "{hz} Hz {rule:?}: hunting may detour; racing contact needs an open approach"
            );
        }
    }
}

#[test]
fn contact_in_front_of_a_wall_remains_an_opportunity() {
    for hz in [21, 120] {
        let def = arena(hz, TargetRule::Opportunity, barrier(50_000));
        let mut sim = Simulation::from_definition(&def);
        let mut state = sim.snapshot();
        place(&mut state, 0, 0.0, 1300.0, 0.0);
        place(&mut state, 1, 100_000.0, 3000.0, 0.0);
        place(&mut state, 2, 0.0, 0.0, 0.0);
        sim.restore(&state);
        sim.step([Input::NEUTRAL; 2]);
        assert_eq!(
            goal(&sim),
            Some(GoalKind::Combat(PlayerId(0))),
            "contact happens before reaching the wall"
        );
    }
}

#[test]
fn a_new_barrier_to_contact_invalidates_cached_attack_intent_and_replays() {
    for hz in [21, 120] {
        let def = arena(hz, TargetRule::Opportunity, barrier(50_000));
        let mut sim = Simulation::from_definition(&def);
        let mut state = sim.snapshot();
        place(&mut state, 0, 0.0, 3000.0, 0.0);
        place(&mut state, 1, 800.0, 800.0, 0.0);
        place(&mut state, 2, 0.0, 0.0, 0.0);
        sim.restore(&state);
        sim.step([Input::NEUTRAL; 2]);
        assert_eq!(goal(&sim), Some(GoalKind::Combat(PlayerId(1))));
        let mut blocked = sim.snapshot();
        place(&mut blocked, 1, 800.0, 3000.0, 0.0);
        sim.restore(&blocked);
        // Preserve the nonzero clock and pending planning result. A manual
        // snapshot replay exercises invalidation without resetting that job.
        let saved = sim.snapshot();
        let expected = (0..hz + 2)
            .map(|tick| {
                sim.step([Input::NEUTRAL; 2]);
                assert_eq!(
                    goal(&sim),
                    Some(GoalKind::Race),
                    "{hz} Hz tick={tick}: do not resurrect a stale attack through the wall"
                );
                sim.snapshot()
            })
            .collect::<Vec<_>>();
        sim.restore(&saved);
        for expected in expected {
            sim.step([Input::NEUTRAL; 2]);
            assert_eq!(sim.snapshot(), expected);
        }
    }
}

#[test]
fn a_chase_uses_current_power_instead_of_the_cars_advertised_top_speed() {
    for hz in [21, 120] {
        let mut profile = combat_profile(Combat {
            target: TargetRule::Opportunity,
            max_intercept_ms: Some(5000),
            pursuit_ms: 5000,
            ..Default::default()
        });
        // Isolate power capability: let the car's own limit, rather than a
        // deliberately slow controller cap, determine the available speed.
        for controller in &mut profile.controllers {
            if let Controller::Drive(driving) = controller {
                driving.cruise_speed = 500;
                driving.corner_speed = 500;
            }
        }
        let def = definition(profile, 1, hz);
        let mut probe = Simulation::from_definition(&def);
        probe.step([Input::NEUTRAL]);
        let mut car = probe.ai_observations()[1].clone();
        car.power = 40.0;
        let low = car.powered_speed();
        car.power = 98.0;
        let full = car.powered_speed();
        let target_speed = low.midpoint(full);
        assert!(low < target_speed && target_speed < full);
        for power in [40.0, 98.0] {
            let mut sim = Simulation::from_definition(&def);
            let mut state = sim.snapshot();
            place(&mut state, 0, 0.0, 1000.0, target_speed);
            place(&mut state, 1, 0.0, 0.0, low);
            state.cars[1].physics.power = power;
            sim.restore(&state);
            sim.step([Input::NEUTRAL]);
            assert_eq!(
                goal(&sim),
                Some(if power < 98.0 {
                    GoalKind::Race
                } else {
                    GoalKind::Combat(PlayerId(0))
                }),
                "{hz} Hz power={power}: otherwise identical chase"
            );
            if power >= 98.0 {
                let caught = (0..hz * 5).any(|_| {
                    sim.step([Input::NEUTRAL]);
                    sim.snapshot().cars[1]
                        .progress
                        .last_collision
                        .is_some_and(|credit| credit.player == PlayerId(0))
                });
                assert!(
                    caught,
                    "{hz} Hz: the positive chase executes within its lease"
                );
            }
        }
    }
}

#[test]
fn interception_retains_credit_for_momentum_above_the_powered_terminal_speed() {
    let mut sim = Simulation::default();
    sim.step([Input::NEUTRAL; 2]);
    let mut cars = sim.ai_observations().to_vec();
    let full = cars[1].max_speed();
    cars[0].position = [0.0, 44.0, -1000.0];
    cars[0].velocity = [0.0, 0.0, -full - 25.0];
    cars[1].position = [0.0, 44.0, 0.0];
    cars[1].power = 40.0;
    cars[1].velocity = [0.0, 0.0, -full - 50.0];
    assert!(crate::ai::prediction::intercept_time(&cars[1], &cars[0]).is_some());
}

#[test]
fn a_committed_pursuit_tracks_live_motion_between_planning_updates_and_rolls_back() {
    for hz in [21, 120] {
        let def = definition(
            combat_profile(Combat {
                target: TargetRule::Opportunity,
                lead_ms: 0,
                pursuit_ms: 4000,
                ..Default::default()
            }),
            1,
            hz,
        )
        .with_ai_planning_interval(Some(u16::try_from(hz).unwrap()))
        .unwrap();
        let mut sim = Simulation::from_definition(&def);
        let mut start = sim.snapshot();
        place(&mut start, 0, 1000.0, 3000.0, 60.0);
        place(&mut start, 1, 0.0, 0.0, 80.0);
        sim.restore(&start);
        let mut replay = replay(&sim, &def);
        let input = Input::from_bits(Input::UP | Input::LEFT).unwrap();
        for tick in 0..hz / 2 {
            let before = sim.snapshot();
            sim.step([input]);
            replay.step([input]).unwrap();
            assert_eq!(sim.snapshot(), replay.snapshot());
            let movement = sim.ai_plans().last().unwrap().1.unwrap().movement;
            assert_eq!(movement.kind, GoalKind::Combat(PlayerId(0)));
            assert_eq!(
                [movement.target[0], movement.target[2]],
                [
                    before.cars[0].body.x as i32,
                    (-before.cars[0].body.z) as i32
                ],
                "{hz} Hz tick={tick}: zero lead tracks the observed opponent while retaining its commitment"
            );
        }
        assert!(replay.state.rollbacks > 0);
    }
}

#[test]
fn an_overhead_structure_does_not_block_a_ground_opportunity() {
    for hz in [21, 120] {
        let mut wall = barrier(50_000);
        wall.y = -3000;
        wall.rady = 100;
        let def = arena(hz, TargetRule::Opportunity, wall);
        let mut sim = Simulation::from_definition(&def);
        let mut state = sim.snapshot();
        place(&mut state, 0, 0.0, 3000.0, 0.0);
        place(&mut state, 1, 100_000.0, 3000.0, 0.0);
        place(&mut state, 2, 0.0, 0.0, 0.0);
        sim.restore(&state);
        sim.step([Input::NEUTRAL; 2]);
        assert_eq!(goal(&sim), Some(GoalKind::Combat(PlayerId(0))));
    }
}

#[test]
fn a_reachable_oncoming_attack_makes_physical_contact_and_replays() {
    for hz in [21, 120] {
        let def = definition(
            combat_profile(Combat {
                target: TargetRule::Opportunity,
                tactic: CombatTactic::Intercept,
                lead_ms: 1000,
                pursuit_ms: 4000,
                ..Default::default()
            }),
            1,
            hz,
        )
        .with_ai_planning_interval(Some(u16::try_from(hz).unwrap()))
        .unwrap();
        let mut sim = Simulation::from_definition(&def);
        let mut state = sim.snapshot();
        place(&mut state, 0, 200.0, 3000.0, 160.0);
        let other = &mut state.cars[0];
        other.body.xz = 180.0;
        other.physics.cxz = 180.0;
        other.physics.mxz = 180.0;
        other.physics.fxz = 180.0;
        other.physics.txz = 180.0;
        other.physics.scz.fill(-160.0);
        place(&mut state, 1, 0.0, 0.0, 180.0);
        sim.restore(&state);
        let mut replay = replay(&sim, &def);
        let mut contact = false;
        let mut steered = false;
        for tick in 0..hz * 4 {
            sim.step([Input::NEUTRAL]);
            replay.step([Input::NEUTRAL]).unwrap();
            let state = sim.snapshot();
            assert_eq!(state, replay.snapshot());
            contact |= state.cars[1]
                .progress
                .last_collision
                .is_some_and(|credit| credit.player == PlayerId(0));
            steered |= sim.last_inputs()[1].bits() & (Input::LEFT | Input::RIGHT) != 0;
            // Continue past the first save/load window even if contact is early.
            if contact && tick >= 16 {
                break;
            }
        }
        assert!(
            contact && steered,
            "{hz} Hz: execute the attack, not just its goal label"
        );
        assert!(replay.state.rollbacks > 0);
    }
}

#[test]
fn wasters_finish_a_wounded_rival_before_chasing_a_closer_healthy_car() {
    for hz in [21, 120] {
        for profile in [
            Profile::advanced_aggressor(),
            Profile::advanced_hunter(),
            Profile::advanced_ambusher(),
        ] {
            let def = definition(profile, 2, hz);
            let mut sim = Simulation::from_definition(&def);
            let mut state = sim.snapshot();
            place(&mut state, 0, -900., 1500., 0.);
            place(&mut state, 1, 850., 3200., 0.);
            state.cars[1].physics.hitmag = def.cars()[1].spec().maxmag * 95 / 100;
            place(&mut state, 2, 0., 0., 150.);
            sim.restore(&state);
            sim.step([Input::NEUTRAL; 2]);
            assert_eq!(goal(&sim), Some(GoalKind::Combat(PlayerId(1))));
            for _ in 0..hz * 4 {
                sim.step([Input::NEUTRAL; 2]);
            }
            let end = sim.snapshot();
            assert!(
                end.cars[1].progress.eliminated_at.is_some(),
                "{hz} Hz damage={} max={}",
                end.cars[1].physics.hitmag,
                def.cars()[1].spec().maxmag
            );
            assert_eq!(end.cars[1].progress.wasted_by, Some(PlayerId(2)));
            assert!(end.cars[2].progress.eliminated_at.is_none());
        }
    }
}

#[test]
fn hunters_can_turn_back_for_a_trailing_rival_while_aggressors_race_ahead() {
    for (profile, expected) in [
        (Profile::advanced_aggressor(), GoalKind::Race),
        (Profile::advanced_hunter(), GoalKind::Combat(PlayerId(0))),
    ] {
        let def = definition(profile, 1, 120);
        let mut sim = Simulation::from_definition(&def);
        let mut state = sim.snapshot();
        place(&mut state, 0, 0., 1000., 0.);
        place(&mut state, 1, 0., 6000., 0.);
        sim.restore(&state);
        sim.step([Input::NEUTRAL]);
        assert_eq!(goal(&sim), Some(expected));
    }
}
