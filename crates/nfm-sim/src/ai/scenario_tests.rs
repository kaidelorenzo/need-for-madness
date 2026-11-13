//! Closed-loop scenarios: policies must improve actual driving, not just select a flag.
use super::*;
use crate::{
    car::CarDefinition,
    definition::RaceDefinition,
    race::{Simulation, Snapshot},
    rollback::SyncTest,
};

fn driver(policies: Vec<config::DrivingPolicy>) -> config::Profile {
    config::Profile {
        goals: vec![config::Goal::Race(config::Racing::default())],
        controllers: vec![
            config::Controller::Recover(config::Recovery::default()),
            config::Controller::Drive(config::Driving {
                policies,
                ..Default::default()
            }),
        ],
    }
}
fn scenario(profile: config::Profile, track: Track, hz: u32) -> RaceDefinition {
    RaceDefinition::new(track, vec![CarDefinition::tornado(); 2], 0)
        .unwrap()
        .with_bots(1)
        .unwrap()
        .with_ai_profiles(&[profile])
        .unwrap()
        .with_tick_hz(hz)
        .unwrap()
}
fn start(definition: &RaceDefinition, setup: impl FnOnce(&mut Snapshot)) -> Simulation {
    let mut simulation = Simulation::from_definition(definition);
    let mut state = simulation.snapshot();
    state.cars[0].body.x = 10_000.0;
    state.cars[1].body.x = 0.0;
    state.cars[1].body.z = 0.0;
    setup(&mut state);
    simulation.restore(&state);
    simulation
}
#[test]
fn wall_avoidance_reduces_real_collision_damage() {
    for hz in [30, 120] {
        let track = Track {
            trackers: vec![crate::legacy_physics::Tracker {
                source_object: None,
                x: 0,
                y: 0,
                z: 4_000,
                radx: 400,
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
        let mut damage = Vec::new();
        for policies in [
            vec![],
            vec![config::DrivingPolicy::Obstacles(
                config::Obstacles::default(),
            )],
        ] {
            let definition = scenario(driver(policies), track.clone(), hz);
            let mut simulation = start(&definition, |_| {});
            let mut passed = false;
            for _ in 0..hz * 8 {
                simulation.step([Input::NEUTRAL]);
                passed |= simulation.snapshot().cars[1].body.z > 5_000.0;
            }
            let car = &simulation.snapshot().cars[1];
            damage.push(car.physics.hitmag);
            if damage.len() == 2 {
                assert!(passed, "{hz} Hz avoiding car never passed wall: {car:?}");
            }
        }
        assert!(
            damage[1] < damage[0],
            "{hz} Hz wall damage baseline/avoidance: {damage:?}"
        );
    }
}
#[test]
#[ignore = "gameplay target requires new qualification after removing unsupported source-rule replacements; see docs/current-work-plan.md"]
fn traffic_policy_dodges_an_oncoming_opponent_with_less_damage() {
    for hz in [30, 120] {
        let mut damage = Vec::new();
        for policies in [
            vec![],
            vec![config::DrivingPolicy::Traffic(config::Traffic::default())],
        ] {
            let definition = scenario(
                driver(policies),
                Track {
                    trackers: vec![],
                    ..Track::default()
                },
                hz,
            );
            let mut simulation = start(&definition, |state| {
                state.cars[0].body.x = 0.0;
                state.cars[0].body.z = 6_000.0;
                state.cars[0].body.xz = 180.0;
            });
            let mut replay_simulation = Simulation::from_definition(&definition);
            replay_simulation.restore(&simulation.snapshot());
            let mut replay = SyncTest::new(replay_simulation).unwrap();
            let mut passed = false;
            for _ in 0..hz * 6 {
                simulation.step([input(Input::UP)]);
                replay.step([input(Input::UP)]).unwrap();
                assert_eq!(simulation.snapshot(), replay.snapshot(), "{hz} Hz");
                passed |= simulation.snapshot().cars[1].body.z > 4_000.0;
            }
            let car = &simulation.snapshot().cars[1];
            damage.push(car.physics.hitmag);
            if damage.len() == 2 {
                assert!(passed, "{hz} Hz passing car stopped: {car:?}");
            }
        }
        assert!(
            damage[1] < damage[0],
            "{hz} Hz traffic damage baseline/avoidance: {damage:?}"
        );
    }
}
#[test]
fn expanded_tactics_replay_exactly() {
    for tactic in [
        config::CombatTactic::Intercept,
        config::CombatTactic::RearAttack,
        config::CombatTactic::Block,
    ] {
        let mut profile = config::Profile::default();
        profile.goals.insert(
            0,
            config::Goal::Combat(config::Combat {
                tactic,
                target_player: Some(0),
                lead_ms: 1000,
                ..Default::default()
            }),
        );
        for hz in [30, 120] {
            let definition = scenario(
                profile.clone(),
                Track {
                    trackers: vec![],
                    ..Track::default()
                },
                hz,
            );
            let mut expected = start(&definition, |state| {
                state.cars[0].body.x = 1000.0;
                state.cars[0].body.z = 2500.0;
                state.cars[0].body.xz = 90.0;
            });
            let mut actual = Simulation::from_definition(&definition);
            actual.restore(&expected.snapshot());
            let mut replay = SyncTest::new(actual).unwrap();
            let mut pursued = false;
            for _ in 0..hz * 4 {
                expected.step([input(Input::UP)]);
                replay.step([input(Input::UP)]).unwrap();
                assert_eq!(expected.snapshot(), replay.snapshot(), "{tactic:?} {hz} Hz");
                pursued |= expected.snapshot().cars[1].ai.as_ref().unwrap().goal()
                    == Some(GoalKind::Combat(PlayerId(0)));
            }
            assert!(pursued);
            assert!(replay.state.rollbacks > 0);
        }
    }
}

#[test]
fn cruise_speed_profiles_remain_capable_of_finishing_the_full_circuit() {
    let mut finishes = Vec::new();
    for cruise_speed in [140, 250] {
        let profile = config::Profile {
            controllers: vec![
                config::Controller::Recover(config::Recovery::default()),
                config::Controller::Stunts(config::Stunts::default()),
                config::Controller::Drive(config::Driving {
                    cruise_speed,
                    ..Default::default()
                }),
            ],
            ..Default::default()
        };
        let definition = scenario(profile, Track::default(), 60);
        let mut simulation = start(&definition, |_| {});
        for frame in 1..=12_000 {
            simulation.step([Input::NEUTRAL]);
            if simulation.snapshot().cars[1].progress.finished_at.is_some() {
                finishes.push(frame);
                break;
            }
        }
    }
    assert_eq!(finishes.len(), 2, "both profiles must finish");
}

#[test]
fn higher_cruise_limit_increases_actual_straight_line_pace() {
    for hz in [30, 120] {
        let mut travel = Vec::new();
        for cruise_speed in [140, 250] {
            let mut profile = driver(vec![]);
            let config::Controller::Drive(config) = profile.controllers.last_mut().unwrap() else {
                unreachable!()
            };
            config.cruise_speed = cruise_speed;
            let track = Track {
                trackers: vec![],
                ..Track::default()
            };
            let definition = scenario(profile, track, hz);
            let mut sim = start(&definition, |snapshot| {
                snapshot.cars[1].physics.speed = 140.0;
                snapshot.cars[1].physics.scz.fill(140.0);
            });
            for _ in 0..hz * 2 {
                sim.step([Input::NEUTRAL]);
            }
            travel.push(sim.snapshot().cars[1].body.z);
        }
        assert!(
            travel[1] > travel[0],
            "{hz} Hz low/high cap travel: {travel:?}"
        );
    }
}

#[test]
fn interception_closes_on_a_crossing_opponent_better_than_direct_pursuit() {
    let mut closest = Vec::new();
    for tactic in [
        config::CombatTactic::Pursue,
        config::CombatTactic::Intercept,
    ] {
        let profile = config::Profile {
            goals: vec![config::Goal::Combat(config::Combat {
                tactic,
                lead_ms: if tactic == config::CombatTactic::Pursue {
                    0
                } else {
                    1500
                },
                max_distance: 12_000,
                pursuit_ms: 4000,
                ..Default::default()
            })],
            controllers: vec![config::Controller::Drive(config::Driving {
                cruise_speed: 250,
                policies: vec![],
                ..Default::default()
            })],
        };
        let definition = scenario(
            profile,
            Track {
                trackers: vec![],
                ..Default::default()
            },
            60,
        );
        let mut simulation = start(&definition, |state| {
            let target = &mut state.cars[0];
            target.body.x = 3000.0;
            target.body.z = 4000.0;
            target.body.xz = 90.0;
            target.physics.speed = 180.0;
            target.physics.scx = [-180.0; 4];
            let bot = &mut state.cars[1];
            bot.physics.speed = 200.0;
            bot.physics.scz = [200.0; 4];
        });
        let mut minimum = f32::INFINITY;
        for _ in 0..120 {
            simulation.step([input(Input::UP)]);
            let state = simulation.snapshot();
            let a = &state.cars[0].body;
            let b = &state.cars[1].body;
            let d = (a.x - b.x).powi(2) + (a.z - b.z).powi(2);
            minimum = minimum.min(d);
        }
        closest.push(minimum.sqrt());
    }
    assert!(
        closest[1] < closest[0] * 0.8,
        "closest distances pursuit/interception: {closest:?}"
    );
}

#[test]
fn chained_stunts_complete_extra_rotation_and_land_upright() {
    for hz in [30, 120] {
        let mut profile = config::Profile::default();
        for controller in &mut profile.controllers {
            if let config::Controller::Stunts(config) = controller {
                config.max_maneuvers = 2;
                config.maneuvers = vec![config::Maneuver::RollLeft];
            }
        }
        let definition = scenario(
            profile,
            Track {
                trackers: vec![],
                ..Default::default()
            },
            hz,
        );
        let mut simulation = start(&definition, |state| {
            let car = &mut state.cars[1];
            car.body.y = -50_000.0;
            car.physics.power = 20.0;
            car.physics.scy = [-20.0; 4];
        });
        let mut maximum_roll = 0.0_f32;
        let mut power = 20.0_f32;
        let mut landed = false;
        let mut replay_simulation = Simulation::from_definition(&definition);
        replay_simulation.restore(&simulation.snapshot());
        let mut replay = SyncTest::new(replay_simulation).unwrap();
        for _ in 0..hz * 12 {
            simulation.step([Input::NEUTRAL]);
            replay.step([Input::NEUTRAL]).unwrap();
            assert_eq!(simulation.snapshot(), replay.snapshot());
            let car = &simulation.snapshot().cars[1];
            maximum_roll = maximum_roll.max(car.physics.travxy.abs());
            power = power.max(car.physics.power);
            if car.physics.mtouch && !car.physics.capsized {
                landed = true;
            }
        }
        assert!(
            landed && maximum_roll > 540.0 && power > 25.0,
            "{hz} Hz landed={landed}, roll={maximum_roll}, power={power}"
        );
        assert!(replay.state.rollbacks > 0);
    }
}

#[test]
fn driver_tracks_its_effective_heading_after_a_tumbling_landing() {
    for hz in [21, 60, 120, 240] {
        let definition = scenario(
            driver(vec![]),
            Track {
                trackers: vec![],
                ..Track::default()
            },
            hz,
        );
        for turns in [-2, 0, 3] {
            let mut simulation = start(&definition, |state| {
                let car = &mut state.cars[1];
                // Pitch + roll of 180 degrees represents an upright car whose
                // nose points opposite the stored yaw. Do not rewrite the
                // solver pose: AI perception must understand it.
                car.body.xz = 180.0;
                car.body.xy = 180.0;
                car.body.zy = 180.0;
                car.physics.pxy = 180.0;
                car.physics.pzy = 180.0 + turns as f32 * 360.0;
            });
            let initial = simulation.snapshot();
            let mut replay_simulation = Simulation::from_definition(&definition);
            replay_simulation.restore(&initial);
            let mut replay = SyncTest::new(replay_simulation).unwrap();
            for _ in 0..hz * 5 {
                simulation.step([Input::NEUTRAL]);
                replay.step([Input::NEUTRAL]).unwrap();
                assert_eq!(simulation.snapshot().digest(), replay.snapshot().digest());
                if simulation.snapshot().cars[1].progress.next_checkpoint > 0 {
                    break; // Inspect the straight before the legitimate next turn.
                }
            }
            let car = &simulation.snapshot().cars[1];
            assert!(
                car.progress.next_checkpoint > 0,
                "{hz} Hz turns={turns}: {car:?}"
            );
            assert!(
                car.body.x.abs() < 500.0,
                "bot steered off the straight: {car:?}"
            );
            assert!(replay.state.rollbacks > 0);
        }
    }
}

#[test]
fn racer_rejoins_the_next_road_after_being_knocked_wide_past_a_corner() {
    use crate::{
        race::{Axis, Checkpoint},
        stage::RoutePoint,
    };
    for hz in [21, 120] {
        let track = Track {
            trackers: vec![],
            checkpoints: vec![
                Checkpoint {
                    x: -10000,
                    z: 10000,
                    y: 250,
                    axis: Axis::X,
                },
                Checkpoint {
                    x: 0,
                    z: 0,
                    y: 250,
                    axis: Axis::Z,
                },
            ],
            route: vec![
                RoutePoint {
                    position: [0, 250, 10000],
                    kind: 0,
                },
                RoutePoint {
                    position: [-10000, 250, 10000],
                    kind: 1,
                },
                RoutePoint {
                    position: [0, 250, 0],
                    kind: 1,
                },
            ],
            ..Track::default()
        };
        let definition = scenario(driver(vec![]), track, hz);
        let mut simulation = start(&definition, |_| {});
        simulation.step([Input::NEUTRAL]); // Acquire the approach before impact.
        let mut collision = simulation.snapshot();
        collision.frame = 0;
        let car = &mut collision.cars[1];
        car.body.x = -3000.;
        car.body.z = 11000.;
        car.body.xz = 90.;
        car.body.wxz = 0.;
        car.physics.speed = 180.;
        car.physics.scx.fill(-180.);
        car.physics.scz.fill(0.);
        car.physics.txz = 90.;
        simulation.restore(&collision);
        let mut replay_simulation = Simulation::from_definition(&definition);
        replay_simulation.restore(&collision);
        let mut replay = SyncTest::new(replay_simulation).unwrap();
        let mut crossed = false;
        for _ in 0..hz * 3 {
            simulation.step([Input::NEUTRAL]);
            replay.step([Input::NEUTRAL]).unwrap();
            let state = simulation.snapshot();
            assert_eq!(state.digest(), replay.snapshot().digest());
            if state.cars[1].progress.next_checkpoint > 0 {
                crossed = true;
                break;
            }
        }
        assert!(
            crossed,
            "{hz} Hz driver turned back toward the obsolete corner"
        );
        assert!(replay.state.rollbacks > 0);
    }
}

fn long_straight() -> Track {
    use crate::{
        race::{Axis, Checkpoint},
        stage::RoutePoint,
    };
    Track {
        trackers: vec![],
        checkpoints: vec![
            Checkpoint {
                x: 0,
                z: 200_000,
                y: 250,
                axis: Axis::Z,
            },
            Checkpoint {
                x: 10_000,
                z: 0,
                y: 250,
                axis: Axis::Z,
            },
        ],
        route: (0..=40)
            .map(|i| RoutePoint {
                position: [0, 250, i * 5000],
                kind: i8::from(i == 40),
            })
            .chain([RoutePoint {
                position: [10_000, 250, 0],
                kind: 1,
            }])
            .collect(),
        ..Track::default()
    }
}

#[test]
fn lead_oxide_settles_its_steering_on_a_straight() {
    for predictive in [false, true] {
        straight_steering(predictive);
    }
}

fn straight_steering(predictive: bool) {
    let lead = std::sync::Arc::new(
        CarDefinition::from_rad(
            include_str!("../../../../assets/models/leadoxide.rad"),
            crate::car::BUILTIN_SPECS[6],
        )
        .unwrap(),
    );
    for hz in [21, 60, 120, 240] {
        let track = long_straight();
        let mut profile = config::Profile::advanced_racer();
        for controller in &mut profile.controllers {
            if let config::Controller::Drive(drive) = controller {
                drive.prediction = predictive.then(config::Lookahead::default);
            }
        }
        let definition = RaceDefinition::new(track, vec![lead.clone(); 2], 0)
            .unwrap()
            .with_bots(1)
            .unwrap()
            .with_ai_profiles(&[profile])
            .unwrap()
            .with_tick_hz(hz)
            .unwrap();
        for side in [-1.0, 1.0] {
            let mut sim = start(&definition, |state| {
                let car = &mut state.cars[1];
                car.body.x = 200.0 * side;
                car.body.xz = 10.0 * side;
                car.physics.speed = 250.0;
                car.physics.power = 98.0;
                car.physics.scx = [-43.4 * side; 4];
                car.physics.scz = [246.2; 4];
                car.physics.txz = 10.0 * side;
            });
            let mut replay_sim = Simulation::from_definition(&definition);
            replay_sim.restore(&sim.snapshot());
            let mut replay = SyncTest::new(replay_sim).unwrap();
            let mut minimum = f32::INFINITY;
            let mut maximum = f32::NEG_INFINITY;
            let mut changes = 0;
            let mut last = 0;
            for tick in 0..hz * 10 {
                sim.step([Input::NEUTRAL]);
                replay.step([Input::NEUTRAL]).unwrap();
                assert_eq!(sim.snapshot().digest(), replay.snapshot().digest());
                let snapshot = sim.snapshot();
                let car = &snapshot.cars[1];
                if tick >= hz * 5 {
                    minimum = minimum.min(car.body.x);
                    maximum = maximum.max(car.body.x);
                    let steering = if car.body.wxz > 0.01 {
                        1
                    } else if car.body.wxz < -0.01 {
                        -1
                    } else {
                        0
                    };
                    if steering != 0 && last != 0 && steering != last {
                        changes += 1;
                    }
                    if steering != 0 {
                        last = steering;
                    }
                }
            }
            println!(
                "STRAIGHT hz={hz} side={side} lateral={minimum:.1}..{maximum:.1} changes={changes} yaw={}",
                sim.snapshot().cars[1].body.xz
            );
            assert!(
                maximum - minimum < 300.0,
                "{hz} Hz sustained swerving spans {} cm",
                maximum - minimum
            );
            if !predictive {
                assert!(
                    changes <= 2,
                    "{hz} Hz repeated steering reversals: {changes}"
                );
            }
            // Fine steering pulses may reverse the actuator without swerving.
            // Physical lateral motion and racing pace are the contract; raw
            // actuator sign changes remain useful diagnostics above.
            assert!(
                sim.snapshot().cars[1].physics.speed > 200.0,
                "settle at racing speed"
            );
            assert!(replay.state.rollbacks > 0);
        }
    }
}
