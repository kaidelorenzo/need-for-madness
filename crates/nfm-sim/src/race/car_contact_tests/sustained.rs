//! Distinguish a full entry impulse from sustained wheel loading.
use super::*;

const MODES: [(&str, CarImpact); 4] = [
    ("original", CarImpact::Original),
    ("axis", CarImpact::Follow(Rule::AxisDuration)),
    ("consecutive", CarImpact::Follow(Rule::Consecutive)),
    ("residual", CarImpact::Follow(Rule::Residual)),
];

#[test]
#[ignore = "check repeat force variants against the original clamp across the combat grid"]
fn report_sustained_grid() {
    std::thread::scope(|scope| {
        for (name, mode) in MODES {
            scope.spawn(move || compare_rates(Horizontal::Original, mode, name));
        }
    });
}

#[test]
#[ignore = "keep throttle and initial gap fixed for two seconds of slow pushing"]
fn report_sustained_push() {
    let def = push_definition();
    for (name, mode) in MODES {
        for hz in [0, 21, 60, 120, 240] {
            for throttle in [false, true] {
                let mut i = 0;
                visit_pushes(&def, hz, mode, throttle, |speed, c, travel| {
                    println!(
                        "LOAD {name} {hz} {throttle} {i} {speed} {} {} {} {travel}",
                        c.shoves, c.transfers, c.damage
                    );
                    i += 1;
                });
            }
        }
    }
}

// Use the game's moment times the change in mean wheel velocity. This is
// an authored momentum proxy. Drive and terrain corrections are excluded.
#[test]
#[ignore = "change post-entry frequency with the same incoming motion and damage"]
fn report_sustained_momentum() {
    let mut reference = std::collections::BTreeMap::new();
    for (name, mode) in MODES {
        let mut index = 0;
        encounters(impact_step(120, mode), |mut sim| {
            let id = index;
            index += 1;
            let masses = [0, 1].map(|i| sim.world.resource::<CarRoster>().0[i].spec().moment);
            for tick in 0..120 {
                let hits = collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
                if hits.is_empty() {
                    sim.world.run_system_once(drive).unwrap();
                    continue;
                }
                let entry = sim.snapshot();
                let signature = (
                    id,
                    tick,
                    totals(&sim),
                    entry
                        .cars
                        .iter()
                        .map(|c| (c.physics.scx, c.physics.scy, c.physics.scz))
                        .collect::<Vec<_>>(),
                );
                if mode == CarImpact::Original {
                    reference.insert(id, signature);
                } else {
                    assert_eq!(&reference[&id], &signature);
                }
                for hz in [60, 120, 240] {
                    sim.restore(&entry);
                    sim.world.resource_mut::<FixedStep>().0 = impact_step(hz, mode);
                    let mut gross = 0.;
                    let mut net = [0.; 2];
                    let mut wheels = [[0_f32; 4]; 2];
                    let mut by_pass = 0.;
                    let mut damage = 0;
                    let mut axes = 0;
                    for frame in 0..hz / 5 {
                        if frame > 0 {
                            let follow = collision_trace::capture(|| {
                                sim.world.run_system_once(collide).unwrap();
                            });
                            let mut pass = [[0_f32; 4]; 2];
                            for h in follow {
                                damage += h.damage.iter().sum::<i32>();
                                axes += h.transfers.count_ones();
                                for (side, car) in h.ids.into_iter().enumerate() {
                                    let dz =
                                        (h.after[side][2] - h.before[side][2]) * masses[car] / 4.;
                                    net[car] += dz;
                                    gross += dz.abs();
                                    wheels[car][h.wheels[side]] += dz;
                                    pass[car][h.wheels[side]] += dz;
                                }
                            }
                            by_pass += pass.into_iter().flatten().map(f32::abs).sum::<f32>();
                        }
                        sim.world.run_system_once(drive).unwrap();
                    }
                    let by_wheel = wheels.into_iter().flatten().map(f32::abs).sum::<f32>();
                    println!("CANCEL {name} {hz} {id} {by_pass} {by_wheel}");
                    println!(
                        "IMPULSE {name} {hz} {id} {axes} {damage} {gross} {} {}",
                        net[0], net[1]
                    );
                }
                break;
            }
        });
    }
}

use crate::legacy_physics::fractional::Method;
pub(super) const FRACTIONS: [(&str, CarImpact); 8] = [
    ("stock", CarImpact::Original),
    ("gain", CarImpact::Fractional(Method::Gain)),
    ("linear", CarImpact::Fractional(Method::Linear)),
    ("post", CarImpact::Fractional(Method::Post)),
    ("local", CarImpact::Fractional(Method::Local)),
    ("repeat_linear", CarImpact::Follow(Rule::Consecutive)),
    (
        "repeat_post",
        CarImpact::Follow(Rule::Fractional(Method::Post)),
    ),
    (
        "repeat_local",
        CarImpact::Follow(Rule::Fractional(Method::Local)),
    ),
];

#[test]
#[ignore = "compare fractional powers with linear impulses and full-strength entry controls"]
fn report_fractional_grid() {
    compare_methods(FRACTIONS);
}

pub(super) const ENCOUNTERS: [(&str, CarImpact); 5] = [
    ("stock", CarImpact::Original),
    ("enc_linear", CarImpact::Encounter(Method::Linear)),
    ("enc_post", CarImpact::Encounter(Method::Post)),
    ("enc_local", CarImpact::Encounter(Method::Local)),
    ("enc_gain", CarImpact::Encounter(Method::Gain)),
];

#[test]
#[ignore = "one full shove per proximity encounter with fractional follow-ups"]
fn report_encounter_grid() {
    compare_methods(ENCOUNTERS);
}

fn compare_methods<const N: usize>(modes: [(&'static str, CarImpact); N]) {
    std::thread::scope(|scope| {
        for (name, mode) in modes {
            scope.spawn(move || {
                let def = push_definition();
                for hz in [21, 60, 120, 240] {
                    visit_pushes(&def, hz, mode, true, |speed, c, z| {
                        println!(
                            "FPUSH {name} {hz} true {speed} {} {} {z}",
                            c.shoves, c.damage
                        );
                    });
                }
                compare_rates(Horizontal::Original, mode, name);
            });
        }
    });
}

#[test]
fn encounter_waits_for_a_shove_and_rearms_after_clearance() {
    for (_, mode) in ENCOUNTERS.into_iter().skip(1) {
        let mut sim = fixture(13, impact_step(120, mode), true);
        let initial = sim.snapshot();
        for &e in &sim.entities {
            sim.world.get_mut::<VehiclePhysics>(e).unwrap().scz = [0.; 4];
        }
        let overlap = collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
        assert!(!overlap.is_empty() && overlap.iter().all(|s| s.transfers == 0));
        let mut ready = sim.snapshot();
        assert!(ready.cars[0].physics.caught[1]);
        assert!(!ready.cars[0].integration.car_contacts.contains(1));
        for (car, start) in ready.cars.iter_mut().zip(&initial.cars) {
            car.physics.scz = start.physics.scz;
        }
        sim.restore(&ready);
        sim.world.run_system_once(collide).unwrap();
        let entry = sim.snapshot();
        assert!(entry.cars[0].integration.car_contacts.contains(1));
        let mut control = fixture(13, impact_step(120, CarImpact::Original), true);
        control.restore(&ready);
        control.world.run_system_once(collide).unwrap();
        let mut expected = control.snapshot();
        expected.cars[0].integration.car_contacts = entry.cars[0].integration.car_contacts;
        assert_eq!(entry, expected);
        sim.world.get_mut::<VehicleBody>(sim.entities[1]).unwrap().z = 5000.;
        sim.world.run_system_once(collide).unwrap();
        let cleared = sim.snapshot();
        assert!(!cleared.cars[0].physics.caught[1]);
        assert!(!cleared.cars[0].integration.car_contacts.contains(1));
    }
}

#[test]
fn encounter_replays_through_a_gap_in_wheel_contact() {
    let def = RaceDefinition::new(
        Track {
            trackers: vec![],
            ..Track::default()
        },
        vec![attacker(15), attacker(13)],
        0,
    )
    .unwrap();
    for method in [Method::Post, Method::Local] {
        let mut sim = impact_analysis::launch(
            &def,
            160.,
            -120.,
            0.,
            1020.,
            impact_step(120, CarImpact::Encounter(method)),
        );
        for _ in 0..11 {
            sim.world.run_system_once(collide).unwrap();
            sim.world.run_system_once(drive).unwrap();
        }
        let gap = collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
        assert!(gap.is_empty());
        let saved = sim.snapshot();
        assert!(
            saved.cars[0].physics.caught[1] && saved.cars[0].integration.car_contacts.contains(1)
        );
        let resume = |s: &mut Simulation| {
            for _ in 0..120 {
                s.world.run_system_once(drive).unwrap();
                let hits = collision_trace::capture(|| s.world.run_system_once(collide).unwrap());
                assert!(s.world.get::<VehiclePhysics>(s.entities[0]).unwrap().caught[1]);
                if hits.iter().any(|h| h.transfers != 0) {
                    return s.snapshot();
                }
            }
            panic!("no follow-up shove before the end of the test");
        };
        let expected = resume(&mut sim);
        sim.restore(&saved);
        assert_eq!(expected, resume(&mut sim));
        sim.restore(&saved);
        sim.world.resource_mut::<FixedStep>().0.car_impact = CarImpact::Fractional(method);
        assert_eq!(expected, resume(&mut sim));
    }
}

#[test]
#[ignore = "attribute contact damage before entry, while engaged and outside Java proximity"]
fn report_encounter_damage() {
    let mut reference = Vec::new();
    for (name, mode) in ENCOUNTERS {
        let mut first = Vec::new();
        let mut parts = [[0_i64; 3]; 3];
        encounters(impact_step(120, mode), |mut sim| {
            let mut engaged = false;
            let mut entry = None;
            for tick in 0..120 {
                let hits = collision_trace::capture(|| sim.world.run_system_once(collide).unwrap());
                let caught = sim
                    .world
                    .get::<VehiclePhysics>(sim.entities[0])
                    .unwrap()
                    .caught[1];
                let axes = hits
                    .iter()
                    .map(|s| i64::from(s.transfers.count_ones()))
                    .sum::<i64>();
                if axes != 0 {
                    let damage = hits
                        .iter()
                        .flat_map(|s| s.damage)
                        .map(i64::from)
                        .sum::<i64>();
                    entry.get_or_insert((tick, axes, damage));
                    let idx = if engaged {
                        1
                    } else if caught {
                        0
                    } else {
                        2
                    };
                    parts[idx][0] += 1;
                    parts[idx][1] += i64::from(damage > 0);
                    parts[idx][2] += damage;
                }
                engaged = caught && (engaged || axes != 0);
                if mode != CarImpact::Original {
                    assert_eq!(
                        engaged,
                        sim.world
                            .get::<IntegrationState>(sim.entities[0])
                            .unwrap()
                            .car_contacts
                            .contains(1)
                    );
                }
                sim.world.run_system_once(drive).unwrap();
            }
            first.push(entry);
        });
        if mode == CarImpact::Original {
            reference = first;
        } else {
            assert_eq!(first, reference);
        }
        println!("ENCOUNTER {name} {parts:?}");
    }
}

pub(super) const DECAYS: [(&str, CarImpact); 9] = {
    use crate::legacy_physics::decay::{
        Curve::{Exponential, Gain, Hyperbolic, Impulse},
        Scope::{Pair, Wheel},
    };
    use CarImpact::Decay;
    [
        ("stock", CarImpact::Original),
        ("pair_exp", Decay(Exponential(80), Pair)),
        ("pair_hyp", Decay(Hyperbolic, Pair)),
        ("pair_imp", Decay(Impulse, Pair)),
        ("pair_gain", Decay(Gain, Pair)),
        ("wheel_exp", Decay(Exponential(80), Wheel)),
        ("wheel_hyp", Decay(Hyperbolic, Wheel)),
        ("wheel_imp", Decay(Impulse, Wheel)),
        ("wheel_gain", Decay(Gain, Wheel)),
    ]
};

#[test]
#[ignore = "compare encounter decay across rates and throttle starts"]
fn report_decay_grid() {
    compare_methods(DECAYS);
}

#[test]
fn decay_preserves_entry_replays_and_resets_on_exit() {
    let mut control = fixture(13, impact_step(120, CarImpact::Original), true);
    control.world.run_system_once(collide).unwrap();
    let expected = control.snapshot();
    for (_, mode) in DECAYS.into_iter().skip(1).chain(SPLIT).chain(WEAR) {
        let mut sim = fixture(13, impact_step(120, mode), true);
        sim.world.run_system_once(collide).unwrap();
        let mut entry = sim.snapshot();
        assert!(entry.cars[0].integration.loads.remove(&1).is_some());
        assert_eq!(entry, expected);
        let saved = sim.snapshot();
        let advance = |sim: &mut Simulation| {
            for _ in 0..10 {
                sim.world.run_system_once(drive).unwrap();
                sim.world.run_system_once(collide).unwrap();
            }
            sim.snapshot()
        };
        let result = advance(&mut sim);
        sim.restore(&saved);
        assert_eq!(result, advance(&mut sim));
        sim.restore(&saved);
        sim.world.get_mut::<VehicleBody>(sim.entities[1]).unwrap().z = 5000.;
        sim.world.run_system_once(collide).unwrap();
        assert!(sim.snapshot().cars[0].integration.loads.is_empty());
    }
}

pub(super) const GENTLE: [(&str, CarImpact); 3] = {
    use crate::legacy_physics::decay::{Curve::Exponential, Scope::Wheel};
    [
        ("wheel90", CarImpact::Decay(Exponential(90), Wheel)),
        ("wheel95", CarImpact::Decay(Exponential(95), Wheel)),
        ("wheel98", CarImpact::Decay(Exponential(98), Wheel)),
    ]
};

#[test]
#[ignore = "measure sensitivity to gentler wheel decay"]
fn report_gentle_grid() {
    compare_methods(GENTLE);
}

pub(super) const SPLIT: [(&str, CarImpact); 6] = {
    use crate::legacy_physics::decay::{
        Curve::{Damage, Opening, Wear},
        Scope::{Pair, Wheel},
    };
    use CarImpact::Decay;
    [
        ("pair_damage", Decay(Damage, Pair)),
        ("pair_wear", Decay(Wear(80), Pair)),
        ("pair_open", Decay(Opening, Pair)),
        ("wheel_damage", Decay(Damage, Wheel)),
        ("wheel_wear", Decay(Wear(80), Wheel)),
        ("wheel_open", Decay(Opening, Wheel)),
    ]
};

#[test]
#[ignore = "separate recoil from deformation in the encounter grid"]
fn report_split_grid() {
    compare_methods(SPLIT);
}

#[test]
#[ignore = "compare individual rebound speeds against unmodified motion"]
fn report_split_motion() {
    let hz = 120;
    let run = |policy| Horizontal::Original.during(|| sweep(hz, policy));
    let baseline = run(CarImpact::Original);
    for (name, mode) in SPLIT.into_iter().chain(WEAR) {
        let rows = run(mode);
        let mut changed = 0;
        let mut reversed = 0;
        let mut damage = 0;
        for (row, original) in rows.iter().zip(&baseline) {
            changed += usize::from(
                row.timed_speed.map(f32::to_bits) != original.timed_speed.map(f32::to_bits),
            );
            if let (Some(a), Some(b)) = (row.timed_speed, original.timed_speed) {
                reversed += usize::from((a > 0.) != (b > 0.));
            }
            damage += usize::from(row.damage > original.damage);
        }
        println!(
            "SPLIT {name} speed_changed={changed} direction_changed={reversed} damage_increased={damage}"
        );
    }
}

pub(super) const WEAR: [(&str, CarImpact); 3] = {
    use crate::legacy_physics::decay::{Curve::Wear, Scope::Pair};
    [
        ("wear90", CarImpact::Decay(Wear(90), Pair)),
        ("wear95", CarImpact::Decay(Wear(95), Pair)),
        ("wear98", CarImpact::Decay(Wear(98), Pair)),
    ]
};

#[test]
#[ignore = "vary deformation retention while leaving the velocity exchange intact"]
fn report_wear_grid() {
    compare_methods(WEAR);
}

#[test]
fn damage_decay_preserves_the_repeated_shove() {
    use crate::legacy_physics::decay::Curve;
    for (_, mode) in SPLIT.into_iter().chain(WEAR) {
        if matches!(mode, CarImpact::Decay(Curve::Opening, _)) {
            continue;
        }
        let mut sim = fixture(13, impact_step(120, mode), true);
        let mut fresh = sim.snapshot();
        sim.world.run_system_once(collide).unwrap();
        let full = sim.snapshot();
        // Repeat the exact entry with only the load carried over.
        fresh.cars[0]
            .integration
            .loads
            .clone_from(&full.cars[0].integration.loads);
        sim.restore(&fresh);
        sim.world.run_system_once(collide).unwrap();
        let repeat = sim.snapshot();
        let mut reduction = 0;
        for (a, b) in full.cars.iter().zip(&repeat.cars) {
            assert_eq!(a.physics.scx, b.physics.scx);
            assert_eq!(a.physics.scy, b.physics.scy);
            assert_eq!(a.physics.scz, b.physics.scz);
            reduction += a.physics.hitmag - b.physics.hitmag;
        }
        assert!(reduction > 0, "{mode:?}");
    }
}
