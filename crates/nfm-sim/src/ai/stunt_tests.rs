//! Closed-loop power management and rollback regression at ordinary jump heights.
use crate::{
    definition::RaceDefinition,
    input::Input,
    race::{Simulation, Track},
    rollback::SyncTest,
};

#[test]
fn advanced_racer_manages_full_power_on_jumps_and_replays_exactly() {
    let mut profile = crate::ai::config::Profile::advanced_racer();
    // Isolate power decisions from the independent airborne-navigation controller.
    profile.goals.clear();
    for hz in [20, 60, 120, 240] {
        let definition = RaceDefinition::new(
            Track {
                trackers: vec![],
                ..Track::default()
            },
            vec![crate::car::CarDefinition::tornado(); 2],
            0,
        )
        .unwrap()
        .with_bots(1)
        .unwrap()
        .with_ai_profiles(&[profile.clone()])
        .unwrap()
        .with_tick_hz(hz)
        .unwrap();
        for (reserve, upward_speed, should_trick) in [
            (0, 130.0, true),
            (10, 130.0, true),
            (200, 130.0, false),
            (10, 20.0, true),
        ] {
            let mut simulation = Simulation::from_definition(&definition);
            let mut launch = simulation.snapshot();
            let car = &mut launch.cars[1];
            // Take off a few metres above flat ground. Full power must not have
            // to decay in midair before a bot notices its expiring reserve.
            car.body.y = -100.0;
            car.physics.speed = definition.cars()[1].spec().swits[2] as f32;
            car.physics.scz.fill(car.physics.speed);
            car.physics.scy.fill(-upward_speed);
            car.physics.power = 98.0;
            car.physics.xtpower = reserve;
            car.physics.mtouch = false;
            car.physics.wtouch = false;
            simulation.restore(&launch);
            let mut replay_simulation = Simulation::from_definition(&definition);
            replay_simulation.restore(&launch);
            let mut replay = SyncTest::new(replay_simulation).unwrap();
            let mut landed = false;
            let mut renewed = false;
            let mut maximum_rotation = 0.0_f32;
            for _ in 0..hz * 5 {
                simulation.step([Input::NEUTRAL]);
                replay.step([Input::NEUTRAL]).unwrap();
                let state = simulation.snapshot();
                assert_eq!(state, replay.snapshot());
                assert_eq!(state.digest(), replay.snapshot().digest());
                let car = &state.cars[1];
                maximum_rotation = maximum_rotation
                    .max(car.physics.travxy.abs())
                    .max(car.physics.travzy.abs());
                landed |= car.physics.mtouch && !car.physics.capsized;
                renewed |= landed && car.physics.xtpower > reserve;
            }
            assert_eq!(
                renewed, should_trick,
                "{hz} Hz, reserve={reserve}, upward={upward_speed}, rotation={maximum_rotation} landed={landed} renewed={renewed}"
            );
            assert!(landed, "{hz} Hz: bot must land upright");
            assert!(replay.state.rollbacks > 0);
        }
    }
}

#[test]
fn landing_recovery_preserves_horizontal_motion_from_tumbled_and_equivalent_upright_poses() {
    use crate::ai::config::{Controller, Profile};
    for hz in [21, 60, 120, 240] {
        let mut profile = Profile::advanced_racer();
        profile.goals.clear();
        profile
            .controllers
            .retain(|controller| matches!(controller, Controller::Stunts(_)));
        for controller in &mut profile.controllers {
            if let Controller::Stunts(config) = controller {
                config.power_below = 0;
                config.reserve_below_ms = 0;
            }
        }
        let definition = RaceDefinition::new(
            Track {
                trackers: vec![],
                ..Track::default()
            },
            vec![crate::car::CarDefinition::tornado(); 2],
            0,
        )
        .unwrap()
        .with_bots(1)
        .unwrap()
        .with_ai_profiles(&[profile])
        .unwrap()
        .with_tick_hz(hz)
        .unwrap();
        for (roll, pitch) in [
            (0., 0.),
            (30., 30.),
            (60., 150.),
            (180., 180.),
            (180., 160.),
            (120., -120.),
            (-60., -150.),
        ] {
            let mut simulation = Simulation::from_definition(&definition);
            let mut launch = simulation.snapshot();
            launch.cars[0].body.x = 100_000.0;
            let car = &mut launch.cars[1];
            car.body.x = 0.0;
            car.body.z = 0.0;
            car.body.y = -1800.0;
            car.body.xz = 0.0;
            car.body.xy = roll;
            car.body.zy = pitch;
            car.physics.pxy = roll;
            car.physics.pzy = pitch;
            car.physics.speed = 240.0;
            car.physics.scz.fill(240.0);
            car.physics.scy.fill(20.0);
            car.physics.mtouch = false;
            car.physics.wtouch = false;
            simulation.restore(&launch);
            let mut replay_simulation = Simulation::from_definition(&definition);
            replay_simulation.restore(&launch);
            let mut replay = SyncTest::new(replay_simulation).unwrap();
            let mut landed = false;
            for _ in 0..hz * 5 {
                simulation.step([Input::NEUTRAL]);
                replay.step([Input::NEUTRAL]).unwrap();
                let state = simulation.snapshot();
                assert_eq!(state.digest(), replay.snapshot().digest());
                let car = &state.cars[1];
                if car.physics.mtouch {
                    assert!(!car.physics.capsized, "{hz} Hz ({roll}, {pitch}): {car:?}");
                    // Java's scalar driving setting can change under recovery
                    // brake/direction inputs before grip reconciles it with
                    // wheel motion. Measure the momentum this scenario intends
                    // to preserve, not that independent control setting.
                    let velocity = car.physics.motion_velocity();
                    let horizontal = velocity[0].hypot(velocity[2]);
                    assert!(
                        horizontal >= 228.0,
                        "{hz} Hz ({roll}, {pitch}) landing lost horizontal motion: {horizontal}; driving setting={}; {car:?}",
                        car.physics.speed
                    );
                    landed = true;
                    break;
                }
            }
            assert!(landed, "{hz} Hz ({roll}, {pitch}) never landed");
            assert!(replay.state.rollbacks > 0);
        }
    }
}

fn navigation_profile(navigate: bool) -> crate::ai::config::Profile {
    use crate::ai::config::{Controller, Maneuver, Profile};
    let mut profile = Profile::advanced_racer();
    profile
        .goals
        .retain(|goal| matches!(goal, crate::ai::config::Goal::Race(_)));
    for controller in &mut profile.controllers {
        if let Controller::Stunts(config) = controller {
            config.power_below = 0;
            config.reserve_below_ms = 0;
            config.max_maneuvers = 1;
            if !navigate {
                config.maneuvers = vec![Maneuver::BackFlip];
            }
        }
    }
    profile
}

#[test]
fn full_power_bots_use_rolls_to_reduce_landing_route_error_and_replay() {
    for hz in [21, 120] {
        for offset in [-800.0, 800.0] {
            let mut errors = Vec::new();
            for navigate in [false, true] {
                let profile = navigation_profile(navigate);
                let definition = navigation_definition(profile, hz);
                let mut sim = Simulation::from_definition(&definition);
                let launch = airborne_launch(&sim, offset, -8000.0);
                sim.restore(&launch);
                let mut replay_sim = Simulation::from_definition(&definition);
                replay_sim.restore(&launch);
                let mut replay = SyncTest::new(replay_sim).unwrap();
                let mut landed = false;
                for _ in 0..hz * 6 {
                    sim.step([Input::NEUTRAL]);
                    replay.step([Input::NEUTRAL]).unwrap();
                    let state = sim.snapshot();
                    assert_eq!(state, replay.snapshot());
                    let car = &state.cars[1];
                    if car.physics.wtouch {
                        errors.push(car.body.x.abs());
                        assert!(
                            !car.physics.capsized,
                            "{hz} Hz navigate={navigate}: failed landing"
                        );
                        landed = true;
                        break;
                    }
                }
                assert!(landed);
                assert!(replay.state.rollbacks > 0);
            }
            assert!(
                errors[1] + 50.0 < errors[0],
                "{hz} Hz offset={offset}: landing errors {errors:?}"
            );
        }
    }
}

fn navigation_definition(profile: crate::ai::config::Profile, hz: u32) -> RaceDefinition {
    use crate::race::{Axis, Checkpoint};
    RaceDefinition::new(
        Track {
            trackers: vec![],
            route: vec![],
            checkpoints: vec![
                Checkpoint {
                    x: 0,
                    y: 250,
                    z: 20_000,
                    axis: Axis::Z,
                },
                Checkpoint {
                    x: 0,
                    y: 250,
                    z: -20_000,
                    axis: Axis::Z,
                },
            ],
            ..Track::default()
        },
        vec![crate::car::CarDefinition::tornado(); 2],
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

#[test]
fn balanced_pitch_boost_adds_lift_and_range_without_spending_landing_control() {
    for hz in [21, 120] {
        let mut outcomes = Vec::new();
        for assist in [false, true] {
            let mut profile = navigation_profile(false);
            if !assist {
                profile.goals.clear();
            }
            let definition = navigation_definition(profile, hz);
            let mut sim = Simulation::from_definition(&definition);
            let launch = airborne_launch(&sim, 0.0, -2000.0);
            sim.restore(&launch);
            let mut replay_sim = Simulation::from_definition(&definition);
            replay_sim.restore(&launch);
            let mut replay = SyncTest::new(replay_sim).unwrap();
            let mut lifted = false;
            let mut landed = false;
            let mut height = 0.0;
            for tick in 0..hz * 4 {
                sim.step([Input::NEUTRAL]);
                replay.step([Input::NEUTRAL]).unwrap();
                let state = sim.snapshot();
                assert_eq!(state, replay.snapshot());
                let car = &state.cars[1];
                lifted |= car.physics.ucomp > 0.0 && car.physics.dcomp > 0.0;
                if tick == hz / 2 {
                    height = -car.body.y;
                }
                if car.physics.wtouch {
                    assert!(!car.physics.capsized, "{hz} Hz assist={assist}");
                    outcomes.push((height, car.body.z));
                    landed = true;
                    break;
                }
            }
            assert!(landed);
            assert_eq!(lifted, assist);
            assert!(replay.state.rollbacks > 0);
        }
        assert!(outcomes[1].0 > outcomes[0].0 + 10.0, "{hz} Hz {outcomes:?}");
        assert!(outcomes[1].1 > outcomes[0].1 + 50.0, "{hz} Hz {outcomes:?}");
    }
}

fn airborne_launch(sim: &Simulation, offset: f32, height: f32) -> crate::race::Snapshot {
    let mut launch = sim.snapshot();
    launch.cars[0].body.x = 100_000.0;
    let car = &mut launch.cars[1];
    car.body.x = offset;
    car.body.y = height;
    car.body.z = 0.0;
    car.body.xz = 0.0;
    car.body.xy = 0.0;
    car.body.zy = 0.0;
    car.physics.pxy = 0.0;
    car.physics.pzy = 0.0;
    car.physics.speed = 240.0;
    car.physics.scz.fill(240.0);
    car.physics.scy.fill(0.0);
    car.physics.power = 98.0;
    car.physics.xtpower = 200;
    car.physics.mtouch = false;
    car.physics.wtouch = false;
    car.physics.gtouch = false;
    launch
}

#[test]
fn balanced_boost_is_not_used_when_heading_away_from_the_required_route() {
    for hz in [21, 120] {
        let definition = navigation_definition(navigation_profile(false), hz);
        let mut sim = Simulation::from_definition(&definition);
        let mut launch = airborne_launch(&sim, 0.0, -2000.0);
        launch.cars[1].body.xz = 180.0;
        launch.cars[1].physics.scz.fill(-240.0);
        sim.restore(&launch);
        for _ in 0..hz / 2 {
            sim.step([Input::NEUTRAL]);
            let car = &sim.snapshot().cars[1];
            assert!(car.physics.ucomp.abs() < f32::EPSILON);
            assert!(car.physics.dcomp.abs() < f32::EPSILON);
        }
    }
}

#[test]
fn focused_racer_earns_power_with_a_forward_flip_and_glides_at_full_power() {
    for hz in [21, 120] {
        for power in [40.0, 98.0] {
            let definition = navigation_definition(crate::ai::config::Profile::focused_racer(), hz);
            let mut sim = Simulation::from_definition(&definition);
            let mut launch =
                airborne_launch(&sim, 0.0, if power < 98.0 { -12000.0 } else { -2000.0 });
            launch.cars[1].physics.power = power;
            if power >= 98.0 {
                launch.cars[1].physics.xtpower = 210;
            }
            let mut replay_sim = Simulation::from_definition(&definition);
            sim.restore(&launch);
            replay_sim.restore(&launch);
            let mut replay = SyncTest::new(replay_sim).unwrap();
            let mut flipped = false;
            let mut glided = false;
            let mut landed = false;
            let mut earned = false;
            for _ in 0..hz * 10 {
                sim.step([Input::NEUTRAL]);
                replay.step([Input::NEUTRAL]).unwrap();
                let snapshot = sim.snapshot();
                assert_eq!(snapshot, replay.snapshot());
                let car = &snapshot.cars[1];
                flipped |= car.physics.travzy > 135.0;
                glided |= car.physics.ucomp > 0.0 && car.physics.dcomp > 0.0;
                earned |= car.physics.power > power + 5.0;
                landed |= car.physics.mtouch && !car.physics.capsized;
                // Source rewards arrive after the landing-confirmation period.
                if landed && ((power < 98.0 && earned) || (power >= 98.0 && glided)) {
                    break;
                }
            }
            assert!(landed, "{hz} Hz power={power}: upright landing");
            if power < 98.0 {
                assert!(
                    flipped && earned,
                    "{hz} Hz: forward flip must earn power (flipped={flipped}, earned={earned})"
                );
            } else {
                assert!(
                    glided && !flipped,
                    "{hz} Hz: full-power flight should glide without a scoring flip"
                );
            }
        }
    }
}

#[test]
#[ignore = "bounded discovery report for lift-assisted low-power flights"]
fn report_low_power_flight_plans() {
    use crate::ai::config::{Controller, Profile};
    for hz in [21, 120] {
        for height in [350.0, 800.0, 1800.0, 3000.0, 4500.0, 8000.0] {
            for assisted in [false, true] {
                let mut profile = Profile::advanced_racer();
                for controller in &mut profile.controllers {
                    if let Controller::Drive(drive) = controller {
                        drive.prediction = None;
                    }
                    if let Controller::Stunts(stunts) = controller {
                        stunts.predict_maneuvers = assisted;
                    }
                }
                let definition = navigation_definition(profile, hz);
                let mut sim = Simulation::from_definition(&definition);
                let mut launch = airborne_launch(&sim, 0.0, -height);
                launch.cars[1].physics.power = 20.0;
                launch.cars[1].physics.speed = 120.0;
                launch.cars[1].physics.scz.fill(120.0);
                sim.restore(&launch);
                let mut power = 20.0_f32;
                let mut rotation = 0.0_f32;
                for _ in 0..hz * 5 {
                    sim.step([Input::NEUTRAL]);
                    let state = sim.snapshot();
                    let car = &state.cars[1];
                    power = power.max(car.physics.power);
                    rotation = rotation
                        .max(car.physics.travxy.abs())
                        .max(car.physics.travzy.abs());
                }
                println!(
                    "LIFT hz={hz} height={height} assisted={assisted} power={power:.1} rotation={rotation:.1}"
                );
            }
        }
    }
}

#[test]
fn full_motion_admission_earns_a_low_power_trick_the_neutral_flight_budget_rejects() {
    for hz in [21, 120] {
        let mut outcomes = Vec::new();
        for predictive in [false, true] {
            let mut profile = crate::ai::config::Profile::advanced_racer();
            for controller in &mut profile.controllers {
                if let crate::ai::config::Controller::Stunts(stunts) = controller {
                    stunts.predict_maneuvers = predictive;
                    // Keep a full-turn repertoire. The preparation itself may
                    // now earn a tabletop award; compare actual landing power.
                    stunts.maneuvers = vec![
                        crate::ai::config::Maneuver::RollLeft,
                        crate::ai::config::Maneuver::RollRight,
                        crate::ai::config::Maneuver::BackFlip,
                    ];
                }
            }
            let definition = navigation_definition(profile, hz);
            let mut sim = Simulation::from_definition(&definition);
            let mut launch = airborne_launch(&sim, 0.0, -1800.0);
            launch.cars[1].physics.power = 20.0;
            launch.cars[1].physics.speed = 120.0;
            launch.cars[1].physics.scz.fill(120.0);
            sim.restore(&launch);
            let mut replay_sim = Simulation::from_definition(&definition);
            replay_sim.restore(&launch);
            let mut replay = SyncTest::new(replay_sim).unwrap();
            let mut power = 20.0_f32;
            let mut landed = false;
            for _ in 0..hz * 5 {
                sim.step([Input::NEUTRAL]);
                replay.step([Input::NEUTRAL]).unwrap();
                let state = sim.snapshot();
                assert_eq!(state, replay.snapshot());
                let car = &state.cars[1];
                power = power.max(car.physics.power);
                landed |= car.physics.mtouch && !car.physics.capsized;
            }
            assert!(landed);
            outcomes.push(power);
        }
        assert!(
            outcomes[1] > outcomes[0] + 10.0,
            "{hz} Hz reactive/predicted power: {outcomes:?}"
        );
    }
}

#[test]
fn rising_takeoff_can_prepare_lift_before_the_maneuver_clearance() {
    use crate::ai::{
        Context,
        config::{Controller, Profile},
        perception::TrackIndex,
        stunts::StuntMemory,
    };
    let track = Track {
        trackers: vec![],
        ..Track::default()
    };
    let definition =
        RaceDefinition::new(track, vec![crate::car::CarDefinition::tornado()], 0).unwrap();
    let mut simulation = Simulation::from_definition(&definition);
    simulation.step([Input::NEUTRAL]);
    let state = simulation.snapshot();
    let mut me = simulation.ai_observations()[0].clone();
    me.handling = crate::car::BUILTIN_SPECS[6];
    me.position = [0., 100., 0.];
    me.velocity = [0., 100., -200.];
    me.attitude = [0., 0.];
    me.air_control = [0.; 4];
    me.contact.wheel_support = false;
    me.contact.settling_support = false;
    me.aerial_control = crate::air_control::AerialControl::Ready;
    me.power = 70.;
    me.power_reserve_seconds = 0.;
    let index = TrackIndex::new(definition.track());
    let ctx = Context {
        planning_lead: 0,
        prediction: None,
        me: &me,
        cars: &[],
        track: definition.track(),
        progress: &state.cars[0].progress,
        race: &state.race,
        hz: 120,
        index: &index,
    };
    let profile = Profile::advanced_racer();
    let settings = profile
        .controllers
        .iter()
        .find_map(|c| {
            if let Controller::Stunts(s) = c {
                Some(s)
            } else {
                None
            }
        })
        .unwrap();
    let mut memory = StuntMemory::default();
    let control = memory
        .control_with_planning(&ctx, settings, None, None, None, true)
        .unwrap();
    assert!(
        control.pressed(Input::HANDBRAKE) && control.pressed(Input::DOWN),
        "rising below minimum maneuver height can prepare a feasible scoring window: {control:?}"
    );
    assert!(
        !control.pressed(Input::LEFT) && !control.pressed(Input::RIGHT),
        "preparation must not start a competing roll below the configured clearance"
    );
}
