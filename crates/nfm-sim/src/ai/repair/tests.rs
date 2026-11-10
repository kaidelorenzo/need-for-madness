use super::*;
use crate::{
    ai::{config::Profile, perception::TrackIndex},
    car::CarDefinition,
    definition::RaceDefinition,
    input::Input,
    race::{Simulation, Track},
};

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
        assert!(memory.goal(&ctx, &config).is_none());
        let mut nearby = car.clone();
        nearby.position[2] = -2000.0; // Moving into range, without any failed attempt.
        ctx.me = &nearby;
        let mut selected = false;
        for _ in 0..hz / 2 {
            memory.observe(&ctx, &config);
            selected |= memory.goal(&ctx, &config).is_some();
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
                    }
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
