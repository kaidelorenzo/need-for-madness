//! Counterfactual queries after one shared impact. All branches keep the
//! original clamp, momentum rule and damage. No cadence changes in gameplay.
use super::*;
use crate::legacy_physics::contact_trace::Horizontal;

fn sample(sim: &mut Simulation) -> [i32; 3] {
    let hits = collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
    let mut counts = [0; 3];
    for h in hits {
        counts[0] += 1;
        counts[1] += i32::try_from(h.transfers.count_ones()).unwrap();
        counts[2] += h.damage.iter().sum::<i32>();
    }
    counts
}

fn advance(sim: &mut Simulation, n: usize) {
    for _ in 0..n {
        sim.world.run_system_once(drive).unwrap();
    }
}

#[test]
#[ignore = "isolate horizontal travel from velocity and pose at the next query"]
fn report_after_entry_pose() {
    let mut index = 0;
    encounters(impact_step(120, CarImpact::Original), |mut sim| {
        let id = index;
        index += 1;
        if enter(&mut sim, 120).is_none() {
            return;
        }
        let entry = sim.snapshot();
        sim.world.resource_mut::<FixedStep>().0 = impact_step(240, CarImpact::Original);
        advance(&mut sim, 1);
        let early = sim.snapshot();
        advance(&mut sim, 3);
        let late = sim.snapshot();
        let distance = |state: &Snapshot| {
            let a = &state.cars[0].body;
            let b = &state.cars[1].body;
            (a.x - b.x).hypot(a.z - b.z)
        };
        println!("MOVE {id} {}", distance(&late) - distance(&early));
        sim.restore(&entry);
        Horizontal::NoGrip.during(|| advance(&mut sim, 4));
        let free = sim.snapshot();
        for (label, state, positions) in [
            ("early", &early, &early),
            ("travel", &early, &late),
            ("rest", &late, &early),
            ("late", &late, &late),
            ("no_grip", &free, &late),
        ] {
            sim.restore(state);
            place(&mut sim, positions);
            let [pairs, axes, damage] = sample(&mut sim);
            println!("NEXT {id} {label} {pairs} {axes} {damage}");
        }
    });
}

#[test]
#[ignore = "vary the first recheck and later shoves independently of drive frequency"]
fn report_after_entry_motion() {
    for approach in [60, 120, 240] {
        compare_motion(approach);
    }
}

fn compare_motion(approach: u32) {
    let mut index = 0;
    encounters(impact_step(approach, CarImpact::Original), |mut sim| {
        let id = index;
        index += 1;
        if enter(&mut sim, approach).is_none() {
            return;
        }
        let entry = sim.snapshot();
        for (label, hz, first, stride) in [
            ("coarse", 60, 1, 1),
            ("fine", 240, 1, 1),
            ("wait", 240, 4, 1),
            ("sparse", 240, 4, 4),
            ("drive", 240, 48, 1),
        ] {
            sim.restore(&entry);
            sim.world.resource_mut::<FixedStep>().0 = impact_step(hz, CarImpact::Original);
            let mut damage = 0;
            let mut transfers = 0;
            let mut start = 0.;
            let mut last = 0.;
            for tick in 0..hz / 5 {
                if tick == hz / 10 {
                    start = gap(&sim);
                }
                if tick == 3 * hz / 20 {
                    last = gap(&sim);
                }
                if tick > 0 && label != "drive" {
                    // Keep sustained overlap lift active between shove queries.
                    sim.world.resource_mut::<FixedStep>().0.car_impact =
                        if tick >= first && tick % stride == 0 {
                            CarImpact::Original
                        } else {
                            CarImpact::Sustained
                        };
                    let [_, axes, d] = sample(&mut sim);
                    damage += d;
                    transfers += axes;
                }
                advance(&mut sim, 1);
            }
            let speed = (gap(&sim) - start) / 10.;
            let rebound = (gap(&sim) - last) / 5.;
            println!("MOTION {approach} {id} {label} {transfers} {damage} {speed} {rebound}");
        }
    });
}

// Replay to just before contact, including dominance latches from earlier queries.
fn before_hit(sim: &mut Simulation, hz: u32) -> Option<Snapshot> {
    sim.world.resource_mut::<FixedStep>().0 = impact_step(hz, CarImpact::Original);
    let initial = sim.snapshot();
    let (tick, _) = enter(sim, hz)?;
    sim.restore(&initial);
    for _ in 0..tick {
        assert_eq!(sample(sim), [0; 3]);
        advance(sim, 1);
    }
    Some(sim.snapshot())
}

fn place(sim: &mut Simulation, positions: &Snapshot) {
    for (i, car) in positions.cars.iter().enumerate() {
        let mut body = sim.world.get_mut::<VehicleBody>(sim.entities[i]).unwrap();
        body.x = car.body.x;
        body.z = car.body.z;
    }
}

#[test]
#[ignore = "exchange only the entry detection positions, then restore the actual pose for drive"]
fn report_after_entry_geometry() {
    let mut index = 0;
    encounters(impact_step(240, CarImpact::Original), |mut sim| {
        let id = index;
        index += 1;
        let initial = sim.snapshot();
        let Some(coarse) = before_hit(&mut sim, 60) else {
            return;
        };
        sim.restore(&initial);
        let Some(fine) = before_hit(&mut sim, 240) else {
            return;
        };
        for (label, state, probe) in [
            ("fine", &fine, &fine),
            ("deep", &fine, &coarse),
            ("coarse", &coarse, &coarse),
            ("shallow", &coarse, &fine),
        ] {
            sim.restore(state);
            place(&mut sim, probe);
            let [pairs, axes, first] = sample(&mut sim);
            place(&mut sim, state);
            let mut damage = 0;
            let mut start = 0.;
            for tick in 0..48 {
                if tick == 36 {
                    start = gap(&sim);
                }
                if tick > 0 {
                    damage += sample(&mut sim)[2];
                }
                advance(&mut sim, 1);
            }
            let speed = (gap(&sim) - start) / 5.;
            println!("PROBE {id} {label} {pairs} {axes} {first} {damage} {speed}");
        }
    });
}

// A bit identifies one directed wheel pair and one horizontal axis. Only
// count axes that actually produced deformation damage on both queries.
fn damaging_axes(hits: &[collision_trace::Sample]) -> (u64, [i32; 64]) {
    let mut mask = 0;
    let mut damage = [0; 64];
    for h in hits {
        let [j, k] = h.wheels;
        let x = h.x_damage.iter().sum::<i32>();
        let z = h.damage.iter().sum::<i32>() - x;
        for (axis, amount) in [x, z].into_iter().enumerate() {
            if amount > 0 {
                let bit = 32 * h.ids[0] + 8 * j + 2 * k + axis;
                mask |= 1_u64 << bit;
                damage[bit] += amount;
            }
        }
    }
    (mask, damage)
}

#[test]
#[ignore = "requery each damaging pass before drive, then restore and observe the real next tick"]
fn report_immediate_repeats() {
    for hz in [0, 60, 120, 240] {
        let mut id = 0;
        encounters(impact_step(hz, CarImpact::Original), |mut sim| {
            let mut previous = 0_u64;
            let mut immediate = 0_u64;
            let mut counts = [0_i64; 8];
            let ticks = if hz == 0 { 21 } else { hz };
            for tick in 0..ticks {
                let hits = collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
                let (mask, damage) = damaging_axes(&hits);
                for (bit, d) in damage.into_iter().enumerate() {
                    if d == 0 {
                        continue;
                    }
                    counts[0] += 1;
                    counts[1] += i64::from(d);
                    if previous & (1 << bit) != 0 {
                        counts[2] += 1;
                        counts[3] += i64::from(d);
                        if immediate & (1 << bit) != 0 {
                            counts[4] += 1;
                            counts[5] += i64::from(d);
                        }
                    }
                }
                previous = mask;
                immediate = 0;
                if mask != 0 && tick + 1 < ticks {
                    let state = sim.snapshot();
                    let frozen =
                        collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
                    immediate = damaging_axes(&frozen).0 & mask;
                    counts[6] += i64::from(immediate.count_ones());
                    counts[7] += i64::from(mask.count_ones());
                    sim.restore(&state);
                }
                sim.world.run_system_once(drive).unwrap();
            }
            println!("RECHECK {hz} {id} {counts:?}");
            id += 1;
        });
    }
}

#[path = "renewal.rs"]
mod renewal;

// Measure center motion during the first drive after an actual horizontal
// transfer. A probe overlap alone need not have delivered any shove.
#[test]
#[ignore = "classify the next query by measured first-step center travel"]
fn report_first_shove_motion() {
    let distance = |sim: &Simulation| {
        let [a, b] = [0, 1].map(|i| sim.world.get::<VehicleBody>(sim.entities[i]).unwrap());
        (a.x - b.x).hypot(a.z - b.z)
    };
    for hz in [0, 60, 120, 240] {
        let mut index = 0;
        encounters(impact_step(hz, CarImpact::Original), |mut sim| {
            let id = index;
            index += 1;
            for _ in 0..if hz == 0 { 21 } else { hz } {
                let start = distance(&sim);
                let [_, axes, first] = sample(&mut sim);
                advance(&mut sim, 1);
                if axes > 0 {
                    let travel = distance(&sim) - start;
                    let [pairs, shoves, damage] = sample(&mut sim);
                    println!("SHOVE {hz} {id} {travel} {first} {pairs} {shoves} {damage}");
                    break;
                }
            }
        });
    }
}
