//! Compare one full directed exchange per overlap with the Java transfer loop.
use super::impact_analysis::{encounters, impact_step, totals};
use super::*;
use crate::legacy_physics::collision_trace;

#[test]
fn single_impact_preserves_entry_then_rearms_after_clearance() {
    for hz in [21, 120, 240] {
        let mut sim = fixture(13, impact_step(hz, CarImpact::Single), true);
        let mut control = fixture(13, impact_step(hz, CarImpact::Original), true);
        let initial = sim.snapshot();
        sim.world.run_system_once(collide).unwrap();
        control.world.run_system_once(collide).unwrap();
        let entry = sim.snapshot();
        let mut expected = control.snapshot();
        assert_ne!(entry.digest(), expected.digest());
        expected.cars[0].integration.car_contacts = entry.cars[0].integration.car_contacts;
        assert_eq!(entry, expected);
        assert_eq!(totals(&sim), [5116, 6544]);
        let samples = collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
        assert!(!samples.is_empty());
        assert!(
            samples
                .iter()
                .all(|s| s.transfers == 0 && s.damage == [0; 2])
        );
        let held = sim.snapshot();
        sim.restore(&entry);
        sim.world.run_system_once(collide).unwrap();
        assert_eq!(sim.snapshot(), held);
        sim.world.get_mut::<VehicleBody>(sim.entities[1]).unwrap().z = 5000.0;
        sim.world.run_system_once(collide).unwrap();
        let mut separated = sim.snapshot();
        assert!(!separated.cars[0].integration.car_contacts.contains(1));
        for (car, start) in separated.cars.iter_mut().zip(&initial.cars) {
            car.body.z = start.body.z;
            car.physics.speed = start.physics.speed;
            car.physics.scz = start.physics.scz;
        }
        sim.restore(&separated);
        sim.world.run_system_once(collide).unwrap();
        assert!(totals(&sim)[1] > entry.cars[1].physics.hitmag);
    }
}

#[test]
fn holding_contact_keeps_lift_and_credit_even_when_dominance_reverses() {
    let mut sim = fixture(12, impact_step(120, CarImpact::Single), true);
    sim.world.run_system_once(collide).unwrap();
    let first = totals(&sim);
    let samples = collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
    assert!(
        samples
            .iter()
            .any(|s| s.lift > 0.0 && s.after[1][1] < s.before[1][1])
    );
    for (id, e) in sim.entities.iter().copied().enumerate() {
        let mut car = sim.world.get_mut::<VehiclePhysics>(e).unwrap();
        car.dominate[1 - id] = id == 1;
        car.scz = [if id == 1 { -150.0 } else { 0.0 }; 4];
    }
    sim.world.resource_mut::<Frame>().0 = 1;
    let reversed = collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
    assert!(reversed.iter().any(|s| s.ids == [1, 0]));
    assert!(reversed.iter().all(|s| s.transfers == 0));
    assert_eq!(totals(&sim), first);
    assert!(
        sim.snapshot()
            .cars
            .iter()
            .all(|car| car.progress.last_collision.unwrap().frame == 1)
    );
}

#[test]
fn sustained_contact_does_not_block_another_opponent() {
    let definition = RaceDefinition::new(
        Track {
            trackers: vec![],
            ..Track::default()
        },
        vec![attacker(13), attacker(0), attacker(0)],
        0,
    )
    .unwrap();
    let mut sim = Simulation::from_definition(&definition);
    sim.world.resource_mut::<FixedStep>().0 = impact_step(120, CarImpact::Single);
    for (index, e) in sim.entities.iter().copied().enumerate() {
        {
            let mut body = sim.world.get_mut::<VehicleBody>(e).unwrap();
            body.x = 0.0;
            body.z = [0.0, 100.0, 5000.0][index];
            body.xz = 0.0;
        }
        let mut car = sim.world.get_mut::<VehiclePhysics>(e).unwrap();
        car.speed = if index == 0 { 120.0 } else { -45.0 };
        car.scz = [car.speed; 4];
    }
    sim.world.run_system_once(collide).unwrap();
    sim.world.get_mut::<VehicleBody>(sim.entities[2]).unwrap().z = 100.0;
    let samples = collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
    assert!(samples.iter().any(|s| s.ids == [0, 1]));
    assert!(
        samples
            .iter()
            .filter(|s| s.ids == [0, 1])
            .all(|s| s.transfers == 0)
    );
    assert!(samples.iter().any(|s| s.ids == [0, 2] && s.damage[1] > 0));
}

fn distribution(hz: u32, policy: CarImpact) -> Vec<i32> {
    let mut damage = Vec::new();
    encounters(impact_step(hz, policy), |mut sim| {
        let mut combined = 0;
        for _ in 0..if hz == 0 { 21 } else { hz } {
            let before = totals(&sim);
            sim.world.run_system_once(collide).unwrap();
            let after = totals(&sim);
            combined += after[0] - before[0] + after[1] - before[1];
            sim.world.run_system_once(drive).unwrap();
        }
        damage.push(combined);
    });
    damage.sort_unstable();
    damage
}

#[test]
#[ignore = "1,920 controlled Dr Monstaa encounters per timing and response"]
fn report_single_impact_distribution() {
    for (hz, policy) in [
        (0, CarImpact::Original),
        (21, CarImpact::Original),
        (120, CarImpact::Original),
        (120, CarImpact::ApproachGuard),
        (21, CarImpact::Single),
        (60, CarImpact::Single),
        (120, CarImpact::Single),
        (240, CarImpact::Single),
    ] {
        let d = distribution(hz, policy);
        assert_eq!(d.len(), 1920);
        let percentile = |p: usize| d[(p * d.len()).div_ceil(100) - 1];
        println!(
            "DAMAGE {hz} {policy:?} zero={} median={} p90={} p95={} p99={} total={}",
            d.partition_point(|v| *v == 0),
            f64::from(d[959] + d[960]) / 2.0,
            percentile(90),
            percentile(95),
            percentile(99),
            d.iter().copied().map(i64::from).sum::<i64>()
        );
    }
}
