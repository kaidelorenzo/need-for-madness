//! Reproduce the two stage-one starts without changing damage or impulses.
use super::*;
use crate::legacy_physics::contact_trace;

fn start(hz: u32, heavy: bool) -> Simulation {
    let track = crate::race::test_content::original_stage(include_str!(
        "../../../../../assets/stages/1.txt"
    ));
    let mut slots = [15, 0, 12, 14, 13, 11, 1];
    if !heavy {
        slots.swap(0, 1);
    }
    let def = RaceDefinition::new(track, slots.map(attacker).to_vec(), 0)
        .unwrap()
        .with_tick_hz(hz)
        .unwrap()
        .with_bots(6)
        .unwrap();
    Simulation::from_definition(&def)
}

#[test]
#[ignore = "trace actual race contacts and wheel channels in schedule order"]
fn report_pileup() {
    for heavy in [true, false] {
        for hz in [120, 240] {
            for (label, mode) in [
                ("orig", Horizontal::Original),
                ("proj", Horizontal::Project),
            ] {
                let mut sim = start(hz, heavy);
                let mut timing = sim.motion_timing();
                timing.car_impact = CarImpact::Original;
                let throttle = Input::from_bits(Input::UP).unwrap();
                for tick in 0..hz * 4 {
                    let tag = format!("{heavy} {hz} {label} {tick}");
                    let mut hits = vec![];
                    let stages = mode.during(|| {
                        contact_trace::capture(|| {
                            hits = collision_trace::capture(|| {
                                sim.step_with_timing(&[throttle], timing);
                            });
                        })
                    });
                    if hits.is_empty() {
                        continue;
                    }
                    for h in hits {
                        let [a, b] = h.ids;
                        let [j, k] = h.wheels;
                        let [da, db] = h.damage;
                        println!(
                            "H {tag} {a} {b} {j} {k} {} {da} {db} {:.2} {:.2} {:.2} {:.2} {:?}",
                            h.transfers,
                            h.probe_distance,
                            h.envelope,
                            h.center_separation,
                            h.pair_separation,
                            [h.before, h.after]
                        );
                    }
                    for phase in ["entry", "free", "collision", "reconstructed"] {
                        for (id, s) in stages.iter().filter(|s| s.stage == phase).enumerate() {
                            println!(
                                "V {tag} {id} {phase} {:?} {:?} {:?}",
                                s.lateral_velocity, s.forward_velocity, s.origin
                            );
                        }
                    }
                }
            }
        }
    }
}

fn variants() -> [(&'static str, CarImpact); 9] {
    use collision_trace::Envelope;
    let repeated = super::super::super::policy;
    [
        ("java", CarImpact::Original),
        ("entry", CarImpact::Original),
        ("clear", repeated(true, false, false)),
        ("opening", repeated(false, false, true)),
        ("closing_radius", CarImpact::Study(Envelope::Closing)),
        ("travel", CarImpact::Study(Envelope::Travel)),
        ("opening_travel", CarImpact::Study(Envelope::OpeningTravel)),
        ("radial", CarImpact::Study(Envelope::RadialTravel)),
        ("both", repeated(true, false, true)),
    ]
}

fn branch(sim: &mut Simulation, label: &str, rule: CarImpact, mode: Horizontal) -> i32 {
    if label != "entry" {
        return query(sim, rule, mode);
    }
    let cars = sim
        .entities
        .iter()
        .map(|&id| {
            let physics = sim.world.get::<VehiclePhysics>(id).unwrap();
            [physics.scx, physics.scz]
        })
        .collect();
    collision_trace::with_entry_channels(cars, || query(sim, rule, mode))
}

fn query(sim: &mut Simulation, rule: CarImpact, mode: Horizontal) -> i32 {
    let mut timing = sim.motion_timing();
    timing.car_impact = rule;
    let throttle = Input::from_bits(Input::UP).unwrap();
    let hits =
        mode.during(|| collision_trace::capture(|| sim.step_with_timing(&[throttle], timing)));
    hits.iter().flat_map(|s| s.damage).sum()
}

#[test]
#[ignore = "branch from identical states before the two largest bursts"]
fn report_pileup_branches() {
    for (heavy, peak) in [(true, 286), (false, 328)] {
        let mut sim = start(240, heavy);
        for _ in 0..peak - 4 {
            query(&mut sim, CarImpact::Original, Horizontal::Project);
        }
        for tick in peak - 4..=peak + 2 {
            let before = sim.snapshot();
            for (label, rule) in variants() {
                sim.restore(&before);
                let damage = branch(&mut sim, label, rule, Horizontal::Project);
                println!("BRANCH {heavy} {tick} {label} {damage}");
            }
            sim.restore(&before);
            query(&mut sim, CarImpact::Original, Horizontal::Project);
        }
    }
}

#[test]
#[ignore = "compare whole four-second starts to the single-tick branches"]
fn report_pileup_starts() {
    for (clamp, mode) in [
        ("orig", Horizontal::Original),
        ("proj", Horizontal::Project),
    ] {
        for (label, rule) in variants() {
            for hz in [21, 60, 120, 240] {
                for heavy in [true, false] {
                    let mut sim = start(hz, heavy);
                    let damage: i32 = (0..4 * hz)
                        .map(|_| branch(&mut sim, label, rule, mode))
                        .sum();
                    let losses = sim
                        .snapshot()
                        .cars
                        .iter()
                        .filter(|c| c.progress.eliminated_at.is_some())
                        .count();
                    println!("START {clamp} {label} {hz} {heavy} {damage} {losses}");
                }
            }
        }
    }
}

// Hold the preceding controls fixed and restore the random stream. Only
// collision and drive advance. Compare both the first 1/120 s and 100 ms.
fn replay(sim: &mut Simulation, hz: u32, mode: Horizontal) -> [i32; 3] {
    sim.world.resource_mut::<FixedStep>().0 = impact_step(hz, CarImpact::Original);
    let mut sums = [0; 3];
    mode.during(|| {
        for sub in 0..hz / 10 {
            let hits = collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
            let damage: i32 = hits.iter().flat_map(|h| h.damage).sum();
            if sub == 0 {
                sums[0] = damage;
            }
            if sub < hz / 120 {
                sums[1] += damage;
            }
            sums[2] += damage;
            sim.world.run_system_once(drive).unwrap();
        }
    });
    sums
}

#[test]
fn pileup_impulse_is_independent_of_rate_before_drive() {
    for (heavy, peak) in [(true, 286), (false, 328)] {
        let mut sim = start(240, heavy);
        for _ in 0..peak - 1 {
            query(&mut sim, CarImpact::Original, Horizontal::Project);
        }
        let before = sim.snapshot();
        for (name, mode) in [
            ("orig", Horizontal::Original),
            ("proj", Horizontal::Project),
        ] {
            sim.restore(&before);
            let coarse = replay(&mut sim, 120, mode);
            sim.restore(&before);
            let fine = replay(&mut sim, 240, mode);
            assert!(coarse[0] > 0);
            assert_eq!(coarse[0], fine[0]);
            println!("WINDOW {heavy} {name} {coarse:?} {fine:?}");
        }
    }
}
