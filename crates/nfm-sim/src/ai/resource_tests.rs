//! Complete ground approach -> jump -> resource objective through real inputs.
mod repair_trace;
use super::{GoalKind, config};
use crate::{
    definition::RaceDefinition,
    input::Input,
    legacy_physics::Tracker,
    race::{Simulation, Track},
    stage::RepairStation,
};

fn scenario(hz: u32, repair: bool) -> Simulation {
    let mut profile = config::Profile::advanced_racer();
    if repair {
        profile
            .goals
            .retain(|g| !matches!(g, config::Goal::Power(_)));
    } else {
        profile
            .goals
            .retain(|g| !matches!(g, config::Goal::Repair(_) | config::Goal::Power(_)));
        profile
            .goals
            .insert(0, config::Goal::Power(config::Power::default()));
    }
    scenario_with_ramp(hz, repair, profile, 0, Track::default())
}

fn scenario_on_route(hz: u32, repair: bool, profile: config::Profile, ramp_x: i32) -> Simulation {
    scenario_with_ramp(
        hz,
        repair,
        profile,
        ramp_x,
        Track {
            checkpoints: vec![
                crate::race::Checkpoint {
                    x: 0,
                    y: 250,
                    z: 14000,
                    axis: crate::race::Axis::Z,
                },
                crate::race::Checkpoint {
                    x: 0,
                    y: 250,
                    z: -14000,
                    axis: crate::race::Axis::Z,
                },
            ],
            ..Track::default()
        },
    )
}

fn scenario_with_ramp(
    hz: u32,
    repair: bool,
    mut profile: config::Profile,
    ramp_x: i32,
    course: Track,
) -> Simulation {
    // This isolated launch is not the narrow racing-line fixture below it.
    for goal in &mut profile.goals {
        if let config::Goal::Race(racing) = goal {
            racing.corridor_width = 6000;
        }
    }
    ramp_driver(hz, repair, profile, ramp_x, course)
}

fn ramp_driver(
    hz: u32,
    repair: bool,
    profile: config::Profile,
    ramp_x: i32,
    course: Track,
) -> Simulation {
    let track = Track {
        trackers: vec![Tracker {
            source_object: None,
            x: ramp_x,
            y: -327,
            z: 5000,
            radx: 1000,
            rady: 1000,
            radz: 1000,
            xy: 0,
            zy: -30,
            skid: 0,
            damage: 1,
            notwall: false,
        }],
        repairs: if repair {
            vec![RepairStation {
                position: [0, -1500, 9000],
                rotated: false,
                special: false,
            }]
        } else {
            Vec::new()
        },
        ..course
    };
    let definition = RaceDefinition::new(track, vec![crate::car::CarDefinition::tornado(); 2], 0)
        .unwrap()
        .with_bots(1)
        .unwrap()
        .with_ai_profiles(&[profile])
        .unwrap()
        .with_tick_hz(hz)
        .unwrap();
    let mut sim = Simulation::from_definition(&definition);
    let mut initial = sim.snapshot();
    initial.cars[0].body.x = 100_000.0;
    let car = &mut initial.cars[1];
    car.body.x = 600.0;
    car.body.z = 0.0;
    car.body.y = 206.0;
    car.body.xz = 0.0;
    car.physics.speed = 240.0;
    car.physics.scz.fill(240.0);
    car.physics.power = if repair { 60.0 } else { 40.0 };
    car.physics.hitmag = if repair {
        crate::legacy_physics::TORNADO.maxmag * 7 / 10
    } else {
        0
    };
    car.physics.wtouch = true;
    car.physics.mtouch = true;
    sim.restore(&initial);
    sim
}

#[test]
fn low_power_driver_plans_a_run_up_then_earns_power_with_a_real_jump() {
    for hz in [21, 120] {
        let mut sim = scenario(hz, false);
        let mut replay = crate::rollback::SyncTest::new(scenario(hz, false)).unwrap();
        let mut sought = false;
        let mut rotated = false;
        let mut peak_power = 40.0_f32;
        for _ in 0..hz * 10 {
            sim.step([Input::NEUTRAL]);
            replay.step([Input::NEUTRAL]).unwrap();
            let state = sim.snapshot();
            assert_eq!(state, replay.snapshot());
            let car = &state.cars[1];
            sought |= matches!(car.ai.as_ref().unwrap().goal(), Some(GoalKind::Power(_)));
            rotated |= car.physics.travxy.abs() > 135.0 || car.physics.travzy.abs() > 135.0;
            peak_power = peak_power.max(car.physics.power);
        }
        assert!(
            sought && rotated && peak_power > 45.0,
            "hz={hz} sought={sought} rotated={rotated} peak={peak_power} {:?}",
            sim.snapshot().cars[1].physics
        );
    }
}

#[test]
fn advanced_racer_uses_an_on_route_jump_before_power_drops_below_eighty_five() {
    for hz in [21, 120] {
        let setup = || {
            let mut sim = scenario_on_route(hz, false, config::Profile::advanced_racer(), 0);
            let mut start = sim.snapshot();
            start.cars[1].physics.power = 90.0;
            start.cars[1].physics.xtpower = 0;
            sim.restore(&start);
            sim
        };
        let mut sim = setup();
        let mut replay = crate::rollback::SyncTest::new(setup()).unwrap();
        let mut early = false;
        let mut replenished = false;
        for _ in 0..hz * 12 {
            sim.step([Input::NEUTRAL]);
            replay.step([Input::NEUTRAL]).unwrap();
            let state = sim.snapshot();
            assert_eq!(state, replay.snapshot());
            let c = &state.cars[1];
            early |= matches!(c.ai.as_ref().unwrap().goal(), Some(GoalKind::Power(_)))
                && c.physics.power > 85.0;
            replenished |= c.physics.power >= 98.0
                && c.physics.xtpower > 0
                && c.physics.mtouch
                && !c.physics.capsized;
        }
        assert!(
            early,
            "{hz} Hz: don't wait for a large deficit before choosing the on-route jump"
        );
        assert!(
            replenished,
            "{hz} Hz: ordinary stunt inputs must actually restore full power"
        );
    }
}

#[test]
fn repeated_stunt_choices_keep_actual_motion_awards_and_rollback_identical() {
    for hz in [21, 120] {
        let mut profile = config::Profile::advanced_racer();
        // Keep both sides inside the public eight-entry repertoire limit.
        for controller in &mut profile.controllers {
            if let config::Controller::Stunts(stunts) = controller {
                stunts.maneuvers.truncate(4);
            }
        }
        let mut repeated = profile.clone();
        for controller in &mut repeated.controllers {
            if let config::Controller::Stunts(stunts) = controller {
                stunts.maneuvers = stunts.maneuvers.iter().flat_map(|&m| [m, m]).collect();
            }
        }
        let setup = |profile| {
            let mut sim = scenario_on_route(hz, false, profile, 0);
            let mut initial = sim.snapshot();
            initial.cars[1].physics.power = 90.0;
            sim.restore(&initial);
            sim
        };
        let mut reference = setup(profile);
        let mut optimized = setup(repeated.clone());
        let mut replay = crate::rollback::SyncTest::new(setup(repeated)).unwrap();
        let mut rewarded = false;
        for _ in 0..hz * 12 {
            reference.step([Input::NEUTRAL]);
            optimized.step([Input::NEUTRAL]);
            replay.step([Input::NEUTRAL]).unwrap();
            let expected = reference.snapshot();
            let state = optimized.snapshot();
            assert_eq!(state, replay.snapshot());
            assert_eq!(expected.random, state.random);
            assert_eq!(expected.race, state.race);
            for (a, b) in expected.cars.iter().zip(&state.cars) {
                assert_eq!(a.body, b.body);
                assert_eq!(a.physics, b.physics);
                assert_eq!(a.integration, b.integration);
                assert_eq!(a.progress, b.progress);
            }
            rewarded |= state.cars[1].physics.power >= 98.0 && state.cars[1].physics.xtpower > 0;
        }
        assert!(
            rewarded,
            "{hz} Hz: compare a real completed stunt, not two idle cars"
        );
    }
}

#[test]
fn a_small_power_deficit_does_not_justify_a_jump_detour() {
    for hz in [21, 120] {
        for (power, seek) in [(90.0, false), (40.0, true)] {
            let mut sim = scenario_on_route(hz, false, config::Profile::advanced_racer(), 3000);
            let mut start = sim.snapshot();
            start.cars[1].physics.power = power;
            sim.restore(&start);
            sim.step([Input::NEUTRAL]);
            let state = sim.snapshot();
            let goal = state.cars[1].ai.as_ref().unwrap().goal();
            assert_eq!(
                matches!(goal, Some(GoalKind::Power(_))),
                seek,
                "{hz} Hz power={power}: off-route ramp goal={goal:?}"
            );
        }
    }
}

#[test]
fn advanced_wasters_attack_before_topping_off_but_replenish_at_low_power() {
    for hz in [21, 120] {
        for profile in [
            config::Profile::advanced_aggressor(),
            config::Profile::advanced_hunter(),
            config::Profile::advanced_ambusher(),
        ] {
            for (power, reserve, seek) in [
                (40.0, 0, true),
                (90.0, 0, false),
                (98.0, 0, false),
                (98.0, 10, false),
                (98.0, 200, false),
            ] {
                let mut sim = scenario_on_route(hz, false, profile.clone(), 0);
                let mut state = sim.snapshot();
                state.cars[0].body.x = 3000.0;
                state.cars[0].body.z = 3000.0;
                state.cars[1].physics.power = power;
                state.cars[1].physics.xtpower = reserve;
                sim.restore(&state);
                sim.step([Input::NEUTRAL]);
                let state = sim.snapshot();
                let goal = state.cars[1].ai.as_ref().unwrap().goal();
                assert_eq!(
                    matches!(goal, Some(GoalKind::Power(_))),
                    seek,
                    "{hz} Hz power={power} goal={goal:?}"
                );
                if !seek {
                    assert!(
                        matches!(goal, Some(GoalKind::Combat(_) | GoalKind::Ambush(_))),
                        "attackers with enough power should engage"
                    );
                }
            }
        }
    }
}

#[test]
fn damaged_grounded_driver_approaches_a_ramp_for_an_elevated_repair() {
    for hz in [21, 120] {
        let mut sim = scenario(hz, true);
        let mut replay = crate::rollback::SyncTest::new(scenario(hz, true)).unwrap();
        let mut sought = false;
        let mut repaired = false;
        for _ in 0..hz * 10 {
            sim.step([Input::NEUTRAL]);
            replay.step([Input::NEUTRAL]).unwrap();
            let state = sim.snapshot();
            assert_eq!(state, replay.snapshot());
            let car = &state.cars[1];
            sought |= car.ai.as_ref().unwrap().goal() == Some(GoalKind::Repair(0));
            repaired |= car.progress.repair.repairs > 0;
        }
        assert!(
            sought && repaired,
            "hz={hz} sought={sought} repaired={repaired} {:?}",
            sim.snapshot().cars[1].physics
        );
    }
}

#[test]
#[ignore = "repair capability across starting speeds and power"]
fn report_repair_approach_start_conditions() {
    for hz in [21, 120] {
        for power in [20.0, 40.0, 98.0] {
            for speed in [0.0, 80.0, 160.0, 240.0] {
                let mut sim = scenario(hz, true);
                let mut start = sim.snapshot();
                start.cars[1].physics.power = power;
                start.cars[1].physics.speed = speed;
                start.cars[1].physics.scz.fill(speed);
                sim.restore(&start);
                let mut seeking = 0;
                for _ in 0..hz * 10 {
                    sim.step([Input::NEUTRAL]);
                    seeking += u32::from(matches!(
                        sim.snapshot().cars[1].ai.as_ref().unwrap().goal(),
                        Some(GoalKind::Repair(_))
                    ));
                }
                let state = sim.snapshot();
                let car = &state.cars[1];
                println!(
                    "APPROACH hz={hz} power={power} speed={speed} seeking={seeking} repairs={} x={:.0} z={:.0} y={:.0}",
                    car.progress.repair.repairs, car.body.x, car.body.z, car.body.y
                );
            }
        }
    }
}

#[test]
fn repair_run_up_keeps_its_corridor_at_different_entry_speeds_and_replays() {
    for hz in [21, 120] {
        for (power, speed) in [(40.0, 0.0), (40.0, 160.0), (40.0, 240.0), (98.0, 240.0)] {
            let setup = || {
                let mut sim = scenario(hz, true);
                let mut start = sim.snapshot();
                start.cars[1].physics.power = power;
                start.cars[1].physics.speed = speed;
                start.cars[1].physics.scz.fill(speed);
                sim.restore(&start);
                sim
            };
            let mut sim = setup();
            let mut replay = crate::rollback::SyncTest::new(setup()).unwrap();
            for _ in 0..hz * 10 {
                sim.step([Input::NEUTRAL]);
                replay.step([Input::NEUTRAL]).unwrap();
                assert_eq!(sim.snapshot(), replay.snapshot());
            }
            assert!(
                sim.snapshot().cars[1].progress.repair.repairs > 0,
                "repair through real inputs: {hz} Hz, power {power}, entry speed {speed}, car={:?}",
                sim.snapshot().cars[1]
            );
        }
    }
}

fn preparation_scenario(hz: u32, height: i32) -> Simulation {
    let mut profile = config::Profile::advanced_racer();
    for goal in &mut profile.goals {
        if let config::Goal::Repair(r) = goal {
            r.max_distance = 40000;
            r.timeout_ms = 16000;
            r.opportunity_radius = 40000;
        }
    }
    let ramp = |z| Tracker {
        source_object: None,
        x: 0,
        y: -327,
        z,
        radx: 1400,
        rady: 1000,
        radz: 1000,
        xy: 0,
        zy: -30,
        skid: 0,
        damage: 1,
        notwall: false,
    };
    let mut track = Track {
        trackers: vec![ramp(5000), ramp(25000)],
        repairs: vec![RepairStation {
            position: [0, 250 - height, 29000],
            rotated: false,
            special: false,
        }],
        ..Default::default()
    };
    track.checkpoints[0].z = 40000;
    let definition = RaceDefinition::new(track, vec![crate::car::CarDefinition::tornado(); 2], 0)
        .unwrap()
        .with_bots(1)
        .unwrap()
        .with_ai_profiles(&[profile])
        .unwrap()
        .with_tick_hz(hz)
        .unwrap();
    let mut sim = Simulation::from_definition(&definition);
    let mut start = sim.snapshot();
    start.cars[0].body.x = 100_000.0;
    let car = &mut start.cars[1];
    car.body.x = 0.0;
    car.body.z = 0.0;
    car.body.y = 206.0;
    car.body.xz = 0.0;
    car.physics.power = 40.0;
    car.physics.speed = 160.0;
    car.physics.scz.fill(160.0);
    car.physics.hitmag = crate::legacy_physics::TORNADO.maxmag * 7 / 10;
    car.physics.wtouch = true;
    car.physics.mtouch = true;
    sim.restore(&start);
    sim
}
#[test]
#[ignore = "discover complete resource prerequisite scenarios"]
fn report_power_before_repair() {
    for hz in [21, 120] {
        for height in [2000, 2500, 3000] {
            let mut sim = preparation_scenario(hz, height);
            let mut preparing = false;
            let mut power = 40.0_f32;
            let mut last = None;
            for frame in 0..hz * 20 {
                sim.step([Input::NEUTRAL]);
                let state = sim.snapshot();
                let car = &state.cars[1];
                let plan = sim.ai_plans()[0].1;
                preparing |= plan.is_some_and(|p| {
                    matches!(p.objective, GoalKind::Repair(_)) && p.power_target.is_some()
                });
                power = power.max(car.physics.power);
                let task = plan.map(|p| (p.objective, p.movement.kind));
                if task != last {
                    println!(
                        "TASK {hz} {height} t={:.2} task={task:?} power={:.1} z={:.0} y={:.0}",
                        f64::from(frame) / f64::from(hz),
                        car.physics.power,
                        car.body.z,
                        car.body.y
                    );
                    last = task;
                }
                if car.progress.repair.repairs > 0 {
                    break;
                }
            }
            let state = sim.snapshot();
            let c = &state.cars[1];
            println!(
                "PREP {hz} height={height} preparing={preparing} peak={power:.1} repairs={} z={:.0} y={:.0}",
                c.progress.repair.repairs, c.body.z, c.body.y
            );
        }
    }
}

#[test]
fn prepare_power_then_complete_an_elevated_repair_and_replay() {
    for hz in [21, 120] {
        for height in [2000, 2500] {
            let mut sim = preparation_scenario(hz, height);
            let mut replay =
                crate::rollback::SyncTest::new(preparation_scenario(hz, height)).unwrap();
            let mut prepared = false;
            let mut awarded = false;
            let mut repaired = false;
            let mut request = None;
            for _ in 0..hz * 16 {
                sim.step([Input::NEUTRAL]);
                replay.step([Input::NEUTRAL]).unwrap();
                let snapshot = sim.snapshot();
                assert_eq!(snapshot, replay.snapshot());
                let car = &snapshot.cars[1];
                let plan = sim.ai_plans()[0].1;
                prepared |= plan.is_some_and(|p| {
                    p.objective == GoalKind::Repair(0) && p.power_target.is_some()
                });
                awarded |= car.physics.power > 45.0;
                request = request.or(car.ai.as_ref().unwrap().repair_requested_at());
                if car.progress.repair.repairs > 0 {
                    assert!(awarded, "repair cannot substitute for its prerequisite");
                    repaired = true;
                    break;
                }
            }
            assert!(
                prepared && awarded && repaired && request == Some(0),
                "hz={hz} height={height} prepare={prepared} award={awarded} repair={repaired}"
            );
        }
    }
}

fn on_route_repair(hz: u32, damage: i32) -> Simulation {
    let definition = RaceDefinition::new(
        Track {
            trackers: vec![],
            repairs: vec![RepairStation {
                position: [0, 250, 5000],
                rotated: false,
                special: false,
            }],
            ..Default::default()
        },
        vec![crate::car::CarDefinition::tornado(); 2],
        0,
    )
    .unwrap()
    .with_bots(1)
    .unwrap()
    .with_ai_profiles(&[config::Profile::advanced_racer()])
    .unwrap()
    .with_tick_hz(hz)
    .unwrap();
    let mut sim = Simulation::from_definition(&definition);
    let mut state = sim.snapshot();
    state.cars[0].body.x = 100_000.0;
    let c = &mut state.cars[1];
    c.body.x = 0.0;
    c.body.z = 0.0;
    c.body.y = 206.0;
    c.body.xz = 0.0;
    c.physics.power = 98.0;
    c.physics.xtpower = 210;
    c.physics.speed = 160.0;
    c.physics.scz.fill(160.0);
    c.physics.hitmag = crate::legacy_physics::TORNADO.maxmag * damage / 100;
    c.physics.wtouch = true;
    c.physics.mtouch = true;
    sim.restore(&state);
    sim
}
#[test]
fn strategic_racer_waits_for_the_on_route_repair_but_urgent_damage_does_not() {
    for hz in [21, 120] {
        for damage in [70, 95] {
            let mut sim = on_route_repair(hz, damage);
            let mut replay = crate::rollback::SyncTest::new(on_route_repair(hz, damage)).unwrap();
            let mut approach_at = None;
            let mut repaired_at = None;
            for frame in 0..hz * 8 {
                sim.step([Input::NEUTRAL]);
                replay.step([Input::NEUTRAL]).unwrap();
                let snapshot = sim.snapshot();
                assert_eq!(snapshot, replay.snapshot());
                let car = &snapshot.cars[1];
                if frame == 0 {
                    assert_eq!(car.ai.as_ref().unwrap().repair_requested_at(), Some(0));
                    assert_eq!(
                        matches!(car.ai.as_ref().unwrap().goal(), Some(GoalKind::Repair(_))),
                        damage == 95
                    );
                }
                if matches!(car.ai.as_ref().unwrap().goal(), Some(GoalKind::Repair(_))) {
                    approach_at.get_or_insert(frame);
                }
                if car.progress.repair.repairs > 0 {
                    repaired_at = Some(frame);
                    break;
                }
            }
            assert!(
                approach_at.is_some() && repaired_at > approach_at,
                "hz={hz} damage={damage} approach={approach_at:?} repaired={repaired_at:?}"
            );
            if damage == 70 {
                assert!(
                    approach_at.unwrap() > 0,
                    "strategic waiting must happen before the approach"
                );
            }
        }
    }
}

#[test]
#[ignore = "trace a stationary resource approach"]
fn report_stationary_repair_entry() {
    let hz = 21;
    let mut sim = scenario(hz, true);
    let mut start = sim.snapshot();
    start.cars[1].physics.power = 40.0;
    start.cars[1].physics.speed = 0.0;
    start.cars[1].physics.scz.fill(0.0);
    sim.restore(&start);
    let mut last = None;
    for frame in 0..hz * 10 {
        sim.step([Input::NEUTRAL]);
        let snapshot = sim.snapshot();
        let c = &snapshot.cars[1];
        let plan = sim.ai_plans()[0].1;
        if plan.map(|p| p.movement.kind) != last || frame % hz == 0 {
            println!(
                "ENTRY t={:.2} plan={plan:?} x={:.0} z={:.0} y={:.0} speed={:.0} power={:.0} repairs={}",
                f64::from(frame) / f64::from(hz),
                c.body.x,
                c.body.z,
                c.body.y,
                c.physics.speed,
                c.physics.power,
                c.progress.repair.repairs
            );
            last = plan.map(|p| p.movement.kind);
        }
    }
}

#[test]
fn a_missed_resource_launch_retires_instead_of_turning_back_after_its_exit() {
    for hz in [21, 120] {
        for repair in [false, true] {
            missed_launch(hz, repair);
        }
    }
}
fn missed_launch(hz: u32, repair: bool) {
    let mut sim = scenario(hz, repair);
    if repair {
        let mut powered = sim.snapshot();
        // Isolate an active urgent repair from deliberate strategic waiting.
        powered.cars[1].physics.hitmag = crate::legacy_physics::TORNADO.maxmag * 95 / 100;
        powered.cars[1].physics.power = 98.0;
        powered.cars[1].physics.xtpower = 200;
        sim.restore(&powered);
    }
    let selected = |goal| match goal {
        Some(GoalKind::Repair(_)) => repair,
        Some(GoalKind::Power(_)) => !repair,
        _ => false,
    };
    for _ in 0..hz * 2 {
        sim.step([Input::NEUTRAL]);
        if selected(sim.snapshot().cars[1].ai.as_ref().unwrap().goal()) {
            break;
        }
    }
    assert!(
        selected(sim.snapshot().cars[1].ai.as_ref().unwrap().goal()),
        "hz={hz} repair={repair} plans={:?}",
        sim.ai_plans()
    );
    assert!(sim.snapshot().cars[1].physics.wtouch);
    let mut knocked = sim.snapshot();
    knocked.frame = 0; // The checkpointed scenario starts a fresh GGRS test session.
    knocked.planning.reset();
    let car = &mut knocked.cars[1];
    // A collision displaced the car beside, and then beyond, its ramp.
    // The resource task survives the displacement; there was no takeoff.
    car.body.x = 2000.0;
    car.body.z = 7000.0;
    car.body.y = 206.0;
    car.physics.wtouch = true;
    car.physics.mtouch = true;
    sim.restore(&knocked);
    let mut other = scenario(hz, repair);
    other.restore(&knocked);
    let mut replay = crate::rollback::SyncTest::new(other).unwrap();
    for _ in 0..hz {
        sim.step([Input::NEUTRAL]);
        replay.step([Input::NEUTRAL]).unwrap();
        assert_eq!(sim.snapshot(), replay.snapshot());
        assert!(
            !matches!(
                sim.snapshot().cars[1].ai.as_ref().unwrap().goal(),
                Some(GoalKind::Power(_) | GoalKind::Repair(_))
            ),
            "{hz} Hz retained a run-up behind the car"
        );
    }
    assert!(
        sim.snapshot().cars[1].body.z > 9000.0,
        "resume forward race progress"
    );
}

#[test]
fn entering_a_run_up_lane_aims_forward_even_before_heading_alignment_finishes() {
    for hz in [21, 120] {
        let mut sim = scenario(hz, false);
        let mut start = sim.snapshot();
        start.cars[1].body.xz = 80.0;
        sim.restore(&start);
        sim.step([Input::NEUTRAL]);
        let plan = sim.ai_plans()[0].1.unwrap();
        assert!(matches!(plan.objective, GoalKind::Power(_)));
        assert!(
            plan.movement.next.is_some(),
            "the initial task still needs entry alignment"
        );
        let mut entered = sim.snapshot();
        entered.frame = 0;
        entered.planning.reset();
        let car = &mut entered.cars[1];
        car.body.x = 600.0;
        car.body.z = 3000.0;
        car.body.y = 206.0;
        car.body.xz = 45.0;
        car.physics.scx.fill(0.0);
        car.physics.scz.fill(240.0);
        car.physics.wtouch = true;
        car.physics.mtouch = true;
        sim.restore(&entered);
        let mut other = scenario(hz, false);
        other.restore(&entered);
        let mut replay = crate::rollback::SyncTest::new(other).unwrap();
        sim.step([Input::NEUTRAL]);
        replay.step([Input::NEUTRAL]).unwrap();
        assert_eq!(sim.snapshot(), replay.snapshot());
        let plan = sim.ai_plans()[0].1.unwrap();
        assert!(
            plan.movement.target[2] < -3000,
            "{hz} Hz car already inside its run-up was sent back to the entry: {plan:?}"
        );
        for _ in 0..hz {
            sim.step([Input::NEUTRAL]);
            replay.step([Input::NEUTRAL]).unwrap();
            assert_eq!(sim.snapshot(), replay.snapshot());
        }
        assert!(
            sim.snapshot().cars[1].body.z > 5000.0,
            "continue toward the ramp through ordinary controls"
        );
    }
}

#[test]
fn low_power_without_a_jump_keeps_racing_without_free_power() {
    for hz in [21, 120] {
        let definition = RaceDefinition::new(
            Track {
                trackers: Vec::new(),
                ..Track::default()
            },
            vec![crate::car::CarDefinition::tornado(); 2],
            0,
        )
        .unwrap()
        .with_bots(1)
        .unwrap()
        .with_ai_profiles(&[config::Profile::advanced_racer()])
        .unwrap()
        .with_tick_hz(hz)
        .unwrap();
        let setup = || {
            let mut sim = Simulation::from_definition(&definition);
            let mut state = sim.snapshot();
            state.cars[0].body.x = 100_000.0;
            state.cars[1].physics.power = 40.0;
            sim.restore(&state);
            sim
        };
        let mut sim = setup();
        let mut replay = crate::rollback::SyncTest::new(setup()).unwrap();
        let start = sim.snapshot().cars[1].body.z;
        for _ in 0..hz * 2 {
            sim.step([Input::NEUTRAL]);
            replay.step([Input::NEUTRAL]).unwrap();
            let state = sim.snapshot();
            assert_eq!(state, replay.snapshot());
            let c = &state.cars[1];
            assert_eq!(c.ai.as_ref().unwrap().goal(), Some(GoalKind::Race));
            assert!(
                c.physics.power <= 40.0,
                "ground-only racing cannot award stunt power"
            );
        }
        assert!(
            sim.snapshot().cars[1].body.z > start + 1000.0,
            "{hz} Hz: don't stall searching for a nonexistent ramp"
        );
    }
}

#[test]
fn a_jump_free_stretch_can_legitimately_exhaust_power() {
    for hz in [21, 120] {
        let track = Track {
            trackers: vec![],
            checkpoints: vec![
                crate::race::Checkpoint {
                    x: 0,
                    y: 250,
                    z: 100_000,
                    axis: crate::race::Axis::Z,
                },
                crate::race::Checkpoint {
                    x: 0,
                    y: 250,
                    z: -100_000,
                    axis: crate::race::Axis::Z,
                },
            ],
            ..Track::default()
        };
        let def = RaceDefinition::new(track, vec![crate::car::CarDefinition::tornado(); 2], 0)
            .unwrap()
            .with_bots(1)
            .unwrap()
            .with_ai_profiles(&[config::Profile::advanced_racer()])
            .unwrap()
            .with_tick_hz(hz)
            .unwrap();
        let mut sim = Simulation::from_definition(&def);
        let mut start = sim.snapshot();
        start.cars[0].body.x = 1_000_000.;
        start.cars[1].physics.power = 98.;
        sim.restore(&start);
        for _ in 0..hz * 12 {
            sim.step([Input::NEUTRAL]);
        }
        let state = sim.snapshot();
        let car = &state.cars[1];
        assert!(
            car.physics.power < 98. * 0.8,
            "{hz} Hz: no jump means no invented power refill"
        );
        assert_eq!(car.physics.xtpower, 0);
        assert!(!matches!(
            car.ai.as_ref().unwrap().goal(),
            Some(GoalKind::Power(_))
        ));
    }
}

#[test]
fn a_repair_approach_keeps_its_lane_while_a_parallel_car_is_beside_it() {
    for hz in [21, 120] {
        let definition = RaceDefinition::new(
            Track {
                laps: 15,
                trackers: vec![],
                checkpoints: [14000, -14000]
                    .into_iter()
                    .map(|z| crate::race::Checkpoint {
                        x: 0,
                        y: 250,
                        z,
                        axis: crate::race::Axis::Z,
                    })
                    .collect(),
                repairs: vec![RepairStation {
                    position: [-4000, 250, 5000],
                    rotated: false,
                    special: false,
                }],
                ..Default::default()
            },
            vec![crate::car::CarDefinition::tornado(); 2],
            0,
        )
        .unwrap()
        .with_bots(1)
        .unwrap()
        .with_ai_profiles(&[config::Profile::advanced_racer()])
        .unwrap()
        .with_tick_hz(hz)
        .unwrap();
        let mut sim = Simulation::from_definition(&definition);
        let mut start = sim.snapshot();
        for (car, x) in start.cars.iter_mut().zip([-600.0, 0.0]) {
            car.body.x = x;
            car.body.z = 0.0;
            car.body.y = 206.0;
            car.body.xz = 0.0;
            car.physics.speed = 160.0;
            car.physics.scz.fill(160.0);
            car.physics.power = 98.0;
            car.physics.xtpower = 210;
            car.physics.wtouch = true;
            car.physics.mtouch = true;
        }
        let damage = definition.cars()[1].maximum_damage() * 85 / 100;
        start.cars[1].physics.hitmag = damage;
        sim.restore(&start);
        let mut replay =
            crate::rollback::SyncTest::new(Simulation::from_definition(&definition)).unwrap();
        let cell = ggrs::GameStateCell::default();
        cell.save(0, Some(start), None);
        replay
            .state
            .apply(vec![ggrs::GgrsRequest::LoadGameState { cell, frame: 0 }])
            .unwrap();
        for tick in 0..hz {
            sim.step([super::input(Input::UP)]);
            replay.step([super::input(Input::UP)]).unwrap();
            let snapshot = sim.snapshot();
            assert_eq!(snapshot, replay.snapshot(), "hz={hz} tick={tick}");
            let car = &snapshot.cars[1];
            assert_eq!(
                car.physics.hitmag, damage,
                "do not cross into parallel traffic"
            );
            assert!(
                car.body.x.abs() < 1.0,
                "hold the lane while the peer is beside us: hz={hz} tick={tick}"
            );
            assert_eq!(
                car.ai.as_ref().unwrap().objective(),
                Some(GoalKind::Repair(0))
            );
        }
        assert!(
            sim.snapshot().cars[1].body.z > 2000.0,
            "holding a lane must still make forward progress"
        );
        assert!(replay.state.rollbacks > 0);
    }
}

#[test]
fn power_jump_must_land_within_the_bend() {
    for hz in [21, 120] {
        for (bend, seek) in [(8000, false), (20000, true)] {
            let course = super::corner_tests::right_angle(bend);
            let mut sim =
                scenario_with_ramp(hz, false, config::Profile::advanced_racer(), 0, course);
            sim.step([Input::NEUTRAL]);
            let goal = sim.snapshot().cars[1].ai.as_ref().unwrap().goal();
            assert_eq!(
                matches!(goal, Some(GoalKind::Power(_))),
                seek,
                "{hz} Hz bend={bend} goal={goal:?}"
            );
        }
    }
}

#[test]
fn full_power_racer_sets_up_for_a_bend_after_a_jump_and_replays() {
    for hz in [21, 120] {
        for bend in [11_000, 30_000] {
            let start = || {
                let mut profile = config::Profile::advanced_racer();
                profile.goals.retain(|g| matches!(g, config::Goal::Race(_)));
                let mut sim = ramp_driver(
                    hz,
                    false,
                    profile,
                    0,
                    super::corner_tests::right_angle(bend),
                );
                let mut state = sim.snapshot();
                state.cars[1].body.x = 0.0;
                state.cars[1].physics.power = 98.0;
                sim.restore(&state);
                sim
            };
            let mut sim = start();
            let mut replay = crate::rollback::SyncTest::new(start()).unwrap();
            let mut airborne = false;
            let mut landed = false;
            for tick in 0..hz * 5 {
                sim.step([Input::NEUTRAL]);
                replay.step([Input::NEUTRAL]).unwrap();
                assert_eq!(sim.snapshot(), replay.snapshot());
                if tick == 0 {
                    assert_eq!(
                        sim.last_inputs()[1].bits() & Input::DOWN != 0,
                        bend == 11_000
                    );
                }
                let me = &sim.ai_observations()[1];
                if airborne && me.contact.supported() {
                    let road = me.route.unwrap();
                    assert!(
                        road.landing_deviation(me.position)
                            < f32::from(config::Racing::default().corridor_width),
                        "{hz} Hz at bend {bend} landed at {:?}",
                        me.position
                    );
                    landed = true;
                    break;
                }
                airborne |= me.position[2] < -6500.0 && !me.contact.supported();
            }
            assert!(landed, "{hz} Hz at bend {bend}");
        }
    }
}
