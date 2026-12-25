//! Inspect individual exchanges, keeping drive damage separate from car impacts.
use super::*;
use crate::legacy_physics::collision_trace;

pub(super) fn impact_step(hz: u32, policy: CarImpact) -> Step {
    let mut timing = if hz == 0 {
        Step::SOURCE
    } else {
        Step::at(hz)
            .with_experimental_scaling(true)
            .with_java_bug_fixes(true)
            .with_contact_history(true)
            .with_scheduled_roughness(true)
    };
    timing.car_impact = policy;
    timing
}

fn encounter(slot: usize, speed: f32, target: f32, offset: f32, timing: Step) -> Simulation {
    let definition = RaceDefinition::new(
        Track {
            trackers: vec![],
            ..Track::default()
        },
        vec![attacker(15), attacker(slot)],
        0,
    )
    .unwrap();
    launch(&definition, speed, target, offset, 900.0, timing)
}

pub(super) fn launch(
    definition: &RaceDefinition,
    speed: f32,
    target: f32,
    offset: f32,
    gap: f32,
    timing: Step,
) -> Simulation {
    let mut sim = Simulation::from_definition(definition);
    sim.world.resource_mut::<FixedStep>().0 = timing;
    for (id, e) in sim.entities.iter().copied().enumerate() {
        {
            let mut body = sim.world.get_mut::<VehicleBody>(e).unwrap();
            body.x = [0.0, offset][id];
            body.z = [0.0, gap][id];
            body.y = 250.0 - body.geometry.grat as f32;
            body.xz = 0.0;
        }
        let mut p = sim.world.get_mut::<VehiclePhysics>(e).unwrap();
        p.power = 98.0;
        p.speed = [speed, target][id];
        p.scz = [p.speed; 4];
    }
    sim
}

pub(super) fn totals(sim: &Simulation) -> [i32; 2] {
    std::array::from_fn(|id| {
        sim.world
            .get::<VehiclePhysics>(sim.entities[id])
            .unwrap()
            .hitmag
    })
}

#[test]
#[ignore = "per-wheel damage attribution for Dr Monstaa offset impacts"]
fn report_monstaa_impacts() {
    for (name, slot, speed, target, offset) in [
        ("radical", 14, 120.0, -120.0, 140.0),
        ("tornado", 0, 200.0, -45.0, 210.0),
        ("eight", 12, 120.0, -45.0, 210.0),
        ("wide", 12, 120.0, -45.0, 280.0),
    ] {
        for (mode, hz, policy) in [
            ("source", 0, CarImpact::Original),
            ("low", 21, CarImpact::Original),
            ("fine", 120, CarImpact::Original),
            ("guard", 120, CarImpact::ApproachGuard),
            ("single", 120, CarImpact::Single),
        ] {
            let timing = impact_step(hz, policy);
            let mut sim = encounter(slot, speed, target, offset, timing);
            let mut impacts = [0; 2];
            let mut movement = [0; 2];
            let mut first = None;
            for tick in 0..if hz == 0 { 21 } else { hz } {
                let before = totals(&sim);
                let samples =
                    collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
                if !samples.is_empty() && first.is_none() {
                    first = Some(tick);
                }
                let after = totals(&sim);
                let mut added = [0; 2];
                let gap = sim.world.get::<VehicleBody>(sim.entities[1]).unwrap().z
                    - sim.world.get::<VehicleBody>(sim.entities[0]).unwrap().z;
                for s in samples {
                    for (id, amount) in s.ids.into_iter().zip(s.damage) {
                        added[id] += amount;
                    }
                    if s.transfers != 0 || s.damage != [0; 2] {
                        println!(
                            "PAIR {name} {mode} {tick} gap={gap:.1} a={} w={}{} d={:.1}/{:.1} center={:.0} pair={:.0} axes={} z={:.1},{:.1}->{:.1},{:.1} x={:.1},{:.1} damage={:?} x_damage={:?}",
                            s.ids[0],
                            s.wheels[0],
                            s.wheels[1],
                            s.probe_distance,
                            s.envelope,
                            s.center_separation,
                            s.pair_separation,
                            s.transfers,
                            s.before[0][2],
                            s.before[1][2],
                            s.after[0][2],
                            s.after[1][2],
                            s.before[0][0],
                            s.before[1][0],
                            s.damage,
                            s.x_damage
                        );
                    }
                }
                sim.world.run_system_once(drive).unwrap();
                let moved = totals(&sim);
                for id in 0..2 {
                    assert_eq!(added[id], after[id] - before[id]);
                    impacts[id] += added[id];
                    movement[id] += moved[id] - after[id];
                }
            }
            assert!(first.is_some_and(|tick| tick > 0));
            println!("TOTAL {name} {mode} {impacts:?} drive={movement:?}");
        }
    }
}

/// Swap only the amount of motion before the next query. Restore after
/// each query so that no sampled exchange feeds back into the other branches.
#[test]
#[ignore = "distinguish entry geometry from elapsed movement after the first hit"]
fn report_radical_recontact() {
    for hz in [21, 120] {
        let mut sim = encounter(
            14,
            120.0,
            -120.0,
            140.0,
            impact_step(hz, CarImpact::Original),
        );
        for _ in 0..hz {
            sim.world.run_system_once(collide).unwrap();
            if totals(&sim)[0] > 0 {
                break;
            }
            sim.world.run_system_once(drive).unwrap();
        }
        let start = sim.snapshot();
        assert!(totals(&sim)[0] > 0);
        for (rate, steps) in [
            (120, 0),
            (120, 1),
            (120, 2),
            (120, 3),
            (120, 4),
            (120, 5),
            (120, 6),
            (21, 1),
        ] {
            sim.restore(&start);
            sim.world.resource_mut::<FixedStep>().0 = impact_step(rate, CarImpact::Original);
            for _ in 0..steps {
                sim.world.run_system_once(drive).unwrap();
            }
            let state = sim.snapshot();
            let samples = collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
            let pair = samples.iter().find(|s| s.wheels == [0, 2]);
            println!(
                "FORK entry={hz} rate={rate} steps={steps} z={:?}/{:?} pair={:?} total={}",
                state.cars[0].physics.scz,
                state.cars[1].physics.scz,
                pair.map(|s| (s.probe_distance, s.envelope, s.pair_separation, s.damage[0])),
                totals(&sim)[0] - state.cars[0].physics.hitmag
            );
        }
    }
}

pub(super) fn encounters(timing: Step, mut visit: impl FnMut(Simulation)) {
    for (a, b) in [(15, 0), (0, 15), (15, 12), (15, 13), (15, 14), (15, 15)] {
        let def = RaceDefinition::new(
            Track {
                trackers: vec![],
                ..Track::default()
            },
            vec![attacker(a), attacker(b)],
            0,
        )
        .unwrap();
        for speed in [80.0, 120.0, 160.0, 200.0] {
            for target in [-120.0, -45.0, 0.0, 45.0] {
                for x in [0.0, 70.0, 140.0, 210.0, 280.0] {
                    for gap in [900.0, 940.0, 980.0, 1020.0] {
                        visit(launch(&def, speed, target, x, gap, timing));
                    }
                }
            }
        }
    }
}

#[path = "impact_rates.rs"]
mod rates;

#[path = "progression.rs"]
mod progression;

#[path = "reentry.rs"]
mod reentry;
