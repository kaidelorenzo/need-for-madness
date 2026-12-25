//! Branch after exactly the same first collision. Count occupied samples
//! separately from impulses and deformation over [0, 200 ms).
use super::*;
use crate::legacy_physics::contact_trace::{self, Horizontal};

#[derive(Default, Debug, PartialEq)]
struct Counts {
    occupied: u32,
    transferring: u32,
    damaging: u32,
    runs: u32,
    axes: u32,
    damage: i32,
}

fn channels(sim: &Simulation) -> [f32; 2] {
    [0, 1].map(|i| {
        sim.world
            .get::<VehiclePhysics>(sim.entities[i])
            .unwrap()
            .scz
            .iter()
            .sum::<f32>()
            / 4.
    })
}

fn phases(sim: &mut Simulation, hz: u32, tick: u32, detail: bool) {
    if !detail {
        sim.world.run_system_once(drive).unwrap();
        return;
    }
    let trace = contact_trace::capture(|| sim.world.run_system_once(drive).unwrap());
    for stage in ["entry", "free", "collision", "reconstructed"] {
        let wheels = trace
            .iter()
            .filter(|s| s.stage == stage)
            .map(|s| s.forward_velocity)
            .collect::<Vec<_>>();
        assert_eq!(wheels.len(), 2);
        let means = [0, 1].map(|i| wheels[i].iter().sum::<f32>() / 4.);
        println!(
            "DRIVE {hz} {tick} {stage} {:.3} {:.3} {wheels:.2?}",
            means[0], means[1]
        );
    }
}

fn replay(sim: &mut Simulation, hz: u32, impulse_hz: u32, detail: bool) -> Counts {
    assert!(hz.is_multiple_of(impulse_hz));
    run_passes(sim, hz, detail, |tick| tick.is_multiple_of(hz / impulse_hz))
}

fn run_passes(sim: &mut Simulation, hz: u32, detail: bool, allows: impl Fn(u32) -> bool) -> Counts {
    sim.world.resource_mut::<FixedStep>().0 = impact_step(hz, CarImpact::Original);
    let mut c = Counts {
        occupied: 1,
        runs: 1,
        ..Counts::default()
    };
    let mut last = true;
    for tick in 0..hz / 5 {
        if tick > 0 {
            // Diagnostic only. Continue contact detection and integrated lift
            // on every tick while varying opportunities for discrete shoves.
            sim.world.resource_mut::<FixedStep>().0.car_impact = if allows(tick) {
                CarImpact::Original
            } else {
                CarImpact::Sustained
            };
            let before = channels(sim);
            let pairs = collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
            let axes = pairs.iter().map(|s| s.transfers.count_ones()).sum::<u32>();
            let damage = pairs.iter().flat_map(|s| s.damage).sum::<i32>();
            let hit = !pairs.is_empty();
            c.occupied += u32::from(hit);
            c.runs += u32::from(hit && !last);
            c.transferring += u32::from(axes > 0);
            c.damaging += u32::from(damage > 0);
            c.damage += damage;
            c.axes += axes;
            last = hit;
            if detail {
                println!(
                    "PASS {hz} {tick} {:.2} {} {axes} {damage} {before:.2?} {:.2?}",
                    gap(sim),
                    pairs.len(),
                    channels(sim)
                );
                for s in &pairs {
                    println!(
                        "WHEEL {hz} {tick} {:?} {:?} {:.2} {:.2} {:.2?} {:.2?} {} {:?}",
                        s.ids,
                        s.wheels,
                        s.probe_distance,
                        s.envelope,
                        s.before,
                        s.after,
                        s.transfers,
                        s.damage
                    );
                }
            }
        }
        phases(sim, hz, tick, detail);
    }
    c
}

#[test]
#[ignore = "paired post-impact contact exposure and drive ablations"]
fn report_contact_ticks() {
    for hz in [30, 60, 90, 120, 180, 240] {
        let mut index = 0;
        encounters(impact_step(hz, CarImpact::Original), |mut sim| {
            let case = index;
            index += 1;
            if enter(&mut sim, hz).is_some() {
                let c = replay(&mut sim, hz, hz, false);
                println!(
                    "NATURAL {case} {hz} Original {} {} {} {} {} {}",
                    c.occupied, c.runs, c.transferring, c.damaging, c.axes, c.damage
                );
            }
        });
    }
    let mut id = 0;
    encounters(impact_step(120, CarImpact::Original), |mut sim| {
        let case = id;
        id += 1;
        if enter(&mut sim, 120).is_none() {
            return;
        }
        let entry = sim.snapshot();
        if case == 1122 {
            for skip in 1..24 {
                sim.restore(&entry);
                let c = run_passes(&mut sim, 120, false, |tick| tick != skip);
                println!("SKIP {skip} {c:?}");
            }
        }
        for impulse_hz in [30, 60, 120, 240] {
            sim.restore(&entry);
            let c = replay(&mut sim, 240, impulse_hz, false);
            println!(
                "FIXED {case} 240 {impulse_hz} {} {} {} {} {} {}",
                c.occupied, c.runs, c.transferring, c.damaging, c.axes, c.damage
            );
        }
        for hz in [30, 60, 90, 120, 180, 240] {
            for mode in [
                Horizontal::Original,
                Horizontal::NoClamp,
                Horizontal::Project,
                Horizontal::Rescale,
                Horizontal::NoGrip,
            ] {
                sim.restore(&entry);
                let c = mode.during(|| {
                    replay(
                        &mut sim,
                        hz,
                        hz,
                        case == 1122 && mode == Horizontal::Original,
                    )
                });
                println!(
                    "TICKS {case} {hz} {mode:?} {} {} {} {} {} {}",
                    c.occupied, c.runs, c.transferring, c.damaging, c.axes, c.damage
                );
            }
        }
    });
}

fn masheen_entry() -> Simulation {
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
    sim
}

#[test]
fn contact_samples_and_damaging_passes_are_distinct() {
    let mut sim = masheen_entry();
    let entry = sim.snapshot();
    let ordinary = replay(&mut sim, 120, 120, false);
    assert_eq!(
        ordinary,
        Counts {
            occupied: 19,
            runs: 3,
            transferring: 15,
            damaging: 12,
            axes: 48,
            damage: 61674
        }
    );
    sim.restore(&entry);
    let skip = run_passes(&mut sim, 120, false, |tick| tick != 13);
    assert_eq!((skip.occupied, skip.damaging, skip.damage), (19, 2, 3606));
    sim.restore(&entry);
    let without_grip = Horizontal::NoGrip.during(|| replay(&mut sim, 120, 120, false));
    assert_eq!((without_grip.occupied, without_grip.damaging), (18, 1));
    sim.restore(&entry);
    assert_eq!(ordinary, replay(&mut sim, 120, 120, false));
}

// Perturb only Masheen wheel 3 just before the marginal Z comparison.
// Both branches start with the same pose, mesh, RNG and previous impulses.
#[test]
fn masheen_momentum_boundary_at_tick_thirteen() {
    let mut sim = masheen_entry();
    for tick in 0..13 {
        if tick > 0 {
            sim.world.run_system_once(collide).unwrap();
        }
        sim.world.run_system_once(drive).unwrap();
    }
    let state = sim.snapshot();
    let specs = &crate::car::BUILTIN_SPECS;
    let target = state.cars[0].physics.scz[0];
    let cutoff = (target * specs[15].moment).abs() / specs[13].moment;
    let original = state.cars[1].physics.scz[3];
    assert!((original - cutoff).abs() < 1.);
    for v in [cutoff - 0.001, cutoff + 0.001, original] {
        sim.restore(&state);
        sim.world
            .get_mut::<VehiclePhysics>(sim.entities[1])
            .unwrap()
            .scz[3] = v;
        let mut damage = 0;
        let mut occupied = 0;
        for tick in 13..24 {
            let samples = collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
            if tick == 13 {
                let pair = samples
                    .iter()
                    .find(|s| s.ids == [1, 0] && s.wheels == [3, 0])
                    .unwrap();
                assert_eq!(pair.transfers & 2 != 0, v > cutoff);
                println!(
                    "BOUNDARY v={v:.6} cutoff={cutoff:.6} target={target:.6} after={:.3?} damage={:?}",
                    pair.after, pair.damage
                );
            }
            occupied += usize::from(!samples.is_empty());
            damage += samples.iter().flat_map(|s| s.damage).sum::<i32>();
            sim.world.run_system_once(drive).unwrap();
        }
        println!("REMAINDER v={v:.6} occupied={occupied} damage={damage}");
    }
}

#[test]
#[ignore = "isolate one drive clamp at a time in case 1122"]
fn report_clamp_forks() {
    let mut sim = masheen_entry();
    let entry = sim.snapshot();
    for tick in 0..23 {
        for mode in [
            Horizontal::Original,
            Horizontal::Project,
            Horizontal::Rescale,
            Horizontal::NoClamp,
        ] {
            sim.restore(&entry);
            let mut damage = 0;
            let mut axes = 0;
            let mut drive_means = [0.; 2];
            let mut next_gap = 0.;
            let mut next_damage = 0;
            for i in 0..24 {
                if i != 0 {
                    let pairs =
                        collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
                    let hit = pairs.iter().flat_map(|s| s.damage).sum::<i32>();
                    damage += hit;
                    axes += pairs.iter().map(|s| s.transfers.count_ones()).sum::<u32>();
                    if i == tick + 1 {
                        next_damage = hit;
                    }
                }
                if i == tick {
                    let trace = mode.during(|| {
                        contact_trace::capture(|| sim.world.run_system_once(drive).unwrap())
                    });
                    let mut free = trace.iter().filter(|s| s.stage == "free");
                    drive_means = std::array::from_fn(|_| {
                        free.next().unwrap().forward_velocity.iter().sum::<f32>() / 4.
                    });
                    if tick == 12 || tick == 13 {
                        for s in trace
                            .iter()
                            .filter(|s| matches!(s.stage, "free" | "collision"))
                        {
                            println!(
                                "LIMIT {tick} {mode:?} {} {:.3?}",
                                s.stage, s.forward_velocity
                            );
                        }
                    }
                    next_gap = gap(&sim);
                } else {
                    sim.world.run_system_once(drive).unwrap();
                }
            }
            println!(
                "CLAMP {tick} {mode:?} {drive_means:.2?} {next_gap:.2} {next_damage} {axes} {damage}"
            );
        }
    }
}

/// Replay drive from a clean snapshot each time, carrying only the wheel
/// channels immediately after the clamp. Grip, gravity and impacts cannot
/// contribute to the next input.
#[test]
fn repeated_clamps_of_the_same_post_hit_state() {
    let mut sim = masheen_entry();
    let base = sim.snapshot();
    let incoming = [-117., -117., -109.41, 733.21];
    for mode in [
        Horizontal::Original,
        Horizontal::Project,
        Horizontal::Rescale,
        Horizontal::Settle,
        Horizontal::KeepFirst,
    ] {
        let mut wheels = incoming;
        let mut means = Vec::new();
        for _ in 0..7 {
            sim.restore(&base);
            sim.world
                .get_mut::<VehiclePhysics>(sim.entities[1])
                .unwrap()
                .scz = wheels;
            let trace = mode
                .during(|| contact_trace::capture(|| sim.world.run_system_once(drive).unwrap()));
            wheels = trace
                .iter()
                .filter(|s| s.stage == "free")
                .nth(1)
                .unwrap()
                .forward_velocity;
            means.push(wheels.iter().sum::<f32>() / 4.);
        }
        let expected = match mode {
            Horizontal::Original => [-3., -28., -34.25, -35.75, -36., -36.25, -36.25],
            Horizontal::Project | Horizontal::Rescale => [97.45; 7],
            Horizontal::Settle => [-36.25; 7],
            Horizontal::KeepFirst => [-3.; 7],
            _ => unreachable!(),
        };
        println!("CLAMP_ONLY {mode:?} {means:.3?}");
        assert!(
            means
                .iter()
                .zip(expected)
                .all(|(a, b)| (a - b).abs() < 0.001)
        );
    }
}
