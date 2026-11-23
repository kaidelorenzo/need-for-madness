use super::*;
use crate::{
    ai::{config::Profile, perception::TrackIndex},
    car::CarDefinition,
    definition::RaceDefinition,
    input::Input,
    race::{Simulation, Track},
};

#[test]
fn a_nearby_ramp_cannot_hide_an_out_of_range_staging_entry() {
    let track = Track {
        trackers: vec![crate::legacy_physics::Tracker {
            source_object: None,
            x: 0,
            y: -327,
            z: 5000,
            radx: 1400,
            rady: 1000,
            radz: 1000,
            xy: 0,
            zy: -30,
            skid: 0,
            damage: 1,
            notwall: false,
        }],
        repairs: vec![crate::stage::RepairStation {
            position: [0, -1950, 9000],
            rotated: false,
            special: false,
        }],
        ..Track::default()
    };
    let index = TrackIndex::new(&track);
    let mut sim = Simulation::default();
    sim.step([Input::NEUTRAL; 2]);
    let snapshot = sim.snapshot();
    let mut car = sim.ai_observations()[0].clone();
    car.position = [0.0, car.wheel_offset, -6500.0];
    car.pose.yaw = 180.0;
    car.power = 98.0;
    car.speed = car.powered_speed();
    car.velocity = [0.0, 0.0, car.speed];
    let ctx = Context {
        planning_lead: 0,
        prediction: None,
        me: &car,
        cars: &[],
        track: &track,
        index: &index,
        progress: &snapshot.cars[0].progress,
        race: &snapshot.race,
        hz: 120,
    };
    let target = crate::world::position(track.repairs[0].position);
    let config = Repair {
        max_distance: 7000,
        ..Default::default()
    };
    let candidates = ctx
        .geometry()
        .launch_candidates(&car, 7000.0, target.map(|v| v as f32));
    assert!(
        !candidates.is_empty(),
        "the nearby ramp is a geometric candidate"
    );
    assert!(
        candidates
            .iter()
            .all(|launch| launch.approach_distance > 7000.0)
    );
    assert!(
        candidates.iter().any(|launch| {
            let mut airborne = car.clone();
            airborne.aerial_control = crate::air_control::AerialControl::Ready;
            airborne.position = launch.origin;
            airborne.pose.position = launch.origin;
            airborne.velocity = launch.velocity;
            airborne.pose.yaw = libm::atan2f(-launch.velocity[0], -launch.velocity[2]).to_degrees();
            airborne.attitude = [
                0.0,
                libm::atan2f(
                    launch.velocity[1],
                    launch.velocity[0].hypot(launch.velocity[2]),
                )
                .to_degrees(),
            ];
            interception(&ctx, &airborne, target, &config)
        }),
        "the ideal flight alone would admit this out-of-range approach"
    );
    assert!(repair_launch_with(&ctx, &car, target, &config).is_none());
}

#[test]
fn no_plan_does_not_cool_down_a_newly_available_repair() {
    for hz in [21, 120] {
        let definition = RaceDefinition::new(
            Track {
                repairs: vec![crate::stage::RepairStation {
                    position: [0, 250, 2500],
                    rotated: false,
                    special: false,
                }],
                ..Track::default()
            },
            vec![CarDefinition::tornado()],
            0,
        )
        .unwrap();
        let track = definition.track();
        let index = TrackIndex::new(track);
        let mut sim = Simulation::from_definition(&definition);
        sim.step([Input::NEUTRAL]);
        let snapshot = sim.snapshot();
        let mut car = sim.ai_observations()[0].clone();
        car.damage = 70;
        let mut ctx = Context {
            planning_lead: 0,
            prediction: None,
            me: &car,
            cars: &[],
            track,
            progress: &snapshot.cars[0].progress,
            race: &snapshot.race,
            hz,
            index: &index,
        };
        let config = Repair {
            max_distance: 1000,
            ..Repair::default()
        };
        let mut memory = RepairMemory::default();
        assert!(memory.goal(&ctx, &config, false).is_none());
        let mut nearby = car.clone();
        nearby.position[2] = -2000.0; // Moving into range, without any failed attempt.
        ctx.me = &nearby;
        let mut selected = false;
        for _ in 0..hz / 2 {
            memory.observe(&ctx, &config);
            selected |= memory.goal(&ctx, &config, false).is_some();
        }
        assert!(
            selected,
            "a new opportunity is not blocked by the two-second attempt cooldown at {hz} Hz"
        );
    }
}

#[test]
fn sustained_balanced_lift_can_admit_and_reach_a_repair() {
    for hz in [21, 120] {
        let definition = RaceDefinition::new(
            Track {
                repairs: vec![crate::stage::RepairStation {
                    position: [0, -2300, 5800],
                    rotated: false,
                    special: false,
                }],
                ..Track::default()
            },
            vec![CarDefinition::tornado()],
            0,
        )
        .unwrap()
        .with_tick_hz(hz)
        .unwrap();
        let track = definition.track();
        let index = TrackIndex::new(track);
        let mut sim = Simulation::from_definition(&definition);
        let mut start = sim.snapshot();
        let car = &mut start.cars[0];
        car.body.y = -750.0;
        car.physics.scy.fill(-80.0);
        car.physics.scz.fill(160.0);
        car.physics.speed = 160.0;
        car.physics.power = 98.0;
        car.physics.hitmag = definition.cars()[0].spec().maxmag * 7 / 10;
        car.physics.mtouch = false;
        car.physics.wtouch = false;
        car.physics.gtouch = false;
        sim.restore(&start);
        sim.step([Input::NEUTRAL]);
        let snapshot = sim.snapshot();
        let cars = sim.ai_observations();
        let ctx = Context {
            planning_lead: 0,
            prediction: None,
            me: &cars[0],
            cars,
            track,
            progress: &snapshot.cars[0].progress,
            race: &snapshot.race,
            hz,
            index: &index,
        };
        let target = crate::world::position(track.repairs[0].position);
        let neutral = ctx.geometry().landing(ctx.me).unwrap();
        let brief = ctx
            .me
            .flight_approach(
                target.map(|v| v as f32),
                super::super::input(Input::HANDBRAKE | Input::UP | Input::DOWN),
                neutral.seconds.min(0.5),
                neutral.seconds,
            )
            .unwrap();
        assert!(
            brief.distance >= 550.0 + ctx.me.radius,
            "the previous brief-hold query rejects this flight"
        );
        assert!(interception(&ctx, ctx.me, target, &Repair::default()));
        assert!(
            RepairMemory::default()
                .goal(
                    &ctx,
                    &Repair {
                        max_distance: 1000,
                        ..Repair::default()
                    },
                    false,
                )
                .is_some(),
            "an achievable airborne repair is not bounded by the ground approach search radius"
        );
        for _ in 0..hz * 2 {
            sim.step([super::super::input(
                Input::HANDBRAKE | Input::UP | Input::DOWN,
            )]);
        }
        assert!(
            sim.snapshot().cars[0].progress.repair.repairs > 0,
            "real held inputs reach the ring at {hz} Hz"
        );
    }
}

#[test]
#[ignore = "real-track repair admission diagnosis"]
fn report_repair_admission() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    for stage in [3, 7] {
        let source = std::fs::read_to_string(root.join(format!("stages/{stage}.txt"))).unwrap();
        let track = Track::parse_stage(&source, |id| {
            let name = crate::catalog::OBJECT_NAMES[id - 10];
            let source = std::fs::read_to_string(root.join(format!("models/{name}.rad"))).unwrap();
            crate::model::Model::parse_object(&source).map(std::sync::Arc::new)
        })
        .unwrap();
        let index = TrackIndex::new(&track);
        for hz in [21, 120] {
            let definition =
                RaceDefinition::new(track.clone(), vec![CarDefinition::tornado(); 2], 0)
                    .unwrap()
                    .with_bots(1)
                    .unwrap()
                    .with_ai_profiles(&[Profile::advanced_racer()])
                    .unwrap()
                    .with_tick_hz(hz)
                    .unwrap();
            let mut sim = Simulation::from_definition(&definition);
            let mut initial = sim.snapshot();
            initial.cars[0].body.x = 100_000.0;
            initial.cars[1].physics.hitmag = definition.cars()[1].spec().maxmag * 7 / 10;
            initial.cars[1].physics.power = 40.0;
            sim.restore(&initial);
            for tick in 0..hz * 40 {
                sim.step([Input::NEUTRAL]);
                if tick % hz != 0 {
                    continue;
                }
                let state = sim.snapshot();
                let cars = sim.ai_observations();
                let ctx = Context {
                    planning_lead: 0,
                    prediction: None,
                    me: &cars[1],
                    cars,
                    track: &track,
                    progress: &state.cars[1].progress,
                    race: &state.race,
                    hz,
                    index: &index,
                };
                let target = crate::world::position(track.repairs[0].position);
                let range = distance(ctx.me.position, [target[0] as f32, target[2] as f32]);
                if range > 12000.0 {
                    continue;
                }
                let raw = ctx
                    .geometry()
                    .launches(ctx.me, 12000.0, target.map(|v| v as f32));
                println!(
                    "ADMIT stage={stage} hz={hz} t={} damage={} power={:.0} range={range:.0} height={:.0} grounded={} ramps={} reachable={} launch={} goal={:?}",
                    tick / hz,
                    ctx.me.damage,
                    ctx.me.power,
                    (target[1] as f32 - ctx.me.position[1]),
                    ctx.grounded(),
                    raw.len(),
                    reachable(&ctx, target, &Repair::default()),
                    repair_launch(&ctx, target, &Repair::default()).is_some(),
                    state.cars[1].ai.as_ref().unwrap().goal()
                );
            }
        }
    }
}

#[test]
fn a_large_car_does_not_expand_the_body_center_repair_envelope() {
    let definition = RaceDefinition::new(
        Track {
            repairs: vec![crate::stage::RepairStation {
                position: [600, -1200, 1600],
                rotated: false,
                special: false,
            }],
            ..Default::default()
        },
        vec![CarDefinition::tornado()],
        0,
    )
    .unwrap();
    let mut sim = Simulation::from_definition(&definition);
    let mut start = sim.snapshot();
    let car = &mut start.cars[0];
    car.body.x = 0.0;
    car.body.y = -750.0;
    car.physics.scy.fill(-80.0);
    car.physics.scz.fill(160.0);
    car.physics.speed = 160.0;
    car.physics.mtouch = false;
    car.physics.wtouch = false;
    car.physics.gtouch = false;
    sim.restore(&start);
    sim.step([Input::NEUTRAL]);
    let state = sim.snapshot();
    let mut me = sim.ai_observations()[0].clone();
    me.radius = 300.0;
    let index = TrackIndex::new(definition.track());
    let ctx = Context {
        planning_lead: 0,
        prediction: None,
        me: &me,
        cars: std::slice::from_ref(&me),
        track: definition.track(),
        progress: &state.cars[0].progress,
        race: &state.race,
        hz: definition.tick_hz(),
        index: &index,
    };
    let target = crate::world::position(ctx.track.repairs[0].position);
    assert!(
        !interception(&ctx, &me, target, &Repair::default()),
        "the evaluated inputs keep x=0; the ring at x=600 never accepts that body center"
    );
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "One resource fixture covers retry capability and partial/full award transitions"
)]
fn failed_flight_needs_new_capability_and_partial_power_keeps_preparing() {
    let definition = RaceDefinition::new(
        Track {
            repairs: vec![crate::stage::RepairStation {
                position: [0, -20_000, 0],
                rotated: false,
                special: false,
            }],
            ..Track::default()
        },
        vec![CarDefinition::tornado()],
        0,
    )
    .unwrap();
    let mut sim = Simulation::from_definition(&definition);
    sim.step([Input::NEUTRAL]);
    let mut state = sim.snapshot();
    let mut car = sim.ai_observations()[0].clone();
    car.damage = 85;
    car.power = 40.0;
    state.cars[0].progress.next_checkpoint = 1;
    let index = TrackIndex::new(definition.track());
    let config = Repair::default();
    let ctx = Context {
        planning_lead: 0,
        prediction: None,
        me: &car,
        cars: &[],
        track: definition.track(),
        progress: &state.cars[0].progress,
        race: &state.race,
        hz: definition.tick_hz(),
        index: &index,
    };
    for (kind, retained) in [(FailureKind::Flight, true), (FailureKind::Approach, false)] {
        let mut memory = RepairMemory {
            failed: Some(Failure {
                station: 0,
                checkpoint: 0,
                lap: 0,
                power: 40,
                kind,
            }),
            ..Default::default()
        };
        memory.observe(&ctx, &config);
        assert_eq!(
            memory.failed.is_some(),
            retained,
            "checkpoint progress is not new launch capability"
        );
        let mut improved = car.clone();
        improved.power = 70.0;
        let improved_ctx = Context {
            me: &improved,
            ..ctx
        };
        memory.observe(&improved_ctx, &config);
        assert!(
            memory.failed.is_none(),
            "a real award allows another qualified attempt"
        );
    }
    let mut memory = RepairMemory {
        preparation: Some(Preparation {
            station: 0,
            starting_power: 40.0_f32.to_bits(),
        }),
        ..Default::default()
    };
    let route = crate::ai::navigation::RoutePlan {
        goal: crate::ai::navigation::goal(&ctx, &crate::ai::config::Racing::default()),
        corridor: 1000,
    };
    let mut power = crate::ai::power::PowerMemory::default();
    let mut improved = car.clone();
    improved.power = 70.0;
    let improved_ctx = Context {
        me: &improved,
        ..ctx
    };
    memory.plan(
        &improved_ctx,
        &config,
        route,
        &mut power,
        Some(&crate::ai::config::Stunts::default()),
    );
    assert!(
        memory.building_power(),
        "a partial award does not finish the requested full-power task"
    );
    let mut complete = improved.clone();
    complete.power = 98.0;
    let complete_ctx = Context {
        me: &complete,
        ..ctx
    };
    memory.plan(
        &complete_ctx,
        &config,
        route,
        &mut power,
        Some(&crate::ai::config::Stunts::default()),
    );
    assert!(!memory.building_power());
}

#[test]
fn alignment_progress_survives_a_detour_but_not_circling_or_a_missing_route() {
    for hz in [21, 120] {
        let track = Track {
            repairs: vec![crate::stage::RepairStation {
                position: [-2000, 250, 0],
                rotated: false,
                special: false,
            }],
            ..Default::default()
        };
        let index = TrackIndex::new(&track);
        let mut sim = Simulation::default();
        sim.step([Input::NEUTRAL; 2]);
        let state = sim.snapshot();
        let mut car = sim.ai_observations()[0].clone();
        car.damage = 70;
        car.contact.wheel_support = true;
        let launch = super::super::perception::Launch {
            ramp: 0,
            tracker: 0,
            entry: [-2000.0, 0.0, 0.0],
            exit: [-2000.0, 500.0, -5000.0],
            origin: [0.0; 3],
            velocity: [0.0; 3],
            approach_distance: 2000.0,
            lateral_clearance: [-100.0, 100.0],
            landing: index.view(&track).landing(&car).unwrap(),
        };
        let mut memory = RepairMemory {
            target: Some(0),
            approach: Some(Approach::new(launch, [0.0; 3])),
            closest: i32::MAX,
            remaining: ticks(6000, hz),
            ..Default::default()
        };
        let config = Repair::default();
        // An 8,000 cm route goes via (0, -3,000), (-2,000, -3,000)
        // before reaching (-2,000, 0). Its first leg moves away from the entry.
        for tick in 0..hz * 3 {
            car.position = [0.0, 0.0, -1000.0 * tick as f32 / hz as f32];
            let ctx = Context {
                planning_lead: 0,
                prediction: None,
                me: &car,
                cars: &[],
                track: &track,
                index: &index,
                hz,
                progress: &state.cars[0].progress,
                race: &state.race,
            };
            let previous_best = memory.closest;
            let route_distance =
                (tick != hz).then_some(8000.0 - 1000.0 * f64::from(tick) / f64::from(hz));
            memory.observe_elapsed(&ctx, &config, 1, route_distance);
            if route_distance.is_none() {
                assert_eq!(
                    memory.closest, previous_best,
                    "missing navigation cannot replace routed distance with a shorter chord"
                );
            }
            assert!(
                !memory.attempt_expired(&ctx, &config),
                "useful detour at {hz} Hz tick {tick}"
            );
        }
        let best = memory.closest;
        let mut missing_route = memory.clone();
        let ctx = Context {
            planning_lead: 0,
            prediction: None,
            me: &car,
            cars: &[],
            track: &track,
            index: &index,
            hz,
            progress: &state.cars[0].progress,
            race: &state.race,
        };
        for tick in 0..ticks(config.no_progress_ms, hz) {
            // Replanning/looping can change the estimate, without beating the
            // best distance already achieved. Neither resets the guard.
            missing_route.observe_elapsed(&ctx, &config, 1, None);
            memory.observe_elapsed(
                &ctx,
                &config,
                1,
                Some(f64::from(best) + f64::from(tick % 2) * 100.0),
            );
        }
        assert!(
            memory.attempt_expired(&ctx, &config),
            "circling still expires at {hz} Hz"
        );
        assert!(missing_route.attempt_expired(&ctx, &config));
        assert_eq!(missing_route.closest, best);
    }
}

#[test]
fn underpowered_damaged_car_repairs_earlier_in_threatening_traffic() {
    let players = crate::roster::PlayerCount::new(2).unwrap();
    let definition = RaceDefinition::practice(players);
    let mut sim = Simulation::from_definition(&definition);
    sim.step([Input::NEUTRAL; 2]);
    let snapshot = sim.snapshot();
    let mut cars = sim.ai_observations().to_vec();
    cars[0].power = 40.0;
    cars[0].damage = 70;
    cars[1].power = 98.0;
    let track = definition.track();
    let config = Repair::default();
    let index = TrackIndex::new(track);

    for (separation, damage, expected) in [
        (600.0, 0, true),
        (600.0, 90, false),
        (f32::from(config.opportunity_radius) + 1000.0, 0, false),
    ] {
        cars[1].position = cars[0].position;
        cars[1].position[0] += separation;
        cars[1].damage = damage;
        let ctx = Context {
            planning_lead: 0,
            prediction: None,
            me: &cars[0],
            cars: &cars,
            track,
            progress: &snapshot.cars[0].progress,
            race: &snapshot.race,
            hz: 120,
            index: &index,
        };
        assert_eq!(
            urgent(&ctx, &config),
            expected,
            "distance={separation} damage={damage}"
        );
    }
}
