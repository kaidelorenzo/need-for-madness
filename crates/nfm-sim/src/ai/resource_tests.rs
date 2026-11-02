//! Complete ground approach -> jump -> resource objective through real inputs.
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
            .retain(|g| !matches!(g, config::Goal::Repair(_)));
        profile
            .goals
            .insert(0, config::Goal::Power(config::Power::default()));
    }
    let track = Track {
        trackers: vec![Tracker {
            x: 0,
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
        ..Track::default()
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
                "repair through real inputs: {hz} Hz, power {power}, entry speed {speed}"
            );
        }
    }
}
