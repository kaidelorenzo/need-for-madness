use super::*;
use crate::legacy_physics::{contact_trace::Horizontal, follow_up::Rule};

#[test]
#[ignore = "compare repeated impulse rules with the same mean-preserving clamp"]
fn report_follow_up_rates() {
    for rule in [Rule::Duration, Rule::Closing, Rule::NewPair] {
        compare_rates(
            Horizontal::Project,
            CarImpact::Follow(rule),
            &format!("{rule:?}"),
        );
    }
}

const POLICIES: [CarImpact; 6] = [
    CarImpact::Original,
    CarImpact::Follow(Rule::Duration),
    CarImpact::Follow(Rule::Closing),
    CarImpact::Follow(Rule::NewPair),
    CarImpact::Follow(Rule::AxisDuration),
    CarImpact::Follow(Rule::AxisClosing),
];

#[test]
#[ignore = "separate initial collision, uninterrupted transfers and returns after a gap"]
fn report_follow_up_damage() {
    for hz in [60, 120, 240] {
        let mut baseline = Vec::new();
        for policy in POLICIES
            .into_iter()
            .chain(DEFORMATION.map(CarImpact::Deform))
        {
            let mut entries = Vec::new();
            let mut contributions = [0_i64; 3];
            let mut held_hits = 0;
            let mut held_transfers = 0;
            Horizontal::Project.during(|| {
                encounters(impact_step(hz, policy), |mut sim| {
                    let mut first = None;
                    let mut held = false;
                    for tick in 0..hz {
                        let samples = collision_trace::capture(|| {
                            sim.world.run_system_once(collide).unwrap();
                        });
                        if !samples.is_empty() {
                            let damage = samples.iter().flat_map(|p| p.damage).sum::<i32>();
                            let index = if first.is_none() {
                                first = Some((tick, damage));
                                0
                            } else if held {
                                held_hits += usize::from(damage > 0);
                                held_transfers += samples
                                    .iter()
                                    .map(|s| s.transfers.count_ones())
                                    .sum::<u32>();
                                1
                            } else {
                                2
                            };
                            contributions[index] += i64::from(damage);
                        }
                        held = !samples.is_empty();
                        sim.world.run_system_once(drive).unwrap();
                    }
                    entries.push(first);
                });
            });
            if baseline.is_empty() {
                baseline = entries.clone();
            }
            assert_eq!(entries, baseline);
            println!("PARTS {hz} {policy:?} {contributions:?} {held_hits} {held_transfers}");
        }
    }
}

#[test]
#[ignore = "compare coasting and driving into a stationary car after the first shove"]
fn report_follow_up_push() {
    let def = push_definition();
    Horizontal::Project.during(|| {
        for hz in [21, 60, 120, 240] {
            for policy in POLICIES
                .into_iter()
                .chain(DEFORMATION.map(CarImpact::Deform))
            {
                for throttle in [false, true] {
                    let mut travel = Vec::new();
                    let mut occupied = 0;
                    let mut damage = 0;
                    visit_pushes(&def, hz, policy, throttle, |_, counts, distance| {
                        occupied += counts.occupied;
                        damage += counts.damage;
                        travel.push(distance);
                    });
                    travel.sort_by(f32::total_cmp);
                    println!(
                        "PUSH {hz} {policy:?} {throttle} {:.2} {:.2} {damage}",
                        travel[17].midpoint(travel[18]),
                        occupied as f32 / (36. * hz as f32)
                    );
                }
            }
        }
    });
}

#[test]
#[ignore = "keep the first actual transfer on each wheel pair and axis at full strength"]
fn report_follow_up_axes() {
    for rule in [Rule::AxisDuration, Rule::AxisClosing] {
        compare_rates(
            Horizontal::Project,
            CarImpact::Follow(rule),
            &format!("{rule:?}"),
        );
    }
}

#[test]
fn follow_up_preserves_entry_replays_and_releases() {
    for policy in POLICIES
        .into_iter()
        .skip(1)
        .chain([Rule::Residual, Rule::Consecutive].map(CarImpact::Follow))
        .chain(DEFORMATION.map(CarImpact::Deform))
    {
        let mut sim = fixture(13, impact_step(120, policy), true);
        let mut control = fixture(13, impact_step(120, CarImpact::Original), true);
        sim.world.run_system_once(collide).unwrap();
        control.world.run_system_once(collide).unwrap();
        let entry = sim.snapshot();
        let mut plain = entry.clone();
        assert!(
            plain
                .cars
                .iter()
                .any(|car| !car.integration.outgoing.is_empty())
        );
        for car in &mut plain.cars {
            car.integration.outgoing.clear();
        }
        assert_eq!(plain, control.snapshot());
        let advance = |sim: &mut Simulation| {
            sim.world.run_system_once(drive).unwrap();
            sim.world.run_system_once(collide).unwrap();
        };
        advance(&mut sim);
        let expected = sim.snapshot();
        sim.restore(&entry);
        advance(&mut sim);
        assert_eq!(sim.snapshot(), expected);
        sim.world.get_mut::<VehicleBody>(sim.entities[1]).unwrap().z = 10_000.;
        sim.world.run_system_once(collide).unwrap();
        assert!(
            sim.snapshot()
                .cars
                .iter()
                .all(|car| car.integration.outgoing.is_empty())
        );
    }
}

const DEFORMATION: [Rule; 7] = [
    Rule::HalfRepeat,
    Rule::Peak,
    Rule::Duration,
    Rule::Closing,
    Rule::NewPair,
    Rule::AxisDuration,
    Rule::AxisClosing,
];

#[test]
#[ignore = "keep impulses intact and vary only mesh deformation after the damage threshold"]
fn report_deformation_rates() {
    for rule in DEFORMATION {
        compare_rates(
            Horizontal::Project,
            CarImpact::Deform(rule),
            &format!("Deform-{rule:?}"),
        );
    }
}

#[derive(PartialEq)]
struct Motion {
    pose: [f32; 6],
    wheels: [[f32; 4]; 3],
    speed: f32,
}

fn motion(sim: &Simulation) -> [Motion; 2] {
    [0, 1].map(|slot| {
        let id = sim.entities[slot];
        let body = sim.world.get::<VehicleBody>(id).unwrap();
        let physics = sim.world.get::<VehiclePhysics>(id).unwrap();
        Motion {
            pose: [body.x, body.y, body.z, body.xz, body.xy, body.zy],
            wheels: [physics.scx, physics.scy, physics.scz],
            speed: physics.speed,
        }
    })
}

#[test]
#[ignore = "pair every tick of motion and the simulation random stream against the unmodified clamp"]
fn report_deformation_paths() {
    let hz = 120;
    let mut counts = [[0; 5]; DEFORMATION.len()];
    Horizontal::Project.during(|| {
        encounters(impact_step(hz, CarImpact::Original), |mut sim| {
            let launch = sim.snapshot();
            let mut baseline = Vec::new();
            for _ in 0..hz {
                sim.world.run_system_once(collide).unwrap();
                let shove = motion(&sim);
                let drive_random = sim.world.resource::<SimulationRandom>().0.clone();
                sim.world.run_system_once(drive).unwrap();
                baseline.push((
                    shove,
                    drive_random,
                    motion(&sim),
                    sim.world.resource::<SimulationRandom>().0.clone(),
                ));
            }
            for (rule, changed) in DEFORMATION.into_iter().zip(&mut counts) {
                sim.restore(&launch);
                sim.world.resource_mut::<FixedStep>().0 = impact_step(hz, CarImpact::Deform(rule));
                let mut difference = [false; 5];
                for (shove, _, path, random) in &baseline {
                    sim.world.run_system_once(collide).unwrap();
                    difference[0] |= motion(&sim) != *shove;
                    sim.world.run_system_once(drive).unwrap();
                    let actual = motion(&sim);
                    difference[1] |= actual != *path;
                    difference[2] |= sim.world.resource::<SimulationRandom>().0 != *random;
                    difference[3] |= actual
                        .iter()
                        .zip(path)
                        .any(|(a, b)| a.pose.map(f32::to_bits) != b.pose.map(f32::to_bits));
                }
                // Replay only divergent starts, imposing the control's random
                // stream at the drive boundary while retaining the changed mesh.
                if difference[1] {
                    sim.restore(&launch);
                    sim.world.resource_mut::<FixedStep>().0 =
                        impact_step(hz, CarImpact::Deform(rule));
                    for (_, drive_random, path, _) in &baseline {
                        sim.world.run_system_once(collide).unwrap();
                        sim.world
                            .resource_mut::<SimulationRandom>()
                            .0
                            .clone_from(drive_random);
                        sim.world.run_system_once(drive).unwrap();
                        difference[4] |= motion(&sim) != *path;
                    }
                }
                for (sum, flag) in changed.iter_mut().zip(difference) {
                    *sum += usize::from(flag);
                }
            }
        });
    });
    for (rule, count) in DEFORMATION.into_iter().zip(counts) {
        println!("PATH {rule:?} {count:?}");
    }
}

#[test]
#[ignore = "compare one-second destructions and paired damage with the clamp alone"]
fn report_deformation_losses() {
    Horizontal::Project.during(|| {
        for hz in [60, 120, 240] {
            let mut base = Vec::new();
            for policy in [
                CarImpact::Original,
                CarImpact::Deform(Rule::AxisClosing),
                CarImpact::Deform(Rule::Peak),
            ] {
                let mut losses = 0;
                let mut unchanged = 0;
                let mut id = 0;
                encounters(impact_step(hz, policy), |mut sim| {
                    for _ in 0..hz {
                        sim.world.run_system_once(collide).unwrap();
                        sim.world.run_system_once(drive).unwrap();
                    }
                    losses += sim
                        .entities
                        .iter()
                        .filter(|&&e| sim.world.get::<VehiclePhysics>(e).unwrap().is_destroyed())
                        .count();
                    if policy == CarImpact::Original {
                        base.push(totals(&sim));
                    }
                    unchanged += usize::from(base[id] == totals(&sim));
                    id += 1;
                });
                println!("LOSSES {hz} {policy:?} {losses} {unchanged}");
            }
        }
    });
}

#[test]
fn damage_only_retains_each_shove_from_identical_incoming_states() {
    let def = RaceDefinition::new(
        Track {
            trackers: vec![],
            ..Track::default()
        },
        vec![attacker(15), attacker(13)],
        0,
    )
    .unwrap();
    Horizontal::Project.during(|| {
        for rule in DEFORMATION {
            let mut sim = impact_analysis::launch(
                &def,
                160.,
                -120.,
                0.,
                980.,
                impact_step(180, CarImpact::Deform(rule)),
            );
            let mut reduced = false;
            for _ in 0..90 {
                // Branch just before collision. Let only the experimental
                // branch advance, including its own geometry and random stream.
                let state = sim.snapshot();
                sim.world.resource_mut::<FixedStep>().0.car_impact = CarImpact::Original;
                sim.world.run_system_once(collide).unwrap();
                let full = totals(&sim);
                let shove = motion(&sim);
                sim.restore(&state);
                sim.world.resource_mut::<FixedStep>().0.car_impact = CarImpact::Deform(rule);
                sim.world.run_system_once(collide).unwrap();
                assert!(motion(&sim) == shove, "{rule:?} changed the shove");
                reduced |= totals(&sim).iter().sum::<i32>() < full.iter().sum::<i32>();
                sim.world.run_system_once(drive).unwrap();
            }
            assert!(reduced, "{rule:?} never reduced damage in case 1122");
        }
    });
}

fn push_definition() -> RaceDefinition {
    RaceDefinition::new(
        Track {
            trackers: vec![],
            ..Track::default()
        },
        vec![attacker(15), attacker(0)],
        0,
    )
    .unwrap()
}

#[derive(Default)]
struct PushCounts {
    occupied: u32,
    bouts: u32,
    shoves: u32,
    transfers: u32,
    damaging: u32,
    damage: i32,
    first_damage: i32,
    early_shoves: u32,
    early_damage: i32,
}

fn visit_pushes(
    def: &RaceDefinition,
    hz: u32,
    policy: CarImpact,
    throttle: bool,
    mut visit: impl FnMut(f32, PushCounts, f32),
) {
    // Count queries in [0, 2 s) from first overlap. Source uses 42 queries.
    let ticks = if hz == 0 { 42 } else { 2 * hz };
    let early = if hz == 0 { 5 } else { hz.div_ceil(5) };
    for speed in [15., 30., 45.] {
        for offset in [-60., 0., 60.] {
            for gap in [480., 500., 520., 540.] {
                let mut sim =
                    impact_analysis::launch(def, speed, 0., offset, gap, impact_step(hz, policy));
                let mut start = None;
                let mut held = false;
                let mut counts = PushCounts::default();
                for tick in 0..2 * ticks {
                    if start.is_some_and(|t| tick >= t + ticks) {
                        break;
                    }
                    let pairs = collision_trace::capture(|| {
                        sim.world.run_system_once(collide).unwrap();
                    });
                    if !pairs.is_empty() {
                        let elapsed = tick - *start.get_or_insert(tick);
                        let transfers = pairs.iter().map(|s| s.transfers.count_ones()).sum::<u32>();
                        let damage = pairs.iter().flat_map(|s| s.damage).sum::<i32>();
                        counts.occupied += 1;
                        counts.bouts += u32::from(!held);
                        counts.shoves += u32::from(transfers > 0);
                        counts.transfers += transfers;
                        counts.damaging += u32::from(damage > 0);
                        counts.damage += damage;
                        if elapsed == 0 {
                            counts.first_damage = damage;
                        }
                        if elapsed < early {
                            counts.early_shoves += u32::from(transfers > 0);
                            counts.early_damage += damage;
                        }
                        if throttle {
                            sim.world.resource_mut::<Controls>().0[0] =
                                Input::from_bits(Input::UP).unwrap();
                        }
                    }
                    held = !pairs.is_empty();
                    sim.world.run_system_once(drive).unwrap();
                }
                assert!(start.is_some_and(|t| t <= ticks));
                let distance =
                    (sim.world.get::<VehicleBody>(sim.entities[1]).unwrap().z - gap) / 100.;
                visit(speed, counts, distance);
            }
        }
    }
}

#[test]
#[ignore = "count slow bump and sustained pushing events over the same elapsed time"]
fn report_slow_contacts() {
    let def = push_definition();
    for hz in [0, 21, 30, 60, 90, 120, 144, 180, 240] {
        for (label, clamp, policy) in [
            ("base", Horizontal::Original, CarImpact::Original),
            ("clamp", Horizontal::Project, CarImpact::Original),
            (
                "half",
                Horizontal::Project,
                CarImpact::Deform(Rule::HalfRepeat),
            ),
            (
                "damage",
                Horizontal::Project,
                CarImpact::Deform(Rule::AxisClosing),
            ),
        ] {
            if hz == 0 && label != "base" {
                continue;
            }
            for throttle in [false, true] {
                clamp.during(|| {
                    visit_pushes(&def, hz, policy, throttle, |speed, c, distance| {
                        println!(
                            "SLOW {label} {hz} {throttle} {speed} {} {} {} {} {} {} {} {} {} {distance}",
                            c.occupied, c.bouts, c.shoves, c.transfers, c.damaging, c.damage,
                            c.first_damage, c.early_shoves, c.early_damage
                        );
                    });
                });
            }
        }
    }
}

#[test]
#[ignore = "check the slow-contact compromise against the full combat grid"]
fn report_half_repeat() {
    compare_rates(
        Horizontal::Project,
        CarImpact::Deform(Rule::HalfRepeat),
        "HalfRepeat",
    );
}

#[path = "tuning.rs"]
mod tuning;

#[test]
#[ignore = "compare directional timestep conversions against the unchanged response"]
fn report_directional_rates() {
    use collision_trace::Envelope;
    let reference = super::envelopes::glancing(0, CarImpact::Original);
    std::thread::scope(|scope| {
        for (name, rule) in [
            ("regular", CarImpact::Original),
            ("opening_travel", CarImpact::Study(Envelope::OpeningTravel)),
            ("radial", CarImpact::Study(Envelope::RadialTravel)),
            ("closing", CarImpact::Study(Envelope::Closing)),
        ] {
            let source = &reference;
            scope.spawn(move || {
                let def = push_definition();
                for hz in [21, 60, 120, 240] {
                    let hits = super::envelopes::glancing(hz, rule);
                    if rule == CarImpact::Study(Envelope::RadialTravel) {
                        assert_eq!(hits, super::envelopes::glancing(hz, CarImpact::Original));
                    }
                    let missed = hits.iter().zip(source).filter(|(a, b)| !**a && **b).count();
                    let extra = hits.iter().zip(source).filter(|(a, b)| **a && !**b).count();
                    for throttle in [false, true] {
                        let mut total = 0;
                        let mut shoves = 0;
                        visit_pushes(&def, hz, rule, throttle, |speed, c, _| {
                            if speed < 20. {
                                total += c.damage;
                                shoves += c.shoves;
                            }
                        });
                        println!(
                            "DIRECTION {name} {hz} {missed} {extra} {throttle} {total} {shoves}"
                        );
                    }
                }
                compare_rates(Horizontal::Original, rule, name);
            });
        }
    });
}

#[path = "sustained.rs"]
mod sustained;

#[test]
#[ignore = "test directed-pass impulse inputs in low-speed pushing"]
fn report_feedback_push() {
    let def = push_definition();
    for (label, mode) in [
        ("live", CarImpact::Original),
        (
            "force",
            CarImpact::ReadEntry {
                gate: false,
                impulse: true,
            },
        ),
    ] {
        for hz in [21, 60, 120, 240] {
            for throttle in [false, true] {
                visit_pushes(&def, hz, mode, throttle, |speed, c, travel| {
                    println!(
                        "FPUSH {label} {hz} {throttle} {speed} {} {} {travel}",
                        c.shoves, c.damage
                    );
                });
            }
        }
    }
}
