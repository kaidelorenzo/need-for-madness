//! Decisions must clear real obstacles using ordinary race ticks and inputs.
use super::*;
use crate::{
    car::CarDefinition,
    definition::RaceDefinition,
    legacy_physics::Tracker,
    race::{Simulation, Snapshot},
    rollback::SyncTest,
};

fn wall(z: i32, top: i32) -> Tracker {
    Tracker {
        source_object: None,
        x: 0,
        y: 250 - top / 2,
        z,
        radx: 400,
        rady: top / 2,
        radz: 100,
        xy: 0,
        zy: 90,
        skid: 0,
        damage: 3,
        notwall: false,
    }
}
fn race(hz: u32, trackers: Vec<Tracker>, profile: config::Profile) -> RaceDefinition {
    RaceDefinition::new(
        Track {
            trackers,
            ..Track::default()
        },
        vec![CarDefinition::tornado(); 2],
        0,
    )
    .unwrap()
    .with_bots(1)
    .unwrap()
    .with_ai_profiles(&[profile])
    .unwrap()
    .with_tick_hz(hz)
    .unwrap()
    .with_experimental_scaling(true)
}
fn start(definition: &RaceDefinition, setup: impl FnOnce(&mut Snapshot)) -> Simulation {
    let mut sim = Simulation::from_definition(definition);
    let mut snapshot = sim.snapshot();
    snapshot.cars[0].body.x = 100_000.0;
    let car = &mut snapshot.cars[1];
    car.body.x = 0.0;
    car.body.z = 0.0;
    car.physics.power = 98.0;
    car.physics.xtpower = 200;
    car.physics.speed = 230.0;
    car.physics.scz.fill(230.0);
    car.physics.mtouch = true;
    car.physics.wtouch = true;
    car.physics.gtouch = true;
    setup(&mut snapshot);
    sim.restore(&snapshot);
    sim
}
#[test]
fn advanced_presets_detour_before_wall_contact_and_pass_at_speed() {
    for hz in [20, 21, 59, 120, 144, 240] {
        for profile in [
            config::Profile::advanced_racer(),
            config::Profile::advanced_aggressor(),
        ] {
            for experimental in [false, true] {
                let definition = race(hz, vec![wall(4000, 2000)], profile.clone())
                    .with_experimental_scaling(experimental);
                let mut sim = start(&definition, |_| {});
                let mut replay = SyncTest::new(start(&definition, |_| {})).unwrap();
                let mut steered_early = false;
                let mut passed = false;
                for _ in 0..hz * 5 {
                    sim.step([Input::NEUTRAL]);
                    replay.step([Input::NEUTRAL]).unwrap();
                    let snapshot = sim.snapshot();
                    assert_eq!(snapshot, replay.snapshot());
                    let car = &snapshot.cars[1];
                    steered_early |= car.body.z < 3000.0 && car.body.x.abs() > 100.0;
                    assert_eq!(
                        car.physics.hitmag, 0,
                        "{hz} Hz proactive wall plan still collided at x={} z={}",
                        car.body.x, car.body.z
                    );
                    if car.body.z > 5000.0 {
                        passed = true;
                        break;
                    }
                }
                assert!(
                    steered_early && passed,
                    "{hz} Hz bot did not proactively pass the wall"
                );
            }
        }
    }
}
#[test]
fn natural_ramp_jump_is_preferred_when_it_clears_the_wall() {
    for hz in [20, 21, 59, 120, 144, 240] {
        let ramp = Tracker {
            source_object: None,
            x: 0,
            y: -114,
            z: 2000,
            radx: 800,
            rady: 400,
            radz: 1000,
            xy: 0,
            zy: -20,
            skid: 0,
            damage: 1,
            notwall: false,
        };
        let definition = race(
            hz,
            vec![ramp, wall(4000, 500)],
            config::Profile::advanced_racer(),
        );
        let mut sim = start(&definition, |_| {});
        let mut launched = false;
        let mut passed = false;
        for _ in 0..hz * 5 {
            sim.step([Input::NEUTRAL]);
            let snapshot = sim.snapshot();
            let car = &snapshot.cars[1];
            launched |= car.body.z > 2500.0 && !car.physics.wtouch && car.body.y < 0.0;
            assert_eq!(
                car.physics.hitmag, 0,
                "{hz} Hz jump hit wall at x={} y={} z={}",
                car.body.x, car.body.y, car.body.z
            );
            assert!(
                car.body.x.abs() < 800.0,
                "{hz} Hz rejected a clear ramp jump and detoured: {}",
                car.body.x
            );
            if car.body.z > 5000.0 {
                passed = true;
                break;
            }
        }
        assert!(
            launched && passed,
            "{hz} Hz failed its natural ramp/wall jump"
        );
    }
}
#[test]
fn airborne_wall_clearance_uses_balanced_lift_and_replays() {
    let mut profile = config::Profile::advanced_racer();
    // No route-progress reward for boosting: this isolates obstacle clearance.
    profile.goals.clear();
    for hz in [20, 21, 59, 120, 144, 240] {
        let mut barrier = wall(1800, 600);
        barrier.y = -150; // canonical top is 700
        let definition = race(hz, vec![barrier], profile.clone());
        let setup = |snapshot: &mut Snapshot| {
            let car = &mut snapshot.cars[1];
            car.body.y = -150.0;
            car.physics.speed = 180.0;
            car.physics.scz.fill(180.0);
            car.physics.scy.fill(-60.0);
            car.physics.mtouch = false;
            car.physics.wtouch = false;
            car.physics.gtouch = false;
        };
        let mut sim = start(&definition, setup);
        let mut replay = SyncTest::new(start(&definition, setup)).unwrap();
        let mut used_lift = false;
        let mut passed = false;
        let mut landed = false;
        for _ in 0..hz * 4 {
            sim.step([Input::NEUTRAL]);
            replay.step([Input::NEUTRAL]).unwrap();
            let snapshot = sim.snapshot();
            assert_eq!(snapshot, replay.snapshot());
            let car = &snapshot.cars[1];
            used_lift |= car.physics.ucomp > 0.0 && car.physics.dcomp > 0.0;
            assert_eq!(
                car.physics.hitmag, 0,
                "{hz} Hz airborne avoidance hit the wall"
            );
            passed |= car.body.z > 2300.0;
            landed |= passed && car.physics.mtouch && !car.physics.capsized;
        }
        assert!(
            used_lift && passed && landed,
            "{hz} Hz lift={used_lift} passed={passed} landed={landed}"
        );
        assert!(replay.state.rollbacks > 0);
    }
}

#[test]
fn jump_queries_reject_unreachable_launches_and_unclearable_walls() {
    let ramp = Tracker {
        source_object: None,
        x: 0,
        y: -114,
        z: 2000,
        radx: 800,
        rady: 400,
        radz: 1000,
        xy: 0,
        zy: -20,
        skid: 0,
        damage: 1,
        notwall: false,
    };
    for (height, offset, speed, viable) in [
        (500, 0, 230.0, true),
        (3000, 0, 230.0, false),
        (500, -1500, 230.0, false),
        (500, 0, 50.0, false),
    ] {
        let mut ramp = ramp.clone();
        ramp.y += offset;
        let definition = race(
            120,
            vec![ramp, wall(4000, height)],
            config::Profile::advanced_racer(),
        );
        let mut sim = start(&definition, |snapshot| {
            snapshot.cars[1].physics.speed = speed;
            snapshot.cars[1].physics.scz.fill(speed);
        });
        sim.step([Input::NEUTRAL]);
        let car = &sim.ai_observations()[1];
        let index = perception::TrackIndex::new(definition.track());
        let view = index.view(definition.track());
        let target = [0.0, car.position[1], -14_000.0];
        let hit = view
            .wall_clearance(car.position, target, car.radius + 180.0)
            .unwrap();
        assert_eq!(
            view.ramp_jump(car, target, hit, car.radius + 180.0)
                .is_some(),
            viable,
            "height={height} offset={offset} speed={speed}"
        );
    }
}

#[test]
fn a_clear_flight_arc_is_not_enough_when_the_ramp_approach_is_blocked() {
    let ramp = Tracker {
        source_object: None,
        x: 0,
        y: -114,
        z: 2000,
        radx: 800,
        rady: 400,
        radz: 1000,
        xy: 0,
        zy: -20,
        skid: 0,
        damage: 1,
        notwall: false,
    };
    let overhead = Tracker {
        source_object: None,
        x: 0,
        y: -300,
        z: 2500,
        radx: 800,
        rady: 100,
        radz: 100,
        xy: 0,
        zy: 90,
        skid: 0,
        damage: 1,
        notwall: false,
    };
    let definition = race(
        120,
        vec![ramp, wall(4000, 500), overhead],
        config::Profile::advanced_racer(),
    );
    let mut sim = start(&definition, |_| {});
    sim.step([Input::NEUTRAL]);
    let car = &sim.ai_observations()[1];
    let index = perception::TrackIndex::new(definition.track());
    let view = index.view(definition.track());
    let target = [0.0, car.position[1], -14_000.0];
    let hit = view
        .wall_clearance(car.position, target, car.radius + 180.0)
        .unwrap();
    assert_eq!(
        hit.tracker, 1,
        "the overhead obstacle does not block the flat approach ray"
    );
    assert!(
        view.ramp_jump(car, target, hit, car.radius + 180.0)
            .is_none(),
        "must not promise a takeoff through an overhead obstruction"
    );
}

#[test]
fn drivers_clear_a_fenced_ramp_without_repeating_its_front_corner() {
    // Stage 26 uses this original ramp at z=22400, facing the other way.
    // Isolate its entry so this contract needs no full-race warmup or AI memory.
    let model =
        crate::model::Model::parse_object(include_str!("../../../../assets/models/cramp35.rad"))
            .unwrap();
    let trackers: Vec<_> = model
        .trackers()
        .iter()
        .map(|wall| {
            crate::stage::transformed_tracker(wall, [0, 250 - model.geometry().grat, 4000], 0)
        })
        .collect();
    for hz in [20, 21, 59, 120, 144, 240] {
        for profile in [
            config::Profile::default(),
            config::Profile::advanced_racer(),
        ] {
            let definition = race(hz, trackers.clone(), profile);
            for offset in [-117.0, 117.0] {
                let mut sim = start(&definition, |snapshot| {
                    let car = &mut snapshot.cars[1];
                    car.body.x = offset;
                    car.physics.power = 30.0;
                    car.physics.xtpower = 0;
                    car.physics.speed = 40.0;
                    car.physics.scz.fill(40.0);
                });
                let initial = sim.snapshot();
                let mut passed = false;
                for _ in 0..hz * 20 {
                    sim.step([Input::NEUTRAL]);
                    if sim.snapshot().cars[1].body.z > 7000.0 {
                        passed = true;
                        break;
                    }
                }
                let car = &sim.snapshot().cars[1];
                assert!(
                    passed,
                    "{hz} Hz / offset {offset}: x={} z={} speed={} ai={:?}",
                    car.body.x, car.body.z, car.physics.speed, car.ai
                );
                let final_state = sim.snapshot();
                sim.restore(&initial);
                while sim.frame() < final_state.frame {
                    sim.step([Input::NEUTRAL]);
                }
                assert_eq!(sim.snapshot(), final_state);
            }
        }
    }
}

#[test]
fn racing_bots_pass_compound_bumper_posts_without_driving_into_them() {
    let model = std::sync::Arc::new(
        crate::model::Model::parse_object(include_str!("../../../../assets/models/spikes.rad"))
            .unwrap(),
    );
    let track = Track::parse_stage("set(37,300,4000,0)\nchk(37,10000,30000,0,1)", |_| {
        Ok(model.clone())
    })
    .unwrap();
    for hz in [21, 120] {
        let definition = race(
            hz,
            track.trackers.clone(),
            config::Profile::advanced_racer(),
        );
        let mut sim = start(&definition, |_| {});
        let mut passed = false;
        let mut steered_early = false;
        for _ in 0..hz * 6 {
            sim.step([Input::NEUTRAL]);
            let snapshot = sim.snapshot();
            let car = &snapshot.cars[1];
            steered_early |= car.body.z < 3000.0 && car.body.x.abs() > 100.0;
            assert_eq!(
                car.physics.hitmag, 0,
                "{hz} Hz car hit bumper at {}, {}",
                car.body.x, car.body.z
            );
            if car.body.z > 6000.0 {
                passed = true;
                break;
            }
        }
        assert!(
            passed && steered_early,
            "{hz} Hz bot did not steer clear of compound bumper"
        );
    }
}
