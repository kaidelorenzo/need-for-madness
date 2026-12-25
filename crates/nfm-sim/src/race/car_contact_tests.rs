//! Moving contact episodes: isolate Mad.colide from its following drive pass.
use super::*;
use crate::{
    definition::RaceDefinition,
    legacy_physics::{CarImpact, Step},
};
use bevy_ecs::system::RunSystemOnce;
mod exposure;
mod impact_analysis;
mod repeated;
mod separation;
mod single_impact;

fn attacker(slot: usize) -> Arc<CarDefinition> {
    let source = match slot {
        0 => include_str!("../../../../assets/models/2000tornados.rad"),
        1 => include_str!("../../../../assets/models/formula7.rad"),
        11 => include_str!("../../../../assets/models/king.rad"),
        12 => include_str!("../../../../assets/models/audir8.rad"),
        13 => include_str!("../../../../assets/models/masheen.rad"),
        14 => include_str!("../../../../assets/models/radicalone.rad"),
        15 => include_str!("../../../../assets/models/drmonster.rad"),
        _ => unreachable!("saved original car fixtures"),
    };
    Arc::new(CarDefinition::from_rad(source, crate::car::BUILTIN_SPECS[slot]).unwrap())
}

fn fixture(slot: usize, timing: Step, deformation: bool) -> Simulation {
    let definition = RaceDefinition::new(
        Track {
            trackers: vec![],
            ..Track::default()
        },
        vec![attacker(slot), CarDefinition::tornado()],
        0,
    )
    .unwrap();
    let mut sim = Simulation::from_definition(&definition);
    sim.world.resource_mut::<FixedStep>().0 = timing;
    for (index, entity) in sim.entities.iter().copied().enumerate() {
        {
            let mut body = sim.world.get_mut::<VehicleBody>(entity).unwrap();
            body.x = 0.0;
            body.y = 250.0 - body.geometry.grat as f32;
            body.z = if index == 0 { 0.0 } else { 100.0 };
            body.xz = 0.0;
            if !deformation {
                body.polygons = Vec::new().into();
            }
        }
        let mut physics = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
        physics.power = 98.0;
        physics.speed = if index == 0 { 120.0 } else { -45.0 };
        physics.scz = [physics.speed; 4];
    }
    sim
}

#[cfg(feature = "legacy-oracle")]
fn state_values(sim: &Simulation) -> Vec<f32> {
    sim.snapshot()
        .cars
        .iter()
        .flat_map(|car| {
            let body = &car.body;
            let physics = &car.physics;
            [
                body.x,
                body.y,
                body.z,
                body.xz,
                body.xy,
                body.zy,
                physics.speed,
                physics.pxy,
                physics.pzy,
                physics.fxz,
                physics.mxz,
                physics.forca,
            ]
            .into_iter()
            .chain(physics.scx)
            .chain(physics.scy)
            .chain(physics.scz)
        })
        .collect()
}

#[test]
#[cfg(feature = "legacy-oracle")]
#[expect(
    clippy::float_cmp,
    reason = "Exact source arithmetic, allowing equivalent signed zeros, is the fixture contract"
)]
fn moving_car_contact_phases_match_java_at_the_source_step() {
    for (csv, deformation, separating, expected_rows) in [
        (
            include_str!("../../tests/fixtures/car_contact_episode.csv"),
            false,
            false,
            210,
        ),
        (
            include_str!("../../tests/fixtures/car_contact_damage.csv"),
            true,
            false,
            80,
        ),
        (
            include_str!("../../tests/fixtures/car_contact_separating.csv"),
            true,
            true,
            80,
        ),
    ] {
        assert_eq!(csv.lines().count(), expected_rows);
        let mut sim = fixture(0, Step::SOURCE, deformation);
        for line in csv.lines() {
            let values = line.split(',').collect::<Vec<_>>();
            assert_eq!(values.len(), 53, "complete two-car state row");
            let slot = values[0].parse::<usize>().unwrap();
            let tick = values[1].parse::<usize>().unwrap();
            let phase = values[2].parse::<u8>().unwrap();
            if tick == 0 && phase == 0 {
                sim = fixture(slot, Step::SOURCE, deformation);
                if separating {
                    for entity in sim.entities.iter().copied() {
                        let mut p = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
                        p.speed = -p.speed;
                        p.scz = p.scz.map(|v| -v);
                    }
                }
            }
            if phase == 0 {
                for entity in &sim.entities {
                    sim.world.get_mut::<VehiclePhysics>(*entity).unwrap().power = 98.0;
                }
                sim.world.run_system_once(collide).unwrap();
            } else {
                sim.world.run_system_once(drive).unwrap();
            }
            let differences = state_values(&sim)
                .into_iter()
                .zip(&values[3..51])
                .enumerate()
                .filter_map(|(index, (actual, expected))| {
                    let expected = f32::from_bits(u32::from_str_radix(expected, 16).unwrap());
                    (actual != expected).then_some((index, actual, expected))
                })
                .collect::<Vec<_>>();
            for (car, expected) in sim.snapshot().cars.iter().zip(&values[51..]) {
                assert_eq!(
                    car.physics.hitmag,
                    expected.parse::<i32>().unwrap(),
                    "damage slot={slot} tick={tick} phase={phase}"
                );
            }
            assert!(
                differences.is_empty(),
                "slot={slot} tick={tick} phase={phase}: {differences:?}"
            );
        }
    }
}

#[test]
#[ignore = "phase trace for collision impulses, accumulated lift and subsequent support"]
fn report_moving_car_contact_phases() {
    for slot in [12, 13, 14, 15] {
        for hz in [21, 120] {
            let timing = Step::at(hz)
                .with_experimental_scaling(true)
                .with_java_bug_fixes(true);
            let mut sim = fixture(slot, timing, true);
            for tick in 0..hz {
                for phase in 0..2 {
                    if phase == 0 {
                        sim.world.run_system_once(collide).unwrap();
                    } else {
                        sim.world.run_system_once(drive).unwrap();
                    }
                    let state = sim.snapshot();
                    let car = &state.cars[1];
                    println!(
                        "CONTACT_PHASE slot={slot} hz={hz} tick={tick} phase={phase} y={:.6} z={:.6} vy={:.6} vz={:.6} damage={} ground={} tilt={:.6},{:.6}",
                        car.body.y,
                        car.body.z,
                        car.physics.scy.into_iter().sum::<f32>() / 4.0,
                        car.physics.scz.into_iter().sum::<f32>() / 4.0,
                        car.physics.hitmag,
                        car.physics.wtouch,
                        car.body.xy,
                        car.body.zy
                    );
                }
            }
        }
    }
}

#[test]
fn scaled_impacts_discount_only_repeated_damage() {
    let mut sim = fixture(13, Step::SOURCE, true);
    let mut timing = sim.motion_timing();
    assert!(timing.experimental_scaling);
    timing.car_impact = CarImpact::ImpactWear;
    sim.world.resource_mut::<FixedStep>().0 = timing;
    let mut fresh = sim.snapshot();
    sim.world.run_system_once(collide).unwrap();
    let full = sim.snapshot();
    let load = full.cars[0].integration.impact_load[&1];
    assert!(load > 0.);
    // Repeat the identical shove with only the preceding exchange retained.
    fresh.cars[0].integration.impact_load.insert(1, load);
    sim.restore(&fresh);
    sim.world.run_system_once(collide).unwrap();
    let reduced = sim.snapshot();
    let mut saved = 0;
    for (a, b) in full.cars.iter().zip(&reduced.cars) {
        assert_eq!(a.physics.scx, b.physics.scx);
        assert_eq!(a.physics.scy, b.physics.scy);
        assert_eq!(a.physics.scz, b.physics.scz);
        saved += a.physics.hitmag - b.physics.hitmag;
    }
    assert!(saved > 0);

    sim.restore(&fresh);
    sim.world.resource_mut::<FixedStep>().0 = timing.with_experimental_scaling(false);
    sim.world.run_system_once(collide).unwrap();
    let disabled = sim.snapshot();
    assert!(disabled.cars[0].integration.impact_load.is_empty());
    for (a, b) in full.cars.iter().zip(&disabled.cars) {
        assert_eq!(a.physics.hitmag, b.physics.hitmag);
    }
}

#[test]
fn impact_load_replays_and_clears_on_leaving_proximity() {
    let mut sim = fixture(
        13,
        impact_analysis::impact_step(120, CarImpact::ImpactWear),
        true,
    );
    sim.world.run_system_once(collide).unwrap();
    let saved = sim.snapshot();
    let mut empty = saved.clone();
    empty.cars[0].integration.impact_load.clear();
    assert_ne!(saved.digest(), empty.digest());
    let advance = |s: &mut Simulation| {
        for _ in 0..10 {
            s.world.run_system_once(drive).unwrap();
            s.world.run_system_once(collide).unwrap();
        }
        s.snapshot()
    };
    let expected = advance(&mut sim);
    sim.restore(&saved);
    assert_eq!(expected, advance(&mut sim));
    sim.restore(&saved);
    sim.world.get_mut::<VehicleBody>(sim.entities[1]).unwrap().z = 5000.;
    sim.world.run_system_once(collide).unwrap();
    assert!(sim.snapshot().cars[0].integration.impact_load.is_empty());
}
