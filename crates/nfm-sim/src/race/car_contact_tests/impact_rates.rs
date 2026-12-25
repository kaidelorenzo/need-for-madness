//! Compare natural entries with branches from the same post-impact state.
use super::*;

fn gap(sim: &Simulation) -> f32 {
    let [a, b] = [0, 1].map(|id| sim.world.get::<VehicleBody>(sim.entities[id]).unwrap());
    b.z - a.z
}

fn enter(sim: &mut Simulation, hz: u32) -> Option<(u32, i32)> {
    for tick in 0..hz {
        let before = totals(sim);
        let samples = collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
        if !samples.is_empty() {
            let after = totals(sim);
            return Some((tick, after[0] - before[0] + after[1] - before[1]));
        }
        sim.world.run_system_once(drive).unwrap();
    }
    None
}

// Start immediately after the first collision pass. Include 200 ms of motion,
// excluding the collision query at the right endpoint.
fn follow(sim: &mut Simulation, hz: u32, contacts: bool) -> (i32, u32, f32) {
    let mut damage = 0;
    let mut transfers = 0;
    let mut start = 0.0;
    for tick in 0..hz / 5 {
        if tick == hz / 10 {
            start = gap(sim);
        }
        if contacts && tick > 0 {
            let samples = collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
            for sample in samples {
                damage += sample.damage.iter().sum::<i32>();
                transfers += sample.transfers.count_ones();
            }
        }
        sim.world.run_system_once(drive).unwrap();
    }
    (damage, transfers, (gap(sim) - start) / 10.0)
}

#[test]
#[ignore = "paired 200 ms damage and rebound from natural and identical entries"]
fn report_impact_rates() {
    for hz in [30, 60, 120, 240] {
        let mut index = 0;
        encounters(impact_step(hz, CarImpact::Original), |mut sim| {
            let id = index;
            index += 1;
            let Some((tick, first)) = enter(&mut sim, hz) else {
                return;
            };
            let z = gap(&sim);
            let entry = sim.snapshot();
            let (damage, transfers, speed) = follow(&mut sim, hz, true);
            println!("RATE {id} {hz} {tick} {z} {first} {damage} {transfers} {speed}");
            if hz == 120 {
                for rate in [30, 60, 120, 240] {
                    sim.restore(&entry);
                    sim.world.resource_mut::<FixedStep>().0 =
                        impact_step(rate, CarImpact::Original);
                    let (d, n, v) = follow(&mut sim, rate, true);
                    if rate == hz {
                        assert_eq!((d, n, v.to_bits()), (damage, transfers, speed.to_bits()));
                    }
                    sim.restore(&entry);
                    let (_, _, coast) = follow(&mut sim, rate, false);
                    println!("POST {id} {rate} {d} {n} {v} {coast}");
                }
            }
        });
    }
}

#[test]
#[ignore = "attribute case 1122 follow-up damage to changes in relative velocity"]
fn report_masheen_feedback() {
    let def = RaceDefinition::new(
        Track {
            trackers: vec![],
            ..Track::default()
        },
        vec![attacker(15), attacker(13)],
        0,
    )
    .unwrap();
    let mut sim = launch(
        &def,
        160.,
        -120.,
        0.,
        980.,
        impact_step(120, CarImpact::Original),
    );
    assert_eq!(enter(&mut sim, 120), Some((10, 6238)));
    let entry = sim.snapshot();
    for hz in [30_u32, 60, 90, 120, 144, 180, 240] {
        sim.restore(&entry);
        sim.world.resource_mut::<FixedStep>().0 = impact_step(hz, CarImpact::Original);
        let mut damage = [0; 3];
        let mut count = [0; 3];
        let mut lateral = 0;
        let mut repeated = 0;
        let mut held = std::collections::HashSet::new();
        for _ in 1..hz.div_ceil(5) {
            sim.world.run_system_once(drive).unwrap();
            let mut next = std::collections::HashSet::new();
            for s in collision_trace::capture(|| sim.world.run_system_once(collide).unwrap()) {
                let [a, b] = s
                    .ids
                    .map(|id| sim.world.get::<VehicleBody>(sim.entities[id]).unwrap());
                next.insert((s.ids, s.wheels));
                let total = s.damage.iter().sum::<i32>();
                // Only consecutive follow-up queries count. Entry itself is excluded.
                if held.contains(&(s.ids, s.wheels)) {
                    repeated += total;
                }
                let x_damage = s.x_damage.iter().sum::<i32>();
                lateral += x_damage;
                for (axis, bit, delta, hit) in [
                    (0, 1, b.x - a.x, x_damage),
                    (2, 2, b.z - a.z, total - x_damage),
                ] {
                    if s.transfers & bit == 0 {
                        continue;
                    }
                    // Each wheel contributes a quarter of its velocity change
                    // to translation before subsequent transfers and drive.
                    let [da, db] = [0, 1].map(|i| s.after[i][axis] - s.before[i][axis]);
                    let change = delta * (db - da);
                    let k = if change > 0.0 {
                        1
                    } else if change < 0.0 {
                        2
                    } else {
                        0
                    };
                    count[k] += 1;
                    damage[k] += hit;
                }
            }
            held = next;
        }
        println!(
            "MASHEEN {hz} neutral/outward/inward counts={count:?} damage={damage:?} lateral={lateral} repeated={repeated}"
        );
    }
}

#[path = "contact_ticks.rs"]
mod contact_ticks;

#[test]
#[ignore = "vary approach sampling while keeping the post-hit rate fixed"]
fn report_entry_depth() {
    use crate::legacy_physics::contact_trace::Horizontal;
    for hz in [30, 60, 120, 240] {
        let mut index = 0;
        encounters(impact_step(hz, CarImpact::Original), |mut sim| {
            let id = index;
            index += 1;
            for _ in 0..hz {
                let pairs =
                    collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
                if pairs.is_empty() {
                    sim.world.run_system_once(drive).unwrap();
                    continue;
                }
                let depth = pairs
                    .iter()
                    .map(|p| p.envelope - p.probe_distance)
                    .fold(0_f32, f32::max);
                let axes = pairs.iter().map(|p| p.transfers.count_ones()).sum::<u32>();
                let entry = sim.snapshot();
                for mode in [Horizontal::Original, Horizontal::Project] {
                    for rate in [120, hz] {
                        for contacts in [true, false] {
                            sim.restore(&entry);
                            sim.world.resource_mut::<FixedStep>().0 =
                                impact_step(rate, CarImpact::Original);
                            let (_, _, speed) = mode.during(|| follow(&mut sim, rate, contacts));
                            println!(
                                "DEPTH {id} {hz} {depth} {} {axes} {mode:?} {rate} {contacts} {speed}",
                                pairs.len()
                            );
                        }
                        if hz == 120 {
                            break;
                        }
                    }
                }
                break;
            }
        });
    }
}

#[path = "after_entry.rs"]
mod after_entry;

#[path = "feedback.rs"]
mod feedback;

#[test]
#[ignore = "compare Java proximity latches with actual wheel contact and transfers"]
fn report_caught_timing() {
    for hz in [0, 60, 120, 240] {
        let mut index = 0;
        encounters(impact_step(hz, CarImpact::Original), |mut sim| {
            let id = index;
            index += 1;
            let mut since = None;
            let mut overlap = None;
            let mut shove = None;
            let mut active = false;
            let mut runs = 0;
            let mut hit_in_range = false;
            let mut returns = 0;
            for tick in 0..if hz == 0 { 21 } else { hz } {
                let hits = collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
                let caught = sim
                    .world
                    .get::<VehiclePhysics>(sim.entities[0])
                    .unwrap()
                    .caught[1];
                if caught {
                    since.get_or_insert(tick);
                } else {
                    since = None;
                    hit_in_range = false;
                }
                let lead = since.map_or(u32::MAX, |start| tick - start);
                if !hits.is_empty() {
                    overlap.get_or_insert(lead);
                    if !active {
                        runs += 1;
                    }
                }
                if hits.iter().any(|h| h.transfers != 0) {
                    shove.get_or_insert(lead);
                    if !active && hit_in_range {
                        returns += 1;
                    }
                    hit_in_range = caught;
                }
                active = !hits.is_empty();
                sim.world.run_system_once(drive).unwrap();
            }
            println!(
                "CAUGHT {hz} {id} {} {} {runs} {returns}",
                overlap.unwrap_or(u32::MAX),
                shove.unwrap_or(u32::MAX)
            );
        });
    }
}
