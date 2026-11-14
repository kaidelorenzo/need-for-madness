//! Attribute contact exposure separately from subsequent support and translation.
use super::*;
use crate::legacy_physics::collision_trace;
use std::fmt::Write as _;

#[test]
fn sustained_lift_integrates_the_same_load_when_contact_exposure_is_unchanged() {
    for subdivisions in [1, 2, 6, 12, 60] {
        let mut timing = Step::SOURCE.with_experimental_scaling(true);
        timing.authored_dt = 1.0 / subdivisions as f32;
        let mut sim = fixture(12, timing, true);
        for (id, entity) in sim.entities.iter().copied().enumerate() {
            let mut physics = sim.world.get_mut::<VehiclePhysics>(entity).unwrap();
            physics.scx.fill(0.0);
            physics.scy.fill(0.0);
            physics.scz.fill(0.0);
            physics.speed = 0.0;
            physics.caught[1 - id] = true;
            physics.dominate[1 - id] = id == 0;
        }
        let mut loads = [0; 4];
        for _ in 0..subdivisions {
            let samples = collision_trace::capture(|| {
                sim.world.run_system_once(collide).unwrap();
            });
            for sample in samples {
                assert_eq!(
                    sample.transfers, 0,
                    "no impact in a fixed, motionless overlap"
                );
                assert_eq!(sample.damage, [0; 2]);
                loads[sample.wheels[1]] += 1;
            }
        }
        for (wheel, count) in loads.into_iter().enumerate() {
            let expected =
                -(count as f32 / subdivisions as f32) * crate::car::BUILTIN_SPECS[12].lift as f32;
            let actual = sim.snapshot().cars[1].physics.scy[wheel];
            assert!(
                (actual - expected).abs() < 0.001,
                "subdivisions={subdivisions} wheel={wheel}: {actual} != {expected}"
            );
        }
    }
}

#[test]
fn moving_contact_load_converges_to_geometric_exposure_without_a_gain_adjustment() {
    let initial = fixture(12, Step::SOURCE, false).snapshot();
    let specs = [crate::car::BUILTIN_SPECS[12], crate::car::BUILTIN_SPECS[0]];
    let relative_speed = 165.0_f64;
    let envelope = (relative_speed * relative_speed + 28000.0)
        * f64::from(specs[0].comprad + specs[1].comprad);
    let mut exact = 0.0;
    for x in initial.cars[0].body.geometry.keyx {
        for other_x in initial.cars[1].body.geometry.keyx {
            let lateral = f64::from(x - other_x);
            let half_width = libm::sqrt(envelope - lateral * lateral);
            exact += 2.0 * half_width / relative_speed * f64::from(specs[0].lift) / 4.0;
        }
    }
    for subdivisions in [1, 2, 6, 24, 120] {
        let mut timing = Step::SOURCE.with_experimental_scaling(true);
        timing.authored_dt = 1.0 / subdivisions as f32;
        for phase in [0.0, 0.25, 0.5, 0.75] {
            let mut a = initial.cars[0].physics.clone();
            let mut b = initial.cars[1].physics.clone();
            let mut body = initial.cars[0].body.clone();
            let mut other = initial.cars[1].body.clone();
            let mut random = initial.random.clone();
            a.caught[1] = true;
            a.dominate[1] = true;
            b.scy.fill(0.0);
            for tick in 0..40 * subdivisions {
                let time = tick as f32 / subdivisions as f32 + phase;
                body.z = -3000.0 + 120.0 * time;
                other.z = -45.0 * time;
                // Prescribed rigid translation isolates envelope quadrature.
                // Collision still runs its original transfer order, but those
                // transfers cannot change the next sample's prescribed path.
                a.scz.fill(120.0);
                b.scz.fill(-45.0);
                crate::legacy_physics::collide(
                    &mut a,
                    &mut body,
                    &mut b,
                    &mut other,
                    [0, 1],
                    specs,
                    &mut random,
                    timing,
                );
            }
            let sampled = -b.scy.into_iter().map(f64::from).sum::<f64>() / 4.0;
            // Each pair crosses one finite interval. A rectangular sample's
            // duration error is at most h; sum the 16 pair bounds and divide
            // their load among the target's four channels. The small additive
            // allowance covers accumulated f32 arithmetic, not trajectory fit.
            let bound = 4.0 * f64::from(specs[0].lift) / f64::from(subdivisions) + 0.01;
            assert!(
                (sampled - exact).abs() <= bound,
                "divisions={subdivisions} phase={phase}: sampled={sampled} exact={exact} bound={bound}"
            );
        }
    }
}

#[test]
fn directed_pair_observations_account_for_motion_and_damage_without_changing_state() {
    for hz in [21, 120] {
        let timing = Step::at(hz)
            .with_experimental_scaling(true)
            .with_java_bug_fixes(true);
        let mut observed = fixture(12, timing, true);
        let mut control = fixture(12, timing, true);
        for _ in 0..hz {
            let before = observed.snapshot();
            let samples = collision_trace::capture(|| {
                observed.world.run_system_once(collide).unwrap();
            });
            control.world.run_system_once(collide).unwrap();
            let after = observed.snapshot();
            assert_eq!(after, control.snapshot());
            for id in 0..2 {
                let damage: i32 = samples
                    .iter()
                    .map(|s| {
                        s.ids
                            .iter()
                            .position(|&p| p == id)
                            .map_or(0, |i| s.damage[i])
                    })
                    .sum();
                assert_eq!(
                    damage,
                    after.cars[id].physics.hitmag - before.cars[id].physics.hitmag
                );
                for wheel in 0..4 {
                    let change: f32 = samples
                        .iter()
                        .filter_map(|s| {
                            s.ids.iter().position(|&p| p == id).and_then(|i| {
                                (s.wheels[i] == wheel).then_some(s.after[i][1] - s.before[i][1])
                            })
                        })
                        .sum();
                    let actual =
                        after.cars[id].physics.scy[wheel] - before.cars[id].physics.scy[wheel];
                    assert!((change - actual).abs() < 0.001);
                }
            }
            observed.world.run_system_once(drive).unwrap();
            control.world.run_system_once(drive).unwrap();
            assert_eq!(observed.snapshot(), control.snapshot());
        }
    }
}

#[test]
#[ignore = "bounded per-pair contact exposure across rates; descriptive, not trajectory targets"]
fn report_contact_exposure() {
    let mut csv = String::from(
        "slot,hz,mesh,support,tick,attacker,target,wheel_a,wheel_b,transfers,lift,ax,ay,az,bx,by,bz,after_ax,after_ay,after_az,after_bx,after_by,after_bz,damage_a,damage_b\n",
    );
    for slot in [0, 12, 13, 14, 15] {
        for deformation in [false, true] {
            for hz in [21, 60, 120, 240] {
                for (support, offset) in [("floor", 0.0), ("air", -10_000.0)] {
                    let timing = Step::at(hz)
                        .with_experimental_scaling(true)
                        .with_java_bug_fixes(true);
                    let mut sim = fixture(slot, timing, deformation);
                    for entity in sim.entities.iter().copied() {
                        sim.world.get_mut::<VehicleBody>(entity).unwrap().y += offset;
                    }
                    let mut pair_samples = 0;
                    let mut active_ticks = 0;
                    let mut transfers = 0;
                    let mut lift = 0.0_f64;
                    let mut contact_damage = [0; 2];
                    let mut drive_damage = [0; 2];
                    let mut peak = 0.0_f32;
                    for tick in 0..hz * 2 {
                        let samples = collision_trace::capture(|| {
                            sim.world.run_system_once(collide).unwrap();
                        });
                        active_ticks += u32::from(!samples.is_empty());
                        pair_samples += samples.len();
                        for sample in samples {
                            transfers += sample.transfers.count_ones();
                            lift += f64::from(sample.lift) / 4.0;
                            for (id, damage) in sample.ids.into_iter().zip(sample.damage) {
                                contact_damage[id] += damage;
                            }
                            write!(
                                csv,
                                "{slot},{hz},{deformation},{support},{tick},{},{},{},{},{},{}",
                                sample.ids[0],
                                sample.ids[1],
                                sample.wheels[0],
                                sample.wheels[1],
                                sample.transfers,
                                sample.lift
                            )
                            .unwrap();
                            for value in sample.before.into_iter().chain(sample.after).flatten() {
                                write!(csv, ",{value}").unwrap();
                            }
                            writeln!(csv, ",{},{}", sample.damage[0], sample.damage[1]).unwrap();
                        }
                        let before = sim.snapshot();
                        sim.world.run_system_once(drive).unwrap();
                        let after = sim.snapshot();
                        for (id, damage) in drive_damage.iter_mut().enumerate() {
                            *damage +=
                                after.cars[id].physics.hitmag - before.cars[id].physics.hitmag;
                        }
                        peak = peak.max(206.0 + offset - after.cars[1].body.y);
                    }
                    println!(
                        "EXPOSURE slot={slot} hz={hz} mesh={deformation} support={support} active_ms={:.3} pairs={pair_samples} transfers={transfers} lift={lift:.3} contact_damage={contact_damage:?} drive_damage={drive_damage:?} peak_cm={peak:.3}",
                        f64::from(active_ticks) * 1000.0 / f64::from(hz)
                    );
                }
            }
        }
    }
    std::fs::write(
        std::env::temp_dir().join("nfm-car-contact-exposure.csv"),
        csv,
    )
    .unwrap();
}
