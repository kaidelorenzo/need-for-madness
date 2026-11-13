use super::*;
use crate::{
    definition::RaceDefinition,
    race::{Simulation, Snapshot},
    rollback::SyncTest,
};
fn definition(profile: config::Profile, hz: u32) -> RaceDefinition {
    let track = Track {
        trackers: vec![],
        repair_limit: Some(1),
        repairs: vec![crate::stage::RepairStation {
            position: [2000, 250, 2200],
            rotated: false,
            special: false,
        }],
        ..Track::default()
    };
    RaceDefinition::new(track, vec![crate::car::CarDefinition::tornado(); 2], 0)
        .unwrap()
        .with_bots(1)
        .unwrap()
        .with_ai_profiles(&[profile])
        .unwrap()
        .with_tick_hz(hz)
        .unwrap()
}
fn replay_fixture(
    definition: &RaceDefinition,
    setup: impl FnOnce(&mut Snapshot),
) -> (Simulation, SyncTest) {
    let mut expected = Simulation::from_definition(definition);
    let mut state = expected.snapshot();
    setup(&mut state);
    expected.restore(&state);
    let mut actual = Simulation::from_definition(definition);
    actual.restore(&state);
    (expected, SyncTest::new(actual).unwrap())
}
fn step(expected: &mut Simulation, replay: &mut SyncTest) -> Snapshot {
    expected.step([Input::NEUTRAL]);
    replay.step([Input::NEUTRAL]).unwrap();
    let state = expected.snapshot();
    assert_eq!(state, replay.snapshot());
    assert_eq!(state.digest(), replay.snapshot().digest());
    state
}
#[test]
fn repair_seeking_drives_through_a_ring_and_resumes_racing() {
    for hz in [30, 60, 120] {
        let definition = definition(config::Profile::default(), hz);
        let (mut expected, mut replay) = replay_fixture(&definition, |state| {
            state.cars[1].physics.hitmag = definition.cars()[1].spec().maxmag * 7 / 10;
        });
        let mut seeking = false;
        let mut repaired = false;
        for _ in 0..hz * 6 {
            let state = step(&mut expected, &mut replay);
            let car = &state.cars[1];
            seeking |= car.ai.as_ref().unwrap().goal() == Some(GoalKind::Repair(0));
            repaired |= car.progress.repair.repairs == 1;
        }
        let car = &expected.snapshot().cars[1];
        assert!(seeking && repaired, "Hz={hz}, car={car:?}");
        assert_eq!(car.progress.repair.remaining, Some(0));
        assert_eq!(car.ai.as_ref().unwrap().goal(), Some(GoalKind::Race));
        assert!(replay.state.rollbacks > 0);
    }
}
#[test]
fn combat_pursuit_causes_real_collision_damage_and_replays() {
    let profile = config::Profile {
        goals: vec![
            config::Goal::Combat(config::Combat::default()),
            config::Goal::Race(config::Racing::default()),
        ],
        ..config::Profile::default()
    };
    for profile in [profile, config::Profile::advanced_aggressor()] {
        for hz in [30, 59, 60, 120, 144, 240] {
            let definition = definition(profile.clone(), hz);
            let (mut expected, mut replay) = replay_fixture(&definition, |state| {
                state.cars[0].body.x = 2000.0;
                state.cars[0].body.z = 3000.0;
            });
            let mut pursuing = false;
            let mut damaged = false;
            let mut raced = false;
            for _ in 0..hz * 8 {
                let state = step(&mut expected, &mut replay);
                pursuing |= state.cars[1].ai.as_ref().unwrap().goal()
                    == Some(GoalKind::Combat(PlayerId(0)));
                raced |= state.cars[1].ai.as_ref().unwrap().goal() == Some(GoalKind::Race);
                damaged |= state.cars.iter().any(|car| car.physics.hitmag > 0);
            }
            assert!(
                pursuing && damaged && raced,
                "Hz={hz}: pursuing={pursuing}, damage={damaged}, raced={raced}"
            );
            assert!(replay.state.rollbacks > 0);
        }
    }
}
#[test]
fn planned_stunt_rotates_lands_and_earns_power() {
    for (hz, maneuver) in [30, 59, 120, 144, 240].into_iter().flat_map(|hz| {
        [
            config::Maneuver::RollLeft,
            config::Maneuver::RollRight,
            config::Maneuver::FrontFlip,
            config::Maneuver::BackFlip,
            config::Maneuver::TabletopLeft,
            config::Maneuver::TabletopRight,
            config::Maneuver::FrontTabletop,
            config::Maneuver::BackTabletop,
        ]
        .map(|m| (hz, m))
    }) {
        let mut profile = config::Profile::default();
        for controller in &mut profile.controllers {
            if let config::Controller::Stunts(config) = controller {
                config.maneuvers = vec![maneuver];
            }
        }
        let definition = definition(profile, hz);
        let (mut expected, mut replay) = replay_fixture(&definition, |state| {
            let car = &mut state.cars[1];
            car.body.y = -12000.0;
            car.physics.power = 20.0;
            car.physics.scy.fill(-20.0);
        });
        let mut controlled = false;
        let mut rotated = false;
        let mut landed = false;
        let mut power = 20.0_f32;
        for _ in 0..hz * 10 {
            let state = step(&mut expected, &mut replay);
            let car = &state.cars[1];
            controlled |= car.ai.as_ref().unwrap().controller() == Some(ControllerKind::Stunts);
            rotated |= car.physics.travxy.abs() > 135.0 || car.physics.travzy.abs() > 135.0;
            landed |= car.physics.mtouch && !car.physics.capsized;
            power = power.max(car.physics.power);
        }
        assert!(
            controlled && rotated && landed && power > 25.0,
            "Hz={hz} maneuver={maneuver:?} controlled={controlled}, rotated={rotated}, landed={landed}, power={power}, car={:?}",
            expected.snapshot().cars[1]
        );
    }
}
#[test]
fn profile_order_and_omitted_capabilities_change_behavior_and_agreement() {
    let attack = config::Goal::Combat(config::Combat::default());
    let profile = config::Profile {
        goals: vec![
            attack.clone(),
            config::Goal::Race(config::Racing::default()),
        ],
        ..config::Profile::default()
    };
    let first = definition(profile.clone(), 30);
    let mut reordered = profile;
    reordered.goals.reverse();
    let second = definition(reordered, 30);
    assert_ne!(first.fingerprint(), second.fingerprint());
    for (definition, expected_goal) in [
        (first, GoalKind::Combat(PlayerId(0))),
        (second, GoalKind::Race),
    ] {
        let mut simulation = Simulation::from_definition(&definition);
        simulation.step([Input::NEUTRAL]);
        assert_eq!(
            simulation.snapshot().cars[1].ai.as_ref().unwrap().goal(),
            Some(expected_goal)
        );
    }
    let idle = definition(
        config::Profile {
            goals: vec![],
            controllers: vec![],
        },
        30,
    );
    let mut simulation = Simulation::from_definition(&idle);
    for _ in 0..60 {
        simulation.step([Input::NEUTRAL]);
    }
    let car = &simulation.snapshot().cars[1];
    assert_eq!(car.ai.as_ref().unwrap().goal(), None);
    assert_eq!(car.ai.as_ref().unwrap().controller(), None);
    assert!(car.physics.speed.abs() < 1.0);
}
#[test]
fn incompatible_behavior_memory_cannot_be_loaded() {
    use crate::rollback::{RollbackError, RollbackState};
    use ggrs::{GameStateCell, GgrsRequest};
    let definition = definition(config::Profile::default(), 30);
    let mut rollback = RollbackState::new(Simulation::from_definition(&definition));
    let before = rollback.snapshot();
    let mut invalid = before.clone();
    invalid.cars[1].ai = Some(AiState::new(&config::Profile {
        goals: vec![],
        controllers: vec![],
    }));
    let cell = GameStateCell::default();
    cell.save(0, Some(invalid), None);
    assert!(matches!(
        rollback.apply(vec![GgrsRequest::LoadGameState { cell, frame: 0 }]),
        Err(RollbackError::InvalidRoster)
    ));
    assert_eq!(rollback.snapshot(), before);
}

#[test]
fn combat_target_rules_break_ties_by_slot_and_ignore_finished_cars() {
    for (rule, expected_id, finished) in [
        (config::TargetRule::Nearest, 0, false),
        (config::TargetRule::Leader, 1, false),
        (config::TargetRule::Weakest, 1, false),
        (config::TargetRule::Nearest, 1, true),
    ] {
        let base = definition(config::Profile::default(), 30);
        let profile = config::Profile {
            goals: vec![config::Goal::Combat(config::Combat {
                target: rule,
                ..config::Combat::default()
            })],
            ..config::Profile::default()
        };
        let definition =
            RaceDefinition::new(base.track().clone(), vec![base.cars()[0].clone(); 3], 0)
                .unwrap()
                .with_bots(1)
                .unwrap()
                .with_ai_profiles(&[profile])
                .unwrap();
        let mut simulation = Simulation::from_definition(&definition);
        let mut state = simulation.snapshot();
        state.cars[0].body.x = -1000.0;
        state.cars[0].body.z = 1000.0;
        state.cars[1].body.x = 1000.0;
        state.cars[1].body.z = 1000.0;
        state.cars[1].progress.next_checkpoint = 1;
        state.cars[1].physics.hitmag = definition.cars()[1].spec().maxmag / 2;
        if finished {
            state.cars[0].progress.finished_at = Some(0);
        }
        state.cars[2].body.x = 0.0;
        state.cars[2].body.z = 0.0;
        simulation.restore(&state);
        simulation.step([Input::NEUTRAL; 2]);
        assert_eq!(
            simulation.snapshot().cars[2].ai.as_ref().unwrap().goal(),
            Some(GoalKind::Combat(PlayerId(expected_id)))
        );
    }
}
#[test]
fn repeated_behaviors_keep_independent_memory() {
    let profile = config::Profile {
        goals: vec![
            config::Goal::Combat(config::Combat {
                pursuit_ms: 100,
                cooldown_ms: 1000,
                ..config::Combat::default()
            }),
            config::Goal::Combat(config::Combat {
                target: config::TargetRule::Weakest,
                pursuit_ms: 300,
                cooldown_ms: 2000,
                ..config::Combat::default()
            }),
            config::Goal::Race(config::Racing::default()),
        ],
        ..config::Profile::default()
    };
    let base = definition(config::Profile::default(), 30);
    let definition = RaceDefinition::new(base.track().clone(), vec![base.cars()[0].clone(); 3], 0)
        .unwrap()
        .with_tick_hz(base.tick_hz())
        .unwrap()
        .with_bots(1)
        .unwrap()
        .with_ai_profiles(&[profile])
        .unwrap();
    let mut simulation = Simulation::from_definition(&definition);
    let mut state = simulation.snapshot();
    state.cars[0].body.x = 0.0;
    state.cars[0].body.z = 2000.0;
    state.cars[1].body.x = 1000.0;
    state.cars[1].body.z = 3000.0;
    state.cars[1].physics.hitmag = definition.cars()[1].spec().maxmag / 2;
    state.cars[2].body.x = 0.0;
    state.cars[2].body.z = 0.0;
    simulation.restore(&state);
    let mut observed = [false; 3];
    for _ in 0..24 {
        simulation.step([Input::NEUTRAL; 2]);
        match simulation.snapshot().cars[2].ai.as_ref().unwrap().goal() {
            Some(GoalKind::Combat(PlayerId(0))) => observed[0] = true,
            Some(GoalKind::Combat(PlayerId(1))) => observed[1] = true,
            Some(GoalKind::Race) => observed[2] = true,
            _ => {}
        }
    }
    assert_eq!(observed, [true; 3]);
}
fn recovery_observation(car: &crate::race::CarSnapshot) -> Observation {
    let mut physics = car.physics.clone();
    physics.mtouch = true;
    Observation {
        id: car.id,
        human: car.ai.is_none(),
        position: car.world_pose().position,
        velocity: [0.0; 3],
        handling: crate::legacy_physics::TORNADO,
        wheel_offset: 44.0,
        wheelbase: 200.0,
        route: None,
        radius: 65.0,
        pose: car.world_pose(),
        contact: Contact {
            wheel_support: true,
            ..Default::default()
        },
        // Wheel/driving speed can stay high against a wall. Recovery must use
        // actual progress, rather than mistaking this for movement.
        speed: 120.0,
        power: physics.power,
        power_reserve_seconds: 0.0,
        attitude: [-physics.pxy, physics.pzy],
        air_control: [physics.lcomp, physics.rcomp, physics.ucomp, physics.dcomp],
        aerial_control: crate::air_control::AerialControl::for_vehicle(&physics, car.body.y),
        steering: car.body.wxz,
        stunt: physics.stunt_progress(),
        active: true,
        damage: 0,
        progress: 0,
        checkpoint_distance: 0.0,
    }
}

#[test]
fn recovery_uses_seconds_and_yields_to_air_control() {
    let definition = definition(config::Profile::default(), 30);
    let car = &Simulation::from_definition(&definition).snapshot().cars[1];
    let observation = recovery_observation(car);
    let index = TrackIndex::new(definition.track());
    let race = crate::rules::RaceState::default();
    let config = config::Recovery::default();
    let goal = Some(DriveGoal {
        approach: None,
        target: [300, 250, 14000],
        kind: GoalKind::Race,
        next: None,
        speed_limit: None,
    });
    for hz in [30, 60, 120, 240] {
        let mut memory = recovery::RecoveryMemory::default();
        let ctx = Context {
            planning_lead: 0,
            prediction: None,
            progress: &car.progress,
            track: definition.track(),
            hz,
            index: &index,
            race: &race,
            cars: std::slice::from_ref(&observation),
            me: &observation,
        };
        for _ in 0..hz * 2 - 1 {
            memory.observe(&ctx, &config, goal);
            assert!(memory.control(&ctx, goal).is_none());
        }
        for _ in 0..hz {
            memory.observe(&ctx, &config, goal);
            assert!(memory.control(&ctx, goal).unwrap().pressed(Input::DOWN));
        }
        memory.observe(&ctx, &config, goal);
        assert!(memory.control(&ctx, goal).is_none());
        let airborne = Observation {
            contact: Contact::default(),
            ..observation.clone()
        };
        let ctx = Context {
            cars: std::slice::from_ref(&airborne),
            me: &airborne,
            ..ctx
        };
        let mut interrupted = recovery::RecoveryMemory::default();
        let ground = Context {
            cars: std::slice::from_ref(&observation),
            me: &observation,
            ..ctx
        };
        for _ in 0..hz * 2 - 1 {
            interrupted.observe(&ground, &config, goal);
            let stalled = interrupted.stalled;
            interrupted.observe(&ctx, &config, goal);
            assert_eq!(interrupted.stalled, stalled, "a hop is not progress");
            assert!(interrupted.control(&ctx, goal).is_none());
        }
        interrupted.observe(&ground, &config, goal);
        assert!(
            interrupted
                .control(&ground, goal)
                .unwrap()
                .pressed(Input::DOWN)
        );
        memory.reversing = 30;
        memory.observe(&ctx, &config, goal);
        assert!(memory.control(&ctx, goal).is_none());
    }
}

#[test]
fn a_failed_repair_attempt_yields_until_power_or_progress_improves() {
    for hz in [21, 120] {
        let profile = config::Profile {
            controllers: vec![],
            ..config::Profile::default()
        };
        let definition = definition(profile, hz);
        let (mut expected, mut replay) = replay_fixture(&definition, |state| {
            state.cars[0].body.x = 20_000.0;
            state.cars[1].physics.hitmag = definition.cars()[1].spec().maxmag * 7 / 10;
            state.cars[1].physics.power = 30.0;
        });
        let mut sought = false;
        for _ in 0..hz * 5 {
            let state = step(&mut expected, &mut replay);
            sought |= state.cars[1].ai.as_ref().unwrap().goal() == Some(GoalKind::Repair(0));
        }
        assert!(sought);
        assert_eq!(
            expected.snapshot().cars[1].ai.as_ref().unwrap().goal(),
            Some(GoalKind::Race)
        );
        let mut state = expected.snapshot();
        state.cars[1].physics.power = 98.0;
        // This edits the scenario, rather than replaying the frozen planning
        // source. Replan from the new power before asserting its new goal.
        state.planning.reset();
        expected.restore(&state);
        let mut replay_sim = Simulation::from_definition(&definition);
        replay_sim.restore(&state);
        expected.step([Input::NEUTRAL]);
        replay_sim.step([Input::NEUTRAL]);
        let state = expected.snapshot();
        assert_eq!(state, replay_sim.snapshot());
        assert_eq!(
            state.cars[1].ai.as_ref().unwrap().goal(),
            Some(GoalKind::Repair(0))
        );
    }
}

#[test]
fn airborne_repair_uses_lift_to_intercept_an_elevated_ring_and_replays() {
    for hz in [21, 120] {
        let mut profile = config::Profile::advanced_racer();
        profile.goals = vec![config::Goal::Repair(config::Repair::default())];
        profile
            .controllers
            .retain(|c| matches!(c, config::Controller::Stunts(_)));
        let mut track = definition(profile.clone(), hz).track().clone();
        track.repairs[0].position = [0, -2300, 3500];
        let definition =
            RaceDefinition::new(track, vec![crate::car::CarDefinition::tornado(); 2], 0)
                .unwrap()
                .with_bots(1)
                .unwrap()
                .with_ai_profiles(&[profile])
                .unwrap()
                .with_tick_hz(hz)
                .unwrap();
        let (mut sim, mut replay) = replay_fixture(&definition, |state| {
            state.cars[0].body.x = 20_000.0;
            let car = &mut state.cars[1];
            car.body.x = 0.0;
            car.body.y = -900.0;
            car.body.z = 0.0;
            car.physics.mtouch = false;
            car.physics.wtouch = false;
            car.physics.gtouch = false;
            car.physics.scz = [200.0; 4];
            car.physics.scy = [-100.0; 4];
            car.physics.speed = 200.0;
            car.physics.power = 98.0;
            car.physics.xtpower = 200;
            car.physics.hitmag = definition.cars()[1].spec().maxmag * 7 / 10;
        });
        let mut repaired = false;
        for _ in 0..hz * 3 {
            let state = step(&mut sim, &mut replay);
            repaired |= state.cars[1].progress.repair.repairs == 1;
        }
        assert!(
            repaired,
            "{hz} Hz missed elevated ring: {:?}",
            sim.snapshot().cars[1].body
        );
        assert!(replay.state.rollbacks > 0);
    }
}

#[test]
fn recovery_does_not_reverse_moving_cars_for_navigation_errors() {
    let definition = definition(config::Profile::default(), 30);
    let car = &Simulation::from_definition(&definition).snapshot().cars[1];
    let observation = recovery_observation(car);
    let index = TrackIndex::new(definition.track());
    let race = crate::rules::RaceState::default();
    let config = config::Recovery::default();
    let goal = DriveGoal {
        approach: None,
        target: [300, 250, 14000],
        kind: GoalKind::Race,
        next: None,
        speed_limit: None,
    };
    for hz in [30, 60, 120, 240] {
        let ctx = Context {
            planning_lead: 0,
            prediction: None,
            progress: &car.progress,
            track: definition.track(),
            hz,
            index: &index,
            race: &race,
            cars: std::slice::from_ref(&observation),
            me: &observation,
        };
        let mut cornering = recovery::RecoveryMemory::default();
        for tick in 0..hz * 3 {
            let moving = Observation {
                position: [400.0 * tick as f32 / hz as f32, 0.0, 0.0],
                ..observation.clone()
            };
            let ctx = Context { me: &moving, ..ctx };
            // The driver supplies its local path waypoint around a corner,
            // not the final checkpoint behind the obstruction. This lookahead
            // recedes faster than the car while the car still makes progress.
            let local = Some(DriveGoal {
                approach: None,
                target: [4_000 + i32::try_from(800 * tick / hz).unwrap(), 250, 0],
                ..goal
            });
            cornering.observe(&ctx, &config, local);
            assert!(
                cornering.control(&ctx, local).is_none(),
                "normal chassis movement must not trigger reverse just because the target recedes"
            );
        }
        let mut orbiting = recovery::RecoveryMemory::default();
        let center = Some(DriveGoal {
            approach: None,
            target: [0, 250, 0],
            ..goal
        });
        for tick in 0..hz * 2 {
            let angle = tick as f32 / hz as f32 * std::f32::consts::PI;
            let mut moving = observation.clone();
            moving.position = [
                1_000.0 * libm::cosf(angle),
                0.0,
                1_000.0 * libm::sinf(angle),
            ];
            moving.pose.position = moving.position;
            orbiting.observe(&Context { me: &moving, ..ctx }, &config, center);
        }
        assert!(
            orbiting
                .control(
                    &Context {
                        me: &observation,
                        ..ctx
                    },
                    center
                )
                .is_none(),
            "navigation errors must not trigger the immobilized-car reverse controller"
        );
    }
}

#[test]
fn a_near_surface_ready_gap_keeps_driving_without_changing_recovery_permissions() {
    use crate::air_control::AerialControl;
    let definition = definition(config::Profile::advanced_racer(), 120);
    let snapshot = Simulation::from_definition(&definition).snapshot();
    let car = &snapshot.cars[1];
    let index = TrackIndex::new(definition.track());
    let race = crate::rules::RaceState::default();
    for (height, access, expected) in [
        (1.5, AerialControl::Ready, true),
        (3.0, AerialControl::Ready, false),
        (1.5, AerialControl::Trick, false),
        (1.5, AerialControl::Recovery { allowed: 15 }, false),
    ] {
        let mut observation = recovery_observation(car);
        observation.contact = Contact::default();
        observation.position = [0.0, height * observation.wheel_offset, 0.0];
        observation.aerial_control = access;
        let ctx = Context {
            planning_lead: 0,
            prediction: None,
            progress: &car.progress,
            track: definition.track(),
            hz: 120,
            index: &index,
            race: &race,
            cars: std::slice::from_ref(&observation),
            me: &observation,
        };
        assert_eq!(
            ctx.can_drive(),
            expected,
            "height={height}, access={access:?}"
        );
    }
}
