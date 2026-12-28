//! Real simulation tests for tactical decisions and their rollback memory.
mod checkpoint_recovery;
mod opportunities;
use super::{GoalKind, config::*};
use crate::{
    car::CarDefinition,
    definition::RaceDefinition,
    input::Input,
    race::{AmbushTrap, Axis, Checkpoint, PlayerId, Simulation, Snapshot, Track},
    rollback::SyncTest,
};
fn definition(profile: Profile, humans: usize, hz: u32) -> RaceDefinition {
    RaceDefinition::new(
        Track {
            trackers: vec![],
            route: vec![],
            checkpoints: vec![
                Checkpoint {
                    x: 0,
                    y: 250,
                    z: 20000,
                    axis: Axis::Z,
                },
                Checkpoint {
                    x: 0,
                    y: 250,
                    z: -20000,
                    axis: Axis::Z,
                },
            ],
            ..Track::default()
        },
        vec![CarDefinition::tornado(); humans + 1],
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
fn combat_profile(combat: Combat) -> Profile {
    Profile {
        goals: vec![Goal::Combat(combat), Goal::Race(Racing::default())],
        ..Profile::default()
    }
}
fn goal(sim: &Simulation) -> Option<GoalKind> {
    sim.snapshot()
        .cars
        .last()
        .unwrap()
        .ai
        .as_ref()
        .unwrap()
        .goal()
}
fn place(state: &mut Snapshot, slot: usize, x: f32, z: f32, speed: f32) {
    let car = &mut state.cars[slot];
    car.body.x = x;
    car.body.y = (250 - car.body.geometry.grat) as f32;
    car.physics.mtouch = true;
    car.physics.wtouch = true;
    car.physics.gtouch = true;
    car.body.z = z;
    car.body.xz = 0.;
    car.physics.speed = speed;
    car.physics.scx.fill(0.);
    car.physics.scz.fill(speed);
    car.physics.power = 98.;
    car.physics.xtpower = 200;
}
fn replay(sim: &Simulation, definition: &RaceDefinition) -> SyncTest {
    let mut actual = Simulation::from_definition(definition);
    actual.restore(&sim.snapshot());
    SyncTest::new(actual).unwrap()
}
#[test]
fn opportunity_targeting_rejects_unreachable_chases_and_breaks_ties_stably() {
    for hz in [21, 120] {
        let profile = combat_profile(Combat {
            target: TargetRule::Opportunity,
            max_intercept_ms: Some(5000),
            ..Combat::default()
        });
        let definition = definition(profile, 3, hz);
        let mut sim = Simulation::from_definition(&definition);
        let mut state = sim.snapshot();
        place(&mut state, 0, 0., 1000., 500.);
        place(&mut state, 1, -1000., 2500., 0.);
        place(&mut state, 2, 1000., 2500., 0.);
        place(&mut state, 3, 0., 0., 0.);
        sim.restore(&state);
        let mut replay = replay(&sim, &definition);
        sim.step([Input::NEUTRAL; 3]);
        replay.step([Input::NEUTRAL; 3]).unwrap();
        assert_eq!(sim.snapshot(), replay.snapshot());
        assert_eq!(goal(&sim), Some(GoalKind::Combat(PlayerId(1))));
    }
}

#[test]
fn opportunistic_attacks_consider_both_cars_remaining_damage_capacity() {
    for hz in [21, 120] {
        let heavy = std::sync::Arc::new(
            CarDefinition::from_rad(
                include_str!("../../../../assets/models/masheen.rad"),
                crate::car::BUILTIN_SPECS[13],
            )
            .unwrap(),
        );
        let definition = RaceDefinition::new(
            Track {
                trackers: vec![],
                ..Track::default()
            },
            vec![heavy.clone(), CarDefinition::tornado()],
            0,
        )
        .unwrap()
        .with_bots(1)
        .unwrap()
        .with_tick_hz(hz)
        .unwrap()
        .with_ai_planning_interval(Some(30))
        .unwrap()
        .with_ai_profiles(&[combat_profile(Combat {
            target: TargetRule::Opportunity,
            max_distance: 50000,
            ..Combat::default()
        })])
        .unwrap();
        let mut sim = Simulation::from_definition(&definition);
        let mut state = sim.snapshot();
        place(&mut state, 0, 0.0, 25000.0, 0.0);
        place(&mut state, 1, 0.0, 0.0, 80.0);
        sim.restore(&state);
        sim.step([Input::NEUTRAL]);
        assert_eq!(goal(&sim), Some(GoalKind::Race), "healthy heavy opponent");

        state.cars[0].physics.hitmag = heavy.maximum_damage() * 99 / 100;
        state.planning.reset();
        sim.restore(&state);
        sim.step([Input::NEUTRAL]);
        assert_eq!(
            goal(&sim),
            Some(GoalKind::Combat(PlayerId(0))),
            "vulnerable opponent"
        );

        // Reassess an existing engagement too; do not chase a repaired target
        // using the old favorable decision or a stale frozen planning job.
        let mut state = sim.snapshot();
        state.cars[0].physics.hitmag = 0;
        sim.restore(&state);
        let saved = sim.snapshot();
        let expected = (0..32)
            .map(|_| {
                sim.step([Input::NEUTRAL]);
                assert_eq!(goal(&sim), Some(GoalKind::Race));
                sim.snapshot()
            })
            .collect::<Vec<_>>();
        sim.restore(&saved);
        for expected in expected {
            sim.step([Input::NEUTRAL]);
            assert_eq!(sim.snapshot(), expected);
        }
    }
}

#[test]
fn cached_combat_uses_its_own_profile_slot_and_cancels_on_live_damage() {
    let mut profile = combat_profile(Combat {
        target_player: Some(1),
        max_damage: 90,
        ..Combat::default()
    });
    profile.goals.insert(
        0,
        Goal::Combat(Combat {
            target_player: Some(0),
            max_damage: 10,
            ..Combat::default()
        }),
    );
    let definition = definition(profile, 2, 120)
        .with_ai_planning_interval(Some(30))
        .unwrap();
    let mut sim = Simulation::from_definition(&definition);
    let mut state = sim.snapshot();
    place(&mut state, 0, -1000.0, 3000.0, 0.0);
    place(&mut state, 1, 1000.0, 3000.0, 0.0);
    place(&mut state, 2, 0.0, 0.0, 80.0);
    state.cars[2].physics.hitmag = definition.cars()[2].maximum_damage() / 2;
    sim.restore(&state);
    sim.step([Input::NEUTRAL; 2]);
    assert_eq!(goal(&sim), Some(GoalKind::Combat(PlayerId(1))));
    sim.step([Input::NEUTRAL; 2]);
    assert_eq!(goal(&sim), Some(GoalKind::Combat(PlayerId(1))));
    let mut state = sim.snapshot();
    state.cars[2].physics.hitmag = definition.cars()[2].maximum_damage() * 95 / 100;
    sim.restore(&state);
    sim.step([Input::NEUTRAL; 2]);
    assert_eq!(goal(&sim), Some(GoalKind::Race));
}

#[test]
fn racers_pass_heavier_traffic_and_wrecks_instead_of_ramming_them() {
    for hz in [21, 120] {
        for wreck in [false, true] {
            let heavy = std::sync::Arc::new(
                CarDefinition::from_rad(
                    include_str!("../../../../assets/models/masheen.rad"),
                    crate::car::BUILTIN_SPECS[13],
                )
                .unwrap(),
            );
            let definition = RaceDefinition::new(
                Track {
                    trackers: vec![],
                    checkpoints: vec![Checkpoint {
                        x: 0,
                        y: 250,
                        z: 100_000,
                        axis: Axis::Z,
                    }],
                    ..Track::default()
                },
                vec![
                    heavy.clone(),
                    CarDefinition::tornado(),
                    CarDefinition::tornado(),
                ],
                0,
            )
            .unwrap()
            .with_bots(1)
            .unwrap()
            .with_tick_hz(hz)
            .unwrap()
            .with_ai_profiles(&[Profile::advanced_racer()])
            .unwrap();
            let mut sim = Simulation::from_definition(&definition);
            let mut start = sim.snapshot();
            place(&mut start, 0, 0.0, 760.0, if wreck { 0.0 } else { 55.0 });
            place(&mut start, 1, 20000.0, -20000.0, 0.0);
            place(&mut start, 2, 350.0, 0.0, 120.0);
            if wreck {
                start.cars[0].physics.dest = true;
                start.cars[0].physics.hitmag = heavy.maximum_damage();
                start.cars[0].progress.eliminated_at = Some(0);
            }
            sim.restore(&start);
            for _ in 0..hz * 6 {
                sim.step([Input::from_bits(Input::UP).unwrap(), Input::NEUTRAL]);
            }
            let state = sim.snapshot();
            let car = &state.cars[2];
            assert!(
                car.progress.eliminated_at.is_none(),
                "{hz} Hz wreck={wreck}: wasted"
            );
            assert!(
                car.body.z > state.cars[0].body.z + 500.0,
                "{hz} Hz wreck={wreck}: failed to pass, z={} traffic_z={} damage={}",
                car.body.z,
                state.cars[0].body.z,
                car.physics.hitmag
            );
        }
    }
}
#[test]
fn an_engaged_attacker_preserves_itself_during_repair_search_and_cooldown() {
    for hz in [21, 120] {
        for can_start_repair in [false, true] {
            for mut profile in [
                Profile::advanced_aggressor(),
                Profile::advanced_hunter(),
                Profile::advanced_ambusher(),
            ] {
                for goal in &mut profile.goals {
                    if let Goal::Repair(config) = goal {
                        config.timeout_ms = 100;
                    }
                }
                let base = definition(profile.clone(), 1, hz);
                let mut track = base.track().clone();
                track.repairs = vec![crate::stage::RepairStation {
                    position: if can_start_repair {
                        [2000, 250, 2200]
                    } else {
                        [50000, 250, 0]
                    },
                    rotated: false,
                    special: false,
                }];
                let def = RaceDefinition::new(track, base.cars().to_vec(), 0)
                    .unwrap()
                    .with_bots(1)
                    .unwrap()
                    .with_ai_profiles(&[profile])
                    .unwrap()
                    .with_tick_hz(hz)
                    .unwrap();
                let mut sim = Simulation::from_definition(&def);
                let mut start = sim.snapshot();
                place(&mut start, 0, 0.0, 3000.0, 0.0);
                place(&mut start, 1, 0.0, 0.0, 0.0);
                sim.restore(&start);
                sim.step([Input::NEUTRAL]);
                assert!(
                    matches!(goal(&sim), Some(GoalKind::Combat(_) | GoalKind::Ambush(_))),
                    "fixture must engage while healthy"
                );
                let mut wounded = sim.snapshot();
                // Preserve the actual engaged AI memory; reset only the test clock
                // so GGRS starts from the same damaged state at frame zero.
                wounded.frame = 0;
                wounded.planning.reset();
                wounded.cars[1].physics.hitmag = def.cars()[1].spec().maxmag * 70 / 100;
                sim.restore(&wounded);
                let mut replay = replay(&sim, &def);
                let mut attempted = false;
                let mut navigating = false;
                for _ in 0..hz / 2 {
                    sim.step([Input::NEUTRAL]);
                    replay.step([Input::NEUTRAL]).unwrap();
                    assert_eq!(sim.snapshot(), replay.snapshot());
                    let state = sim.snapshot();
                    let ai = state.cars[1].ai.as_ref().unwrap();
                    assert!(ai.repair_requested_at().is_some());
                    assert!(
                        !matches!(ai.goal(), Some(GoalKind::Combat(_) | GoalKind::Ambush(_))),
                        "{hz} Hz: failed repair search must not authorize another attack"
                    );
                    attempted |= matches!(ai.goal(), Some(GoalKind::Repair(_)));
                    navigating |= ai.goal() == Some(GoalKind::Race);
                }
                assert_eq!(
                    attempted, can_start_repair,
                    "must exercise either no route or an expired attempt"
                );
                assert!(navigating, "keep navigating during the repair retry");
                let mut healed = sim.snapshot();
                healed.cars[1].physics.hitmag = 0;
                sim.restore(&healed);
                let mut resumed = false;
                for _ in 0..hz {
                    sim.step([Input::NEUTRAL]);
                    resumed |=
                        matches!(goal(&sim), Some(GoalKind::Combat(_) | GoalKind::Ambush(_)));
                }
                assert!(
                    resumed,
                    "healthy attackers can resume when repairs are no longer needed"
                );
            }
        }
    }
}
#[test]
fn route_gap_and_resource_admission_switch_between_racing_and_hunting() {
    for (bot_z, power, damage, expected) in [
        (0., 98., 0, GoalKind::Combat(PlayerId(0))),
        (8000., 98., 0, GoalKind::Race),
        (0., 30., 0, GoalKind::Race),
        (0., 98., 90, GoalKind::Race),
    ] {
        let combat = Combat {
            min_power: 60,
            max_damage: 80,
            max_distance: 15000,
            start_gap: Some(RouteGap {
                min: Some(-1500),
                max: None,
            }),
            ..Combat::default()
        };
        let definition = definition(combat_profile(combat), 1, 21);
        let mut sim = Simulation::from_definition(&definition);
        let mut state = sim.snapshot();
        place(&mut state, 0, 0., 4000., 0.);
        place(&mut state, 1, 0., bot_z, 0.);
        state.cars[1].physics.power = power;
        state.cars[1].physics.hitmag = definition.cars()[1].spec().maxmag * damage / 100;
        sim.restore(&state);
        sim.step([Input::NEUTRAL]);
        assert_eq!(goal(&sim), Some(expected));
    }
}
#[test]
fn survival_supervision_respects_explicit_goal_order_and_opportunistic_repairs() {
    for (strategy, combat_first, attack) in [
        (ResourceStrategy::Survival, false, false),
        (ResourceStrategy::RacePosition, false, true),
        (ResourceStrategy::Survival, true, true),
    ] {
        let mut profile = Profile::advanced_aggressor();
        for goal in &mut profile.goals {
            if let Goal::Repair(config) = goal {
                config.strategy = strategy;
            } else if let Goal::Combat(config) = goal {
                // Isolate supervision/order from opportunistic exchange
                // admission and the preset's safer damage cap.
                config.max_damage = 85;
                config.target = TargetRule::Nearest;
            }
        }
        if combat_first {
            let combat = profile
                .goals
                .iter()
                .position(|goal| matches!(goal, Goal::Combat(_)))
                .unwrap();
            profile.goals.swap(0, combat);
        }
        let def = definition(profile, 1, 120);
        let mut sim = Simulation::from_definition(&def);
        let mut start = sim.snapshot();
        place(&mut start, 0, 0.0, 3000.0, 0.0);
        place(&mut start, 1, 0.0, 0.0, 0.0);
        start.cars[1].physics.hitmag = def.cars()[1].spec().maxmag * 70 / 100;
        sim.restore(&start);
        sim.step([Input::NEUTRAL]);
        assert_eq!(matches!(goal(&sim), Some(GoalKind::Combat(_))), attack);
    }
}
#[test]
fn stalled_pursuits_expire_before_their_lease_and_replay_exactly() {
    for hz in [21, 120] {
        let mut definition = definition(
            combat_profile(Combat {
                pursuit_ms: 10000,
                no_progress_ms: 500,
                cooldown_ms: 5000,
                max_distance: 12000,
                ..Combat::default()
            }),
            1,
            hz,
        );
        let mut track = definition.track().clone();
        track.trackers.push(crate::legacy_physics::Tracker {
            source_object: None,
            x: 0,
            y: 0,
            z: 1000,
            radx: 5000,
            rady: 5000,
            radz: 100,
            xy: 0,
            zy: 90,
            skid: 0,
            damage: 1,
            notwall: false,
        });
        definition = RaceDefinition::new(track, definition.cars().to_vec(), 0)
            .unwrap()
            .with_bots(1)
            .unwrap()
            .with_ai_profiles(std::slice::from_ref(definition.ai_profiles()[0].as_ref()))
            .unwrap()
            .with_tick_hz(hz)
            .unwrap();
        let mut sim = Simulation::from_definition(&definition);
        let mut state = sim.snapshot();
        place(&mut state, 0, 0., 6000., 0.);
        place(&mut state, 1, 0., 0., 0.);
        sim.restore(&state);
        let mut replay = replay(&sim, &definition);
        let mut attacked = false;
        let mut resumed = false;
        for _ in 0..hz * 3 {
            sim.step([Input::NEUTRAL]);
            replay.step([Input::NEUTRAL]).unwrap();
            assert_eq!(sim.snapshot(), replay.snapshot());
            attacked |= goal(&sim) == Some(GoalKind::Combat(PlayerId(0)));
            resumed |= goal(&sim) == Some(GoalKind::Race);
        }
        assert!(attacked && resumed, "{hz} Hz");
        assert!(replay.state.rollbacks > 0);
    }
}
fn ambush_config(wait_ms: u16) -> Ambush {
    Ambush {
        site: AmbushSite::Position {
            position: [0, 0, -3000],
        },
        wait_ms,
        trigger_ms: 600,
        attack: Combat {
            max_distance: 20000,
            min_power: 50,
            start_gap: None,
            cooldown_ms: 4000,
            tactic: CombatTactic::Intercept,
            lead_ms: 1000,
            ..Combat::default()
        },
        ..Ambush::default()
    }
}
fn ambush_profile(config: Ambush) -> Profile {
    let mut profile = Profile::advanced_racer();
    profile.goals.insert(1, Goal::Ambush(config));
    profile
}
#[test]
fn ambusher_waits_without_creeping_or_recovery_then_launches_an_actual_attack() {
    for hz in [21, 120] {
        let definition = definition(ambush_profile(ambush_config(8000)), 1, hz);
        let mut sim = Simulation::from_definition(&definition);
        let mut state = sim.snapshot();
        place(&mut state, 0, 0., -14000., 100.);
        place(&mut state, 1, 0., 3000., 0.);
        state.cars[1].body.xz = 180.0;
        sim.restore(&state);
        let mut replay = replay(&sim, &definition);
        let mut waited = 0;
        let mut attacked = false;
        let mut damage = 0;
        for _ in 0..hz * 8 {
            let inputs = [Input::from_bits(Input::UP).unwrap()];
            sim.step(inputs);
            replay.step(inputs).unwrap();
            let state = sim.snapshot();
            assert_eq!(state, replay.snapshot());
            let bot = &state.cars[1];
            if goal(&sim) == Some(GoalKind::Ambush(PlayerId(0))) {
                waited += 1;
                assert!(
                    bot.physics.speed.abs() < 4.0,
                    "{hz} Hz wait speed={}",
                    bot.physics.speed
                );
                assert!((bot.body.z - 3000.).abs() < 300.0);
                assert_ne!(
                    bot.ai.as_ref().unwrap().controller(),
                    Some(super::ControllerKind::Recovery)
                );
            }
            attacked |= goal(&sim) == Some(GoalKind::Combat(PlayerId(0)));
            damage = damage.max(state.cars.iter().map(|car| car.physics.hitmag).sum::<i32>());
        }
        assert!(
            waited > hz * 2 && attacked && damage > 0,
            "{hz} Hz waited={waited} attacked={attacked} damage={damage}"
        );
        assert!(replay.state.rollbacks > 0);
    }
}
#[test]
fn an_ambush_times_out_when_its_target_stops_approaching() {
    for hz in [21, 120] {
        let definition = definition(ambush_profile(ambush_config(500)), 1, hz);
        let mut sim = Simulation::from_definition(&definition);
        let mut state = sim.snapshot();
        place(&mut state, 0, 0., -5000., 100.);
        place(&mut state, 1, 0., 3000., 0.);
        state.cars[1].body.xz = 180.0;
        sim.restore(&state);
        sim.step([Input::NEUTRAL]);
        assert_eq!(goal(&sim), Some(GoalKind::Ambush(PlayerId(0))));
        let mut state = sim.snapshot();
        place(&mut state, 0, 0., -5000., 0.);
        // Start a fresh replay session from this mid-ambush scenario.
        state.frame = 0;
        state.planning.reset();
        sim.restore(&state);
        let mut replay = replay(&sim, &definition);
        for _ in 0..hz {
            sim.step([Input::NEUTRAL]);
            replay.step([Input::NEUTRAL]).unwrap();
            assert_eq!(sim.snapshot(), replay.snapshot());
        }
        assert_eq!(goal(&sim), Some(GoalKind::Race));
    }
}

#[test]
fn route_ambush_approaches_a_computed_spot_then_intercepts() {
    for hz in [21, 120] {
        let definition = definition(ambush_profile(Ambush::default()), 1, hz);
        let mut sim = Simulation::from_definition(&definition);
        let mut state = sim.snapshot();
        place(&mut state, 0, 0., 0., 240.);
        place(&mut state, 1, 0., 5000., 0.);
        sim.restore(&state);
        let mut replay = replay(&sim, &definition);
        let mut trace = Vec::new();
        let mut approached = false;
        let mut waited = false;
        let mut attacked = false;
        for tick in 0..hz * 6 {
            let inputs = [Input::from_bits(Input::UP).unwrap()];
            sim.step(inputs);
            replay.step(inputs).unwrap();
            assert_eq!(sim.snapshot(), replay.snapshot());
            let state = sim.snapshot();
            let bot = &state.cars[1];
            if tick % (hz / 2) == 0 {
                trace.push((tick, goal(&sim), bot.body.x, bot.body.z, bot.physics.speed));
            }
            if goal(&sim) == Some(GoalKind::Ambush(PlayerId(0))) {
                approached |= bot.body.z > 5200.;
                waited |= (bot.body.z - 6000.).abs() < 400. && bot.physics.speed.abs() < 4.;
            }
            attacked |= goal(&sim) == Some(GoalKind::Combat(PlayerId(0)));
        }
        assert!(
            approached && attacked,
            "{hz} Hz approach={approached} wait={waited} attack={attacked} trace={trace:?}"
        );
    }
}

#[test]
fn leading_masheen_pulls_over_ahead_and_waits_on_an_unannotated_track() {
    let profile = Profile::advanced_ambusher();
    let masheen = CarDefinition::from_rad(
        include_str!("../../../../assets/models/masheen.rad"),
        crate::car_stats::BUILTIN_SPECS[13],
    )
    .unwrap();
    for hz in [21, 120] {
        let track = definition(profile.clone(), 1, hz).track().clone();
        let definition = RaceDefinition::new(
            track,
            vec![
                CarDefinition::tornado(),
                std::sync::Arc::new(masheen.clone()),
            ],
            0,
        )
        .unwrap()
        .with_bots(1)
        .unwrap()
        .with_ai_profiles(std::slice::from_ref(&profile))
        .unwrap()
        .with_tick_hz(hz)
        .unwrap();
        let mut sim = Simulation::from_definition(&definition);
        let mut state = sim.snapshot();
        place(&mut state, 0, 0., 0., 100.);
        place(&mut state, 1, 500., 8500., 0.);
        sim.restore(&state);
        let mut replay = replay(&sim, &definition);
        let mut waited = 0;
        let mut approached = false;
        let mut attacked = false;
        for tick in 0..hz * 7 {
            let input = [if tick < hz * 2 {
                Input::NEUTRAL
            } else {
                Input::from_bits(Input::UP).unwrap()
            }];
            sim.step(input);
            replay.step(input).unwrap();
            let state = sim.snapshot();
            assert_eq!(state, replay.snapshot());
            let bot = &state.cars[1];
            if goal(&sim) == Some(GoalKind::Ambush(PlayerId(0))) {
                assert!(bot.body.z >= 8500.0, "ambush must not turn back");
                approached |= bot.body.z > 8700.0;
                waited += u32::from(bot.body.z > 9100.0 && bot.physics.speed.abs() < 4.0);
            }
            attacked |= goal(&sim) == Some(GoalKind::Combat(PlayerId(0)));
        }
        assert!(
            approached && waited > 0 && attacked,
            "{hz} Hz: {approached}, {waited}, {attacked}"
        );
    }
}

#[test]
fn authored_ambushes_reject_unsupported_levels_and_obstructed_approaches() {
    for blocked in [false, true] {
        let mut config = ambush_config(4000);
        if !blocked {
            config.site = AmbushSite::Position {
                position: [0, 5000, -3000],
            };
        }
        let profile = ambush_profile(config);
        let base = definition(profile.clone(), 1, 21);
        let mut track = base.track().clone();
        if blocked {
            track.trackers.push(crate::legacy_physics::Tracker {
                source_object: None,
                x: 0,
                y: 0,
                z: 1500,
                radx: 5000,
                rady: 5000,
                radz: 100,
                xy: 0,
                zy: 90,
                skid: 0,
                damage: 1,
                notwall: false,
            });
        }
        let definition = RaceDefinition::new(track, base.cars().to_vec(), 0)
            .unwrap()
            .with_bots(1)
            .unwrap()
            .with_ai_profiles(&[profile])
            .unwrap();
        let mut sim = Simulation::from_definition(&definition);
        let mut state = sim.snapshot();
        place(&mut state, 0, 0., -5000., 100.);
        place(&mut state, 1, 0., 0., 0.);
        sim.restore(&state);
        sim.step([Input::NEUTRAL]);
        assert_eq!(goal(&sim), Some(GoalKind::Race));
    }
}

#[test]
fn human_target_groups_handle_multiple_humans_and_ai_slots() {
    for (group, finished, expected) in [
        (TargetGroup::Any, 0, Some(2)),
        (TargetGroup::PreferHumans, 0, Some(1)),
        (TargetGroup::Humans, 0, Some(1)),
        (TargetGroup::PreferHumans, 1, Some(0)),
        (TargetGroup::PreferHumans, 2, Some(2)),
        (TargetGroup::Humans, 2, None),
    ] {
        let profile = combat_profile(Combat {
            target_group: group,
            max_distance: 15000,
            ..Combat::default()
        });
        let base = definition(profile.clone(), 3, 21);
        let definition = RaceDefinition::new(base.track().clone(), base.cars().to_vec(), 0)
            .unwrap()
            .with_bots(2)
            .unwrap()
            .with_ai_profiles(&[profile])
            .unwrap();
        let mut sim = Simulation::from_definition(&definition);
        let mut state = sim.snapshot();
        place(&mut state, 0, 0., 8000., 0.);
        place(&mut state, 1, 0., 4000., 0.);
        place(&mut state, 2, 0., 1000., 0.);
        place(&mut state, 3, 0., 0., 0.);
        if finished >= 1 {
            state.cars[1].progress.finished_at = Some(0);
        }
        if finished >= 2 {
            state.cars[0].progress.finished_at = Some(0);
        }
        sim.restore(&state);
        let mut replay = replay(&sim, &definition);
        sim.step([Input::NEUTRAL; 2]);
        replay.step([Input::NEUTRAL; 2]).unwrap();
        assert_eq!(sim.snapshot(), replay.snapshot());
        assert_eq!(
            goal(&sim),
            Some(expected.map_or(GoalKind::Race, |id| GoalKind::Combat(PlayerId(id))))
        );
        assert!(
            sim.ai_observations()
                .iter()
                .all(|car| car.human == (car.id.0 < 2))
        );
    }
}

#[test]
fn checkpoint_ambushes_rank_humans_and_bots_using_the_configured_group() {
    for (group, slot, expected) in [
        (TargetGroup::Any, None, 1),
        (TargetGroup::Humans, None, 0),
        (TargetGroup::PreferHumans, None, 0),
        (TargetGroup::Any, Some(0), 0),
    ] {
        let profile = ambush_profile(Ambush {
            attack: Combat {
                target: TargetRule::Leader,
                target_group: group,
                target_player: slot,
                ..Combat::default()
            },
            ..Ambush::default()
        });
        let mut track = definition(profile.clone(), 1, 21).track().clone();
        track.ambush_traps = vec![AmbushTrap {
            position: [0, 0, 0],
            setup_after: 0,
            launch_after: 1,
            launch_near: [0, -3000],
            launch_radius: 3000,
        }];
        let definition = RaceDefinition::new(track, vec![CarDefinition::tornado(); 3], 0)
            .unwrap()
            .with_bots(2)
            .unwrap()
            .with_ai_profiles(&[Profile::focused_racer(), profile])
            .unwrap()
            .with_tick_hz(21)
            .unwrap();
        let mut sim = Simulation::from_definition(&definition);
        let mut setup = sim.snapshot();
        place(&mut setup, 0, -1200., 3500., 0.);
        place(&mut setup, 1, 0., 2400., 0.);
        place(&mut setup, 2, 0., 0., 0.);
        setup.race.standings = vec![PlayerId(1), PlayerId(0), PlayerId(2)];
        for (progress, expected_goal) in [
            (0, GoalKind::Ambush(PlayerId(expected))),
            (1, GoalKind::Combat(PlayerId(expected))),
        ] {
            let mut state = setup.clone();
            for car in &mut state.cars[..2] {
                car.progress.next_checkpoint = progress;
            }
            sim.restore(&state);
            let mut replay = replay(&sim, &definition);
            sim.step([Input::NEUTRAL]);
            replay.step([Input::NEUTRAL]).unwrap();
            assert_eq!(sim.snapshot(), replay.snapshot());
            assert_eq!(goal(&sim), Some(expected_goal), "{group:?} {slot:?}");
        }
    }
}

#[test]
fn track_spots_can_be_used_by_different_car_models_and_replay() {
    for model in [0, 3, 13] {
        for hz in [21, 120] {
            let profile = ambush_profile(Ambush {
                attack: Combat {
                    start_gap: None,
                    max_distance: 20000,
                    ..Combat::default()
                },
                ..Ambush::default()
            });
            let base = definition(profile.clone(), 1, hz);
            let mut track = base.track().clone();
            // Skip the unusable level and select the shared road-level spot.
            track.ambush_spots = vec![[0, 5000, -3000], [0, 0, -3000]];
            let source = match model {
                3 => include_str!("../../../../assets/models/lescrab.rad"),
                13 => include_str!("../../../../assets/models/masheen.rad"),
                _ => include_str!("../../../../assets/models/2000tornados.rad"),
            };
            let bot =
                CarDefinition::from_rad(source, crate::car_stats::BUILTIN_SPECS[model]).unwrap();
            let definition = RaceDefinition::new(
                track,
                vec![base.cars()[0].clone(), std::sync::Arc::new(bot)],
                0,
            )
            .unwrap()
            .with_bots(1)
            .unwrap()
            .with_ai_profiles(&[profile])
            .unwrap()
            .with_tick_hz(hz)
            .unwrap();
            let mut sim = Simulation::from_definition(&definition);
            let mut state = sim.snapshot();
            place(&mut state, 0, 0., -7000., 100.);
            place(&mut state, 1, 0., 3000., 0.);
            state.cars[1].body.xz = 180.0;
            sim.restore(&state);
            let mut replay = replay(&sim, &definition);
            for _ in 0..hz {
                sim.step([Input::NEUTRAL]);
                replay.step([Input::NEUTRAL]).unwrap();
                assert_eq!(sim.snapshot(), replay.snapshot());
                assert_eq!(goal(&sim), Some(GoalKind::Ambush(PlayerId(0))));
                assert!(sim.snapshot().cars[1].physics.speed.abs() < 4.0);
            }
            assert!(replay.state.rollbacks > 0);
        }
    }
}

#[test]
fn default_racer_routes_around_a_solid_blocker_and_replays() {
    for hz in [21, 120] {
        let mut track = definition(Profile::advanced_racer(), 1, hz).track().clone();
        track.trackers.push(crate::legacy_physics::Tracker {
            source_object: None,
            x: 0,
            y: 0,
            z: 6000,
            radx: 500,
            rady: 1000,
            radz: 200,
            xy: 0,
            zy: 90,
            skid: 0,
            damage: 1,
            notwall: false,
        });
        let definition = RaceDefinition::new(track, vec![CarDefinition::tornado(); 2], 0)
            .unwrap()
            .with_bots(1)
            .unwrap()
            .with_ai_profiles(&[Profile::advanced_racer()])
            .unwrap()
            .with_tick_hz(hz)
            .unwrap();
        let mut sim = Simulation::from_definition(&definition);
        let mut state = sim.snapshot();
        place(&mut state, 0, 20_000.0, 0.0, 0.0);
        place(&mut state, 1, 0.0, 0.0, 200.0);
        sim.restore(&state);
        let mut replay = replay(&sim, &definition);
        let mut passed = false;
        let mut sensed_contact = false;
        let index = crate::ai::perception::TrackIndex::new(definition.track());
        for _ in 0..hz * 10 {
            let previous = sim.snapshot().cars[1].continuous_world_position();
            let contact = sim.snapshot().cars[1].integration.wall_contact;
            sim.step([Input::NEUTRAL]);
            assert_eq!(sim.ai_observations()[1].contact.wall, contact);
            sensed_contact |= contact;
            replay.step([Input::NEUTRAL]).unwrap();
            let state = sim.snapshot();
            assert_eq!(state, replay.snapshot());
            let car = &state.cars[1];
            // Check the actual swept footprint, including coarse ticks which
            // could skip a thin face. After clearing the solid's far edge the
            // car may merge back; a fixed downstream X band is not a collision.
            assert!(
                index
                    .view(definition.track())
                    .wall_clearance(
                        previous,
                        car.continuous_world_position(),
                        sim.ai_observations()[1].radius,
                    )
                    .is_none(),
                "{hz} Hz crossed the blocker: x={} z={}",
                car.body.x,
                car.body.z
            );
            if car.body.z > 9000.0 {
                passed = true;
                break;
            }
        }
        assert!(
            passed,
            "{hz} Hz remained stuck: x={} z={}",
            sim.snapshot().cars[1].body.x,
            sim.snapshot().cars[1].body.z
        );
        assert!(
            !sensed_contact,
            "proactive avoidance should clear this blocker without contact"
        );
        assert!(replay.state.rollbacks > 0);
    }
}

#[test]
fn displaced_racer_merges_forward_and_clears_the_checkpoint_with_rollback() {
    for hz in [21, 120] {
        let definition = definition(Profile::advanced_racer(), 1, hz);
        let mut sim = Simulation::from_definition(&definition);
        let mut state = sim.snapshot();
        place(&mut state, 0, -20000., 0., 0.);
        place(&mut state, 1, 4000., 3000., 200.);
        // A side impact leaves both lateral displacement and lateral velocity.
        state.cars[1].physics.scx.fill(60.);
        sim.restore(&state);
        let mut replay = replay(&sim, &definition);
        let mut cleared = false;
        for _ in 0..hz * 12 {
            sim.step([Input::NEUTRAL]);
            replay.step([Input::NEUTRAL]).unwrap();
            let state = sim.snapshot();
            assert_eq!(state, replay.snapshot());
            if state.cars[1].progress.next_checkpoint == 1 {
                cleared = true;
                break;
            }
        }
        assert!(
            cleared,
            "{hz} Hz displaced racer did not reach the next gate"
        );
        assert!(replay.state.rollbacks > 0);
    }
}

#[test]
fn a_nearby_passing_target_remains_valid_without_a_point_interception_solution() {
    use super::{Contact, Context, Observation, TrackIndex, prediction, targeting};
    let definition = definition(Profile::default(), 1, 21);
    let mut sim = Simulation::from_definition(&definition);
    sim.step([Input::NEUTRAL]);
    let snapshot = sim.snapshot();
    let car = &snapshot.cars[0];
    let me = Observation {
        id: PlayerId(1),
        human: false,
        position: [400.0, 44.0, -5700.0],
        velocity: [0.0; 3],
        handling: crate::legacy_physics::TORNADO,
        wheel_offset: 44.0,
        wheelbase: 200.0,
        route: None,
        radius: 65.0,
        pose: car.world_pose(),
        contact: Contact::default(),
        speed: 0.0,
        power: 98.0,
        power_reserve_seconds: 0.0,
        attitude: [0.0; 2],
        air_control: [0.0; 4],
        aerial_control: crate::air_control::AerialControl::Ready,
        steering: 0.0,
        stunt: crate::legacy_physics::StuntProgress::default(),
        active: true,
        damage: 0,
        progress: 0,
        checkpoint_distance: 0.0,
    };
    let mut target = me.clone();
    target.id = PlayerId(0);
    target.human = true;
    let mut cars = [target, me];
    cars[1].position = [400.0, 44.0, -5700.0];
    cars[0].position = [0.0, 44.0, -5750.0];
    cars[0].velocity = [0.0, 0.0, -282.0];
    let index = TrackIndex::new(definition.track());
    let race = crate::rules::RaceState::default();
    let context = Context {
        planning_lead: 0,
        prediction: None,
        me: &cars[1],
        cars: &cars,
        track: definition.track(),
        index: &index,
        progress: &snapshot.cars[0].progress,
        race: &race,
        hz: 21,
    };
    let config = Combat {
        max_intercept_ms: Some(6000),
        ..Combat::default()
    };
    assert!(prediction::intercept_time(context.me, &cars[0]).is_none());
    assert!(
        targeting::eligible(&context, &config, &cars[0]),
        "a point-pursuit estimate must not invalidate an otherwise valid commitment"
    );
    assert!(
        !targeting::interceptible(&context, &config, &cars[0]),
        "new ordinary pursuits must still respect the interception admission limit"
    );
    let mut eliminated = cars[0].clone();
    eliminated.active = false;
    assert!(!targeting::eligible(&context, &config, &eliminated));
}

#[test]
fn racing_attacks_follow_the_race_situation_and_replay() {
    for hz in [21, 120] {
        for (alone, ahead, lateral, attack) in [
            (false, true, 0.0, true),
            (false, true, 3000.0, false),
            (true, true, 3000.0, true),
            (true, false, 3000.0, false),
        ] {
            let def = definition(
                combat_profile(Combat {
                    target: TargetRule::RaceThreat,
                    max_distance: 15000,
                    max_intercept_ms: Some(5000),
                    ..Combat::default()
                }),
                2,
                hz,
            );
            let mut sim = Simulation::from_definition(&def);
            let mut state = sim.snapshot();
            place(
                &mut state,
                0,
                lateral,
                if ahead { 3000.0 } else { -3000.0 },
                0.0,
            );
            place(&mut state, 1, 10000.0, -10000.0, 0.0);
            place(&mut state, 2, 0.0, 0.0, 200.0);
            if alone {
                state.cars[1].progress.eliminated_at = Some(0);
            }
            sim.restore(&state);
            let mut replay = replay(&sim, &def);
            sim.step([Input::NEUTRAL; 2]);
            replay.step([Input::NEUTRAL; 2]).unwrap();
            assert_eq!(sim.snapshot(), replay.snapshot());
            assert_eq!(
                matches!(goal(&sim), Some(GoalKind::Combat(PlayerId(0)))),
                attack,
                "hz={hz} alone={alone} ahead={ahead} lateral={lateral} goal={:?}",
                goal(&sim)
            );
            if !alone && ahead && lateral > 0.0 {
                let mut last_rival = sim.snapshot();
                last_rival.frame = 0;
                last_rival.planning.reset();
                last_rival.cars[1].progress.eliminated_at = Some(0);
                sim.restore(&last_rival);
                let mut replay = self::replay(&sim, &def);
                sim.step([Input::NEUTRAL; 2]);
                replay.step([Input::NEUTRAL; 2]).unwrap();
                assert_eq!(sim.snapshot(), replay.snapshot());
                assert_eq!(goal(&sim), Some(GoalKind::Combat(PlayerId(0))));
            }
            if attack {
                // The attacker has overtaken the final rival; winning by racing
                // is now preferable to turning back to continue the attack.
                let mut overtook = sim.snapshot();
                overtook.frame = 0;
                overtook.planning.reset();
                place(&mut overtook, 0, lateral, -3000.0, 0.0);
                sim.restore(&overtook);
                let mut replay = self::replay(&sim, &def);
                sim.step([Input::NEUTRAL; 2]);
                replay.step([Input::NEUTRAL; 2]).unwrap();
                assert_eq!(sim.snapshot(), replay.snapshot());
                assert_eq!(goal(&sim), Some(GoalKind::Race));
            }
        }
    }
}

#[test]
fn racing_attacks_prefer_the_leader_over_a_closer_trailing_threat() {
    let def = definition(
        combat_profile(Combat {
            target: TargetRule::RaceThreat,
            max_distance: 15000,
            ..Combat::default()
        }),
        2,
        120,
    );
    let mut sim = Simulation::from_definition(&def);
    let mut state = sim.snapshot();
    place(&mut state, 0, 0.0, 2000.0, 0.0);
    place(&mut state, 1, 0.0, 5000.0, 0.0);
    state.race.standings = vec![PlayerId(1), PlayerId(0), PlayerId(2)];
    place(&mut state, 2, 0.0, 0.0, 200.0);
    sim.restore(&state);
    sim.step([Input::NEUTRAL; 2]);
    assert_eq!(goal(&sim), Some(GoalKind::Combat(PlayerId(1))));
}

#[test]
fn overlapping_traps_follow_the_leaders_lane_and_ignore_trailing_rivals() {
    use super::{Context, TrackIndex, ambush::AmbushMemory};
    let def = definition(Profile::advanced_ambusher(), 2, 21);
    let mut track = def.track().clone();
    track.ambush_traps = [-3000, 3000]
        .map(|x| AmbushTrap {
            position: [x, 0, -1000],
            setup_after: 0,
            launch_after: 1,
            launch_near: [x, -4000],
            launch_radius: 500,
        })
        .to_vec();
    let index = TrackIndex::new(&track);
    let mut sim = Simulation::from_definition(&def);
    sim.step([Input::NEUTRAL; 2]);
    let mut snapshot = sim.snapshot();
    let mut cars = sim.ai_observations().to_vec();
    cars[2].position = [-2500., 44., 0.];
    cars[2].contact.wheel_support = true;
    cars[2].power = 98.;
    cars[0].position = [-3000., 44., -4000.];
    cars[1].position = [3000., 44., -4000.];
    let mut memory = AmbushMemory::default();
    let mut config = Ambush::default();
    config.attack.target = TargetRule::Leader;
    for (leader, x, progress, expected) in [
        (1, 3000., 0, Some(3000)),
        (1, -2700., 0, Some(-3000)),
        (1, 3000., 0, Some(3000)),
        (0, 3000., 0, Some(-3000)),
        (1, 3000., 2, None),
    ] {
        cars[1].position[0] = x;
        cars[1].progress = progress;
        snapshot.race.standings = vec![PlayerId(leader), PlayerId(1 - leader), PlayerId(2)];
        let ctx = Context {
            planning_lead: 0,
            prediction: None,
            me: &cars[2],
            cars: &cars,
            track: &track,
            index: &index,
            progress: &snapshot.cars[2].progress,
            race: &snapshot.race,
            hz: 21,
        };
        let plan = memory.goal(&ctx, &config);
        assert_eq!(
            plan.map(|p| (p.kind, p.target[0])),
            expected.map(|site| (GoalKind::Ambush(PlayerId(leader)), site))
        );
    }
}
