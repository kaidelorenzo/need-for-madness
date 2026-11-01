//! Saved pitch landing: compare source boundaries before grading full rebounds.
#![allow(
    clippy::float_cmp,
    clippy::cast_precision_loss,
    reason = "Exact source fields and bounded test tick counts"
)]
use super::*;
use crate::legacy_physics::{Step, contact_trace};
use std::fmt::Write;

#[test]
fn saved_pitch_landing_source_states_match_java_before_rate_comparison() {
    let base = contacts::definition();
    let initial = before_contact(&base, 0.0, 60.0);
    let offset = usize::try_from(initial.frame).unwrap();
    let mut sim = Simulation::from_definition(&base);
    sim.restore(&initial);
    let mut checked = 0;
    for line in include_str!("../../../../tests/fixtures/drop_pitch60.csv")
        .lines()
        .skip(offset)
        .take(24)
    {
        sim.step_legacy_reference([Input::NEUTRAL]);
        let snapshot = sim.snapshot();
        let car = &snapshot.cars[0];
        let fields: Vec<_> = line.split(',').collect();
        for (actual, column) in [
            (car.body.x, 1),
            (car.body.y, 2),
            (car.body.z, 3),
            (car.body.xy, 5),
            (car.body.zy, 6),
            (car.physics.pxy, 8),
            (car.physics.pzy, 9),
        ] {
            assert_eq!(
                actual,
                fields[column].parse::<f32>().unwrap(),
                "frame={}, column={column}",
                snapshot.frame
            );
        }
        for wheel in 0..4 {
            assert_eq!(
                car.physics.scy[wheel],
                f32::from_bits(u32::from_str_radix(fields[18 + wheel], 16).unwrap())
            );
        }
        assert_eq!(car.physics.wtouch, fields[11] == "1");
        checked += 1;
    }
    assert_eq!(checked, 24);
}

#[test]
#[ignore = "bounded pitch-60 phase/rate trace; no cross-rate endpoint target"]
fn report_saved_pitch_contact_phases() {
    let base = contacts::definition();
    let initial = before_contact(&base, 0.0, 60.0);
    let mut report = format!("mode,step_start_ms,{}\n", contact_trace::HEADER);
    for (mode, hz, native) in [
        ("source_native", 21, true),
        ("experimental_native", 21, false),
        ("experimental21", 21, false),
        ("experimental120", 120, false),
    ] {
        let definition = base
            .clone()
            .with_tick_hz(hz)
            .unwrap()
            .with_experimental_scaling(true);
        let mut sim = Simulation::from_definition(&definition);
        sim.restore(&initial);
        let mut bounce = Bounce::default();
        let seconds = if native || mode == "experimental_native" {
            1.0 / LEGACY_UPDATES_PER_SECOND
        } else {
            1.0 / hz as f32
        };
        for tick in 0..hz * 2 {
            let before = sample(&sim.snapshot().cars[0], definition.cars()[0].spec().flipy);
            let mut phases = Vec::new();
            let alignments = contact_trace::capture_alignment(|| {
                phases = contact_trace::capture(|| {
                    if native {
                        sim.step_legacy_reference([Input::NEUTRAL]);
                    } else if mode == "experimental_native" {
                        sim.step_with_timing(
                            &[Input::NEUTRAL],
                            Step::SOURCE
                                .with_experimental_scaling(true)
                                .with_java_bug_fixes(true),
                        );
                    } else {
                        sim.step([Input::NEUTRAL]);
                    }
                });
            });
            let phase = |name| phases.iter().find(|p| p.stage == name).unwrap();
            let incoming = phase("collision");
            let projected = phase("projected");
            let impacts: Vec<_> = (0..4)
                .filter(|&wheel| incoming.velocity[wheel] > 0.0 && projected.velocity[wheel] < 0.0)
                .collect();
            if !impacts.is_empty() {
                println!(
                    "PITCH_IMPACT mode={mode} step={tick} end_ms={:.4} pitch={:.4} wheels={impacts:?} in={:?} out={:?}",
                    (tick + 1) as f32 * seconds * 1000.0,
                    incoming.pose[1],
                    incoming.velocity,
                    projected.velocity
                );
            }
            if mode == "experimental120" && tick == 2 {
                for a in alignments.iter().filter(|a| a.axis == 0) {
                    println!("PITCH_ALIGNMENT step={tick} {a:?}");
                }
            }
            for phase in phases {
                writeln!(
                    report,
                    "{mode},{:.6},{}",
                    tick as f32 * seconds * 1000.0,
                    phase.row(usize::try_from(tick).unwrap())
                )
                .unwrap();
            }
            let after = sample(&sim.snapshot().cars[0], definition.cars()[0].spec().flipy);
            if bounce.advance(before, after, seconds) {
                break;
            }
        }
        bounce.print("pitch60", mode);
    }
    let path = std::env::temp_dir().join("nfm-pitch60-contact-phases.csv");
    std::fs::write(&path, report).unwrap();
    println!("{}", path.display());
}

#[derive(Clone, Copy)]
struct PairImpact {
    tick: u32,
    pitch: f32,
    incoming: f32,
    outgoing: f32,
}

#[test]
fn saved_pitch_rebound_momentum_is_accounted_for_by_pose_and_contact_interval() {
    let base = contacts::definition();
    let initial = before_contact(&base, 0.0, 60.0);
    for hz in [21, 120] {
        let definition = base.clone().with_tick_hz(hz).unwrap();
        let mut sim = Simulation::from_definition(&definition);
        sim.restore(&initial);
        let h = LEGACY_UPDATES_PER_SECOND / hz as f32;
        let mut rear = None;
        let mut weak_rebuilds = 0;
        let mut erased_relative = 0.0;
        let mut completed = false;
        for tick in 0..hz {
            let phases = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
            let phase = |name| phases.iter().find(|p| p.stage == name).unwrap();
            let incoming = phase("collision");
            let projected = phase("projected");
            let snapshot = sim.snapshot();
            let car = &snapshot.cars[0];
            if rear.is_none() && incoming.velocity[2] > 0.0 && projected.velocity[2] < 0.0 {
                rear = Some(PairImpact {
                    tick,
                    pitch: incoming.pose[1],
                    incoming: incoming.velocity[2],
                    outgoing: projected.velocity[2],
                });
            }
            let Some(first) = rear else {
                continue;
            };
            if incoming.velocity[0] > 0.0 && projected.velocity[0] < 0.0 {
                let rear_after_gravity = first.outgoing + 7.0 * h * (tick - first.tick) as f32;
                assert!((projected.velocity[2] - rear_after_gravity).abs() < 0.0002);
                let restitution =
                    TORNADO.bounce - 1.0 + crate::legacy_physics::sin(incoming.pose[1]).abs() / 3.0;
                let front_outgoing = -incoming.velocity[0] * restitution;
                assert!((front_outgoing - projected.velocity[0]).abs() < 0.0002);
                let expected_upward = -(front_outgoing + rear_after_gravity) / 2.0;
                let actual_upward = -car.physics.motion_velocity()[1];
                assert!((actual_upward - expected_upward).abs() < 0.0002);
                println!(
                    "PITCH_BUDGET hz={hz} rear_pitch={:.6} rear_in={:.6} rear_out={:.6} interval_ms={:.6} rear_gravity_loss={:.6} front_pitch={:.6} front_in={:.6} front_out={:.6} all_upward={actual_upward:.6} weak_rebuilds={weak_rebuilds} erased_relative_cm={erased_relative:.6}",
                    first.pitch,
                    first.incoming,
                    first.outgoing,
                    (tick - first.tick) as f32 * 1000.0 / hz as f32,
                    rear_after_gravity - first.outgoing,
                    incoming.pose[1],
                    incoming.velocity[0],
                    projected.velocity[0]
                );
                completed = true;
                break;
            }
            if tick > first.tick && !car.physics.wtouch {
                let start = phase("probe_start");
                let compressed = phase("compressed");
                if (delta(start.pose[1], compressed.pose[1]).abs() - h).abs() < 0.00001 {
                    let rebuilt = phase("reconstructed");
                    weak_rebuilds += 1;
                    erased_relative += (rebuilt.points[1][2] - rebuilt.points[1][0])
                        - (projected.points[1][2] - projected.points[1][0]);
                }
            }
        }
        assert!(
            completed,
            "{hz} Hz did not complete both initial pair impacts"
        );
    }
}

#[test]
#[ignore = "matched post-rear-impact states; contact grouping remains a measured effect"]
fn report_matched_rear_release_states() {
    let base = contacts::definition();
    let initial = before_contact(&base, 0.0, 60.0);
    for origin_hz in [21, 120] {
        let definition = base.clone().with_tick_hz(origin_hz).unwrap();
        let mut origin = Simulation::from_definition(&definition);
        origin.restore(&initial);
        let mut release = None;
        for _ in 0..origin_hz {
            let phases = contact_trace::capture(|| origin.step([Input::NEUTRAL]));
            let before = phases.iter().find(|p| p.stage == "collision").unwrap();
            let after = phases.iter().find(|p| p.stage == "projected").unwrap();
            if before.velocity[2] > 0.0 && after.velocity[2] < 0.0 {
                release = Some(origin.snapshot());
                break;
            }
        }
        let release = release.expect("rear rebound");
        for hz in [21, 120, 240] {
            let definition = base.clone().with_tick_hz(hz).unwrap();
            let mut sim = Simulation::from_definition(&definition);
            sim.restore(&release);
            for tick in 0..hz {
                let phases = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
                let before = phases.iter().find(|p| p.stage == "collision").unwrap();
                let after = phases.iter().find(|p| p.stage == "projected").unwrap();
                if before.velocity[0] > 0.0 && after.velocity[0] < 0.0 {
                    let centroid = after.points[1].iter().sum::<f32>() / 4.0;
                    println!(
                        "MATCHED_REAR origin_hz={origin_hz} hz={hz} initial_pitch={:.6} front_ms={:.6} front_pitch={:.6} rear_v={:.6} front_v={:.6} centre_y={centroid:.6}",
                        release.cars[0].physics.pzy,
                        (tick + 1) as f32 * 1000.0 / hz as f32,
                        before.pose[1],
                        after.velocity[2],
                        after.velocity[0]
                    );
                    break;
                }
                assert!(tick + 1 < hz, "front rebound missing");
            }
        }
    }
}
