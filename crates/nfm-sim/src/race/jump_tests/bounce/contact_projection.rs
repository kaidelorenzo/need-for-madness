//! Short actual-simulation traces; cross-rate endpoints are observations, not budgets.
use super::*;
use crate::legacy_physics::{Step, contact_trace};
use std::io::Write;

#[path = "contact_grouping.rs"]
mod contact_grouping;

fn simulation(case: &matrix_metrics::Case, hz: u32, experimental: bool) -> Simulation {
    let text = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/models/2000tornados.rad"),
    )
    .unwrap();
    let car = Arc::new(CarDefinition::from_rad(&text, crate::car::BUILTIN_SPECS[0]).unwrap());
    let definition = RaceDefinition::new(case.track(), vec![car], 0)
        .unwrap()
        .with_tick_hz(hz)
        .unwrap()
        // These saved strain/minimum-turn and native-alarm controls measure
        // the compression baseline, independently of the playtest default.
        .with_wheel_rotation(crate::legacy_physics::WheelRotation::Compression)
        .with_experimental_scaling(experimental)
        .with_java_bug_fixes(true);
    let mut sim = Simulation::from_definition(&definition);
    let mut initial = sim.snapshot();
    case.install(&mut initial.cars[0], false);
    sim.restore(&initial);
    sim
}

#[test]
fn slanted_ramp_landing_phases_match_native_java() {
    let cases = matrix_metrics::Case::all();
    let case = selected_case(&cases, 7, 3);
    let mut sim = simulation(case, 21, false);
    let trace = contact_trace::capture(|| {
        for _ in 0..12 {
            sim.world
                .get_mut::<VehiclePhysics>(sim.entities[0])
                .unwrap()
                .power = 98.0;
            sim.step_legacy_reference([Input::NEUTRAL]);
            let snapshot = sim.snapshot();
            let car = &snapshot.cars[0];
            let offset = if car.physics.capsized {
                crate::car::BUILTIN_SPECS[0].flipy + car.physics.squash
            } else {
                car.body.geometry.grat
            };
            contact_trace::record("final", &car.physics, &car.body, offset, None);
        }
    });
    assert_java_phases(
        include_str!("../../../../tests/fixtures/landing_slope_steps.csv"),
        &trace,
    );
}

fn penetration(case: &matrix_metrics::Case, sample: &contact_trace::Sample) -> f64 {
    (0..4)
        .map(|k| {
            let point = std::array::from_fn(|a| f64::from(sample.points[a][k]));
            -case.plane().normal_clearance(point)
        })
        .fold(0.0_f64, f64::max)
}

fn strongest(
    candidates: &[contact_trace::AlignmentSample],
    axis: usize,
) -> Option<&contact_trace::AlignmentSample> {
    candidates.iter().filter(|s| s.axis == axis).fold(
        None::<&contact_trace::AlignmentSample>,
        |best, next| match best {
            Some(best) if best.applied.abs() >= next.applied.abs() => Some(best),
            _ => Some(next),
        },
    )
}

fn selected_case(
    cases: &[matrix_metrics::Case],
    pose: usize,
    surface: usize,
) -> &matrix_metrics::Case {
    cases
        .iter()
        .find(|c| {
            c.car == 0
                && c.pose == pose
                && c.surface == surface
                && (c.descent - 80.0).abs() < f32::EPSILON
                && c.gap == 75
                && (c.forward - if surface == 3 { 120.0 } else { 0.0 }).abs() < f32::EPSILON
        })
        .unwrap()
}

const PROJECTION_CASES: [(&str, usize, usize); 9] = [
    ("flat", 0, 0),
    ("bank15", 1, 0),
    ("bank45", 2, 0),
    ("nose45", 5, 0),
    ("rear45", 6, 0),
    ("side90", 4, 0),
    ("combined", 7, 0),
    ("slope15", 7, 3),
    ("bank15_slope15", 1, 3),
];

#[test]
#[ignore = "decompose free/contact/weak rotation in short landings; writes bounded CSV in /tmp"]
fn report_contact_projection_rotation() {
    let path = std::env::temp_dir().join("nfm-contact-rotation.csv");
    let mut out = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
    writeln!(out,"case,mode,tick,time_ms,axis,pair,free_degrees,contact_degrees,weak_degrees,alignment_degrees,snap_degrees,projected_penetration_cm,reconstructed_penetration_cm,contact,full,outgoing_mask").unwrap();
    let cases = matrix_metrics::Case::all();
    for (name, pose, surface) in PROJECTION_CASES {
        let case = selected_case(&cases, pose, surface);
        for (mode, hz, step) in [
            ("source", 21, Step::SOURCE),
            ("ordinary21", 21, Step::at(21)),
            (
                "experimental21",
                21,
                Step::at(21).with_experimental_scaling(true),
            ),
            (
                "experimental120",
                120,
                Step::at(120).with_experimental_scaling(true),
            ),
            (
                "experimental240",
                240,
                Step::at(240).with_experimental_scaling(true),
            ),
        ] {
            let mut sim = simulation(case, hz, mode.starts_with("experimental"));
            let count = if name == "bank15_slope15" {
                hz * 3
            } else {
                (hz * 3).div_ceil(5)
            };
            for tick in 1..=count {
                let mut candidates = Vec::new();
                let phases = contact_trace::capture(|| {
                    candidates = contact_trace::capture_alignment(|| {
                        sim.world
                            .get_mut::<VehiclePhysics>(sim.entities[0])
                            .unwrap()
                            .power = 98.0;
                        if mode == "source" {
                            sim.step_legacy_reference([Input::NEUTRAL]);
                        } else {
                            sim.step_with_timing(&[Input::NEUTRAL], step);
                        }
                    });
                });
                let phase = |name| phases.iter().find(|s| s.stage == name).unwrap();
                let projected = phase("projected");
                let aligned = phase("aligned");
                let reconstructed = phase("reconstructed");
                let outgoing = projected
                    .velocity
                    .iter()
                    .enumerate()
                    .fold(0_u8, |mask, (k, v)| {
                        mask | if *v < 0.0 { 1 << k } else { 0 }
                    });
                for axis in 0..2 {
                    let selected = strongest(&candidates, axis);
                    let pose_axis = 1 - axis;
                    let applied =
                        f64::from(delta(projected.pose[pose_axis], aligned.pose[pose_axis]));
                    let snap = delta(aligned.pose[pose_axis], reconstructed.pose[pose_axis]);
                    let (pair, free, contact, weak) = selected.map_or_else(
                        || (String::new(), 0.0, 0.0, 0.0),
                        |s| {
                            assert!(
                                (s.applied - applied).abs() < 0.001,
                                "{name} {mode} tick {tick} axis {axis}: trace doesn't close"
                            );
                            (
                                format!("{}-{}", s.pair[0], s.pair[1]),
                                s.free,
                                s.contact,
                                s.applied - s.free - s.contact,
                            )
                        },
                    );
                    let time_ms = f64::from(tick) * f64::from(step.authored_dt) * 1000.0
                        / f64::from(LEGACY_UPDATES_PER_SECOND);
                    let decomposition = if mode.starts_with("experimental") {
                        format!("{free:.6},{contact:.6},{weak:.6}")
                    } else {
                        ",,".to_owned()
                    };
                    writeln!(out,"{name},{mode},{tick},{time_ms:.6},{axis},{pair},{decomposition},{applied:.6},{snap:.6},{:.6},{:.6},{},{},{outgoing}",
                        penetration(case, projected),penetration(case, reconstructed),
                        u8::from(projected.support[1]),u8::from(reconstructed.support[0])).unwrap();
                }
            }
        }
    }
    println!("{}", path.display());
}

#[test]
fn high_fall_impulses_require_eligible_actual_floor_probes() {
    let cases = matrix_metrics::Case::all();
    let mut case = selected_case(&cases, 7, 0).clone();
    case.descent = 220.0;
    case.forward = 282.0;
    assert_floor_probe_impulses(&case, 120, true);
}

#[test]
fn floor_impulses_follow_actual_probes_across_fall_angles_speeds_and_rates() {
    let cases = matrix_metrics::Case::all();
    for pose in [0, 1, 2, 4, 7] {
        for descent in [80.0, 220.0, 600.0] {
            for forward in [0.0, 282.0] {
                let mut case = selected_case(&cases, pose, 0).clone();
                case.descent = descent;
                case.forward = forward;
                for hz in [21, 60, 120, 240] {
                    assert_floor_probe_impulses(&case, hz, true);
                }
            }
        }
    }
}

#[test]
fn mirrored_and_capsized_landings_keep_floor_projection_and_reconstruction_contracts() {
    let cases = matrix_metrics::Case::all();
    for pose in [3, 8, 9] {
        for descent in [10.0, 100.0] {
            let mut case = selected_case(&cases, pose, 0).clone();
            case.descent = descent;
            for hz in [20, 21, 59, 60, 120, 144, 240] {
                for experimental in [false, true] {
                    assert_floor_probe_impulses(&case, hz, experimental);
                }
            }
        }
    }
}

fn assert_floor_probe_impulses(case: &matrix_metrics::Case, hz: u32, experimental: bool) {
    let mut sim = simulation(case, hz, experimental);
    let mut impacted = false;
    for tick in 1..=(hz * 3).div_ceil(5) {
        let before = sim.snapshot();
        let phases = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
        let after = sim.snapshot();
        let phase = |stage| phases.iter().find(|s| s.stage == stage).unwrap();
        // Neutral fixtures do not change physical pose before travel. Ordinary
        // source tracing has no separate probe-start observation.
        let start = phase(if experimental { "probe_start" } else { "entry" });
        let free = phase("free");
        let incoming = phase("collision");
        let projected = phase("projected");
        let rebuilt = contact_trace::assert_floor_repair(&phases);
        assert_eq!(incoming.points[0], projected.points[0]);
        assert_eq!(incoming.points[2], projected.points[2]);
        assert_eq!(projected.velocity, rebuilt.velocity);
        // Temporary-point constraints and rigid rebuilding are separate: the
        // inverse preserves their centroid, not every projected corner.
        let mean = |axis: [f32; 4]| axis.into_iter().map(f64::from).sum::<f64>() / 4.0;
        for axis in 0..3 {
            assert!(
                (mean(projected.points[axis]) - mean(rebuilt.points[axis])).abs() < 0.002,
                "{hz} Hz tick={tick}: reconstruction moved the corrected centroid on axis {axis}"
            );
        }
        let factor = (crate::car::BUILTIN_SPECS[0].bounce
            + ((crate::legacy_physics::sin(incoming.pose[0]).abs()
                + crate::legacy_physics::sin(incoming.pose[1]).abs())
                / 3.0)
                .min(0.4))
        .max(1.1);
        for wheel in 0..4 {
            let height = incoming.points[1][wheel];
            let departing = free.points[1][wheel] < start.points[1][wheel];
            let eligible = height > 245.0 && (!experimental || height >= 250.0 || !departing);
            let velocity = incoming.velocity[wheel];
            let expected = if eligible && velocity > 0.0 {
                impacted = true;
                (1.0 - f64::from(factor)) * f64::from(velocity)
            } else {
                f64::from(velocity)
            };
            let roundoff = 4.0 * f64::from(f32::EPSILON) * f64::from(velocity.abs().max(1.0));
            assert!(
                (f64::from(projected.velocity[wheel]) - expected).abs() <= roundoff,
                "pose={} descent={} forward={} {hz} Hz tick={tick} wheel={wheel}: floor response at depth={} departing={departing}: {} -> {}, expected={expected}",
                case.pose,
                case.descent,
                case.forward,
                height - 250.0,
                velocity,
                projected.velocity[wheel]
            );
            let expected_height = if eligible { 250.0 } else { height };
            assert_eq!(
                projected.points[1][wheel].to_bits(),
                expected_height.to_bits()
            );
        }
        if projected.velocity.map(f32::to_bits) != incoming.velocity.map(f32::to_bits) {
            sim.restore(&before);
            sim.step([Input::NEUTRAL]);
            assert_eq!(sim.snapshot(), after, "replay at tick {tick}");
        }
    }
    assert!(
        impacted,
        "fixture must observe a real arriving floor impulse"
    );
}

#[test]
fn a_banked_drop_has_outward_momentum_and_rising_centroid_during_its_staggered_rebound() {
    let cases = matrix_metrics::Case::all();
    let case = selected_case(&cases, 1, 0);
    let mut sim = simulation(case, 240, true);
    let mut bounced = false;
    let mean_y = |points: [[f32; 4]; 3]| points[1].into_iter().map(f64::from).sum::<f64>() / 4.0;
    for _ in 0..144 {
        let phases = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
        let phase = |stage| phases.iter().find(|p| p.stage == stage).unwrap();
        let velocity = phase("projected")
            .velocity
            .into_iter()
            .map(f64::from)
            .sum::<f64>()
            / 4.0;
        bounced |= velocity < 0.0
            && mean_y(phase("reconstructed").points) < mean_y(phase("probe_start").points);
    }
    assert!(
        bounced,
        "a real rebound needs outward momentum and physical centroid rise, not necessarily loss of every contact latch"
    );
}

#[test]
#[ignore = "separate genuine late impulses from rendered/physical support mismatch on flat landings"]
fn report_delayed_bounce_contacts() {
    let cases = matrix_metrics::Case::all();
    let path = std::env::temp_dir().join("nfm-delayed-bounce.csv");
    let mut out = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
    writeln!(out,"pose,descent,mode,speed,tick,body_delta_y,mean_vy,collision_impulse,grip_change,physical_clearance_before,visual_clearance_before,contact,full_before,body_y,roll,pitch,visual_roll,visual_pitch,post_change").unwrap();
    for pose in [0, 1, 2, 4, 7] {
        for descent in [80.0, 220.0, 600.0] {
            let mut case = selected_case(&cases, pose, 0).clone();
            case.descent = descent;
            for speed in [0.0, 282.0] {
                for (mode, hz) in [
                    ("source", 21),
                    ("ordinary", 120),
                    ("ordinary", 240),
                    ("experimental", 21),
                    ("experimental", 120),
                    ("experimental", 240),
                ] {
                    let mut sim = simulation(&case, hz, mode == "experimental");
                    {
                        let mut physics = sim
                            .world
                            .get_mut::<VehiclePhysics>(sim.entities[0])
                            .unwrap();
                        physics.speed = speed;
                        physics.scz = [speed; 4];
                    }
                    for tick in 1..=(hz * 3).div_ceil(5) {
                        let before = sim.snapshot().cars.remove(0);
                        let physical = matrix_metrics::support_heights(
                            &before,
                            crate::car::BUILTIN_SPECS[0].flipy,
                        );
                        let mut visual = before.clone();
                        visual.physics.pxy = visual.body.xy;
                        visual.physics.pzy = visual.body.zy;
                        let visual = matrix_metrics::support_heights(
                            &visual,
                            crate::car::BUILTIN_SPECS[0].flipy,
                        );
                        let phases = contact_trace::capture(|| {
                            if mode == "source" {
                                sim.step_legacy_reference([Input::NEUTRAL]);
                            } else {
                                sim.step([Input::NEUTRAL]);
                            }
                        });
                        let mean_v = |name| {
                            phases
                                .iter()
                                .find(|s| s.stage == name)
                                .unwrap()
                                .velocity
                                .iter()
                                .sum::<f32>()
                                / 4.0
                        };
                        let after = sim.snapshot().cars.remove(0);
                        writeln!(
                    out,
                    "{pose},{descent},{mode}{hz},{speed},{tick},{:.6},{:.6},{:.6},{:.6},{:.6},{:.6},{},{},{:.6},{:.6},{:.6},{:.6},{:.6},{:.6}",
                    after.body.y - before.body.y,
                    mean_v("projected"),
                    mean_v("projected") - mean_v("collision"),
                    mean_v("collision") - mean_v("free"),
                    250.0 - physical.into_iter().fold(f64::NEG_INFINITY, f64::max),
                    250.0 - visual.into_iter().fold(f64::NEG_INFINITY, f64::max),
                    u8::from(after.physics.wtouch),u8::from(before.physics.mtouch),
                    after.body.y,after.physics.pxy,after.physics.pzy,after.body.xy,after.body.zy,
                    after.physics.scy.iter().sum::<f32>() / 4.0 - mean_v("projected")
                )
                .unwrap();
                    }
                }
            }
        }
    }
    println!("{}", path.display());
}

#[test]
#[ignore = "whole high-fall rebound and per-phase wheel/rotation ledger, not endpoint budgets"]
#[allow(
    clippy::too_many_lines,
    clippy::float_cmp,
    reason = "Keep the bounded diagnostic matrix together; selectors match enumerated literal samples"
)]
fn report_high_fall_rebound() {
    let cases = matrix_metrics::Case::all();
    let root = std::env::temp_dir();
    let summary_path = root.join("nfm-high-fall-summary.csv");
    let trace_path = root.join("nfm-high-fall-phases.csv");
    let mut summary = std::io::BufWriter::new(std::fs::File::create(&summary_path).unwrap());
    let mut trace = std::io::BufWriter::new(std::fs::File::create(&trace_path).unwrap());
    writeln!(
        summary,
        "pose,descent,forward,mode,hz,{}",
        matrix_metrics::METRIC_HEADER
    )
    .unwrap();
    writeln!(
        trace,
        "pose,descent,forward,mode,hz,seconds,{}",
        contact_trace::HEADER
    )
    .unwrap();
    let mut impacts = std::io::BufWriter::new(
        std::fs::File::create(root.join("nfm-high-fall-impacts.csv")).unwrap(),
    );
    writeln!(impacts,"mode,tick,time_ms,wheel,roll,pitch,free_y,incoming,outgoing,restitution,impulse_y,mean_projected_y,mean_reconstructed_y").unwrap();
    let mut budget = std::io::BufWriter::new(
        std::fs::File::create(root.join("nfm-high-fall-budget.csv")).unwrap(),
    );
    writeln!(budget,"mode,last_tick,initial_mean_vy,free_change,traction_change,contact_change,post_change,final_mean_vy").unwrap();
    for pose in [0, 1, 2, 4, 7] {
        for descent in [80.0, 220.0, 600.0] {
            for forward in [0.0, 282.0] {
                let mut case = selected_case(&cases, pose, 0).clone();
                case.descent = descent;
                case.forward = forward;
                for (mode, hz) in [
                    ("source", 21),
                    ("ordinary", 21),
                    ("experimental", 21),
                    ("experimental", 60),
                    ("experimental", 120),
                    ("experimental", 240),
                ] {
                    let mut sim = simulation(&case, hz, mode == "experimental");
                    let rate = if mode == "source" {
                        1100.0 / 53.0
                    } else {
                        f64::from(hz)
                    };
                    let mut metrics = matrix_metrics::Metrics::default();
                    let mut selected_trace = Vec::new();
                    for tick in 1..=hz * 3 {
                        let before = sim.snapshot().cars.remove(0);
                        sim.world
                            .get_mut::<VehiclePhysics>(sim.entities[0])
                            .unwrap()
                            .power = 98.0;
                        let phases = contact_trace::capture(|| {
                            if mode == "source" {
                                sim.step_legacy_reference([Input::NEUTRAL]);
                            } else {
                                sim.step([Input::NEUTRAL]);
                            }
                            record_final_car(&sim.snapshot().cars[0]);
                        });
                        if pose == 7 && descent == 220.0 && forward == 282.0 {
                            selected_trace.extend(phases.iter().cloned());
                        }
                        let after = sim.snapshot().cars.remove(0);
                        metrics.observe(
                            &matrix_metrics::Sample::new(
                                &before,
                                crate::car::BUILTIN_SPECS[0].flipy,
                            ),
                            &matrix_metrics::Sample::new(
                                &after,
                                crate::car::BUILTIN_SPECS[0].flipy,
                            ),
                            tick,
                            rate,
                            case.plane(),
                            &[case.plane()],
                        );
                        for phase in phases {
                            writeln!(
                                trace,
                                "{pose},{descent},{forward},{mode},{rate:.9},{:.9},{}",
                                f64::from(tick) / rate,
                                phase.row(tick as usize)
                            )
                            .unwrap();
                        }
                    }
                    if !selected_trace.is_empty() {
                        impact_ledger(
                            &format!("{mode}{hz}"),
                            rate,
                            &selected_trace,
                            &mut impacts,
                            &mut budget,
                        );
                    }
                    writeln!(
                        summary,
                        "{pose},{descent},{forward},{mode},{rate:.9},{}",
                        metrics.fields().join(",")
                    )
                    .unwrap();
                }
            }
        }
    }
    println!("{}\n{}", summary_path.display(), trace_path.display());
}

#[test]
fn high_fall_solver_phases_match_java_through_the_complete_rebound() {
    let cases = matrix_metrics::Case::all();
    let mut case = selected_case(&cases, 7, 0).clone();
    case.descent = 220.0;
    case.forward = 282.0;
    let mut sim = simulation(&case, 21, false);
    let actual = contact_trace::capture(|| {
        for _ in 0..63 {
            sim.world
                .get_mut::<VehiclePhysics>(sim.entities[0])
                .unwrap()
                .power = 98.0;
            sim.step_legacy_reference([Input::NEUTRAL]);
            record_final_car(&sim.snapshot().cars[0]);
        }
    });
    assert_java_phases(
        include_str!("../../../../tests/fixtures/landing_high_fall_steps.csv"),
        &actual,
    );
}

fn record_final_car(car: &CarSnapshot) {
    let grat = if car.physics.capsized {
        crate::car::BUILTIN_SPECS[0].flipy + car.physics.squash
    } else {
        car.body.geometry.grat
    };
    contact_trace::record("final", &car.physics, &car.body, grat, None);
}

#[test]
#[ignore = "sample the first-contact tick phase at fixed incoming speed, not endpoint budgets"]
#[allow(
    clippy::cast_possible_truncation,
    reason = "Narrow diagnostic coordinates and velocities to runtime f32"
)]
fn report_landing_tick_phase() {
    let cases = matrix_metrics::Case::all();
    let path = std::env::temp_dir().join("nfm-landing-tick-phase.csv");
    let mut out = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
    writeln!(
        out,
        "pose,speed,phase,initial_y,mode,hz,{}",
        matrix_metrics::METRIC_HEADER
    )
    .unwrap();
    for pose in [0, 2, 4, 7] {
        for incoming in [80.0, 220.0] {
            for phase in 0..20 {
                for (mode, hz) in [
                    ("source", 21),
                    ("experimental", 21),
                    ("experimental", 60),
                    ("experimental", 120),
                    ("experimental", 240),
                ] {
                    let rate = if mode == "source" {
                        1100.0 / 53.0
                    } else {
                        f64::from(hz)
                    };
                    let elapsed = (1100.0 / 53.0) / rate;
                    let gap = incoming * elapsed * (f64::from(phase) + 0.5) / 20.0;
                    let mut case = selected_case(&cases, pose, 0).clone();
                    case.descent = (incoming - 7.0 * elapsed) as f32;
                    case.forward = 282.0;
                    let mut sim = simulation(&case, hz, mode == "experimental");
                    let mut start = sim.snapshot();
                    let heights = matrix_metrics::support_heights(
                        &start.cars[0],
                        crate::car::BUILTIN_SPECS[0].flipy,
                    );
                    let actual_gap = 250.0 - heights.into_iter().fold(f64::NEG_INFINITY, f64::max);
                    let y = f64::from(start.cars[0].body.y) + actual_gap - gap;
                    start.cars[0].body.y = (if mode == "source" { y.floor() } else { y }) as f32;
                    sim.restore(&start);
                    let mut metrics = matrix_metrics::Metrics::default();
                    for tick in 1..=hz * 3 {
                        let before = sim.snapshot().cars.remove(0);
                        sim.world
                            .get_mut::<VehiclePhysics>(sim.entities[0])
                            .unwrap()
                            .power = 98.0;
                        if mode == "source" {
                            sim.step_legacy_reference([Input::NEUTRAL]);
                        } else {
                            sim.step([Input::NEUTRAL]);
                        }
                        let after = sim.snapshot().cars.remove(0);
                        metrics.observe(
                            &matrix_metrics::Sample::new(
                                &before,
                                crate::car::BUILTIN_SPECS[0].flipy,
                            ),
                            &matrix_metrics::Sample::new(
                                &after,
                                crate::car::BUILTIN_SPECS[0].flipy,
                            ),
                            tick,
                            rate,
                            case.plane(),
                            &[case.plane()],
                        );
                    }
                    writeln!(
                        out,
                        "{pose},{incoming},{phase},{:.9},{mode},{rate:.9},{}",
                        start.cars[0].body.y,
                        metrics.fields().join(",")
                    )
                    .unwrap();
                }
            }
        }
    }
    println!("{}", path.display());
}

#[test]
fn a_departing_rebound_does_not_receive_grip_from_the_previous_contact() {
    let cases = matrix_metrics::Case::all();
    for raised in [false, true] {
        for hz in [20, 21, 60, 120, 240] {
            let mut case = selected_case(&cases, 0, 0).clone();
            case.surface = if raised { 4 } else { 0 };
            case.descent = 220.0;
            case.forward = 282.0;
            let mut sim = simulation(&case, hz, true);
            let mut start = sim.snapshot();
            start.cars[0].body.x = 0.0;
            if raised {
                start.cars[0].body.y -= 550.0;
            }
            sim.restore(&start);
            for _ in 0..hz {
                sim.step([Input::NEUTRAL]);
                let car = &sim.snapshot().cars[0];
                if car.physics.mtouch
                    && car.physics.wtouch
                    && car.physics.scy.iter().all(|v| *v < 0.0)
                {
                    break;
                }
            }
            let impact = sim.snapshot();
            assert!(impact.cars[0].physics.mtouch && impact.cars[0].physics.wtouch);
            assert!(impact.cars[0].physics.scy.iter().all(|v| *v < 0.0));
            let trace = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
            let after = sim.snapshot();
            let free = trace.iter().find(|s| s.stage == "free").unwrap();
            let grip = trace.iter().find(|s| s.stage == "collision").unwrap();
            assert_eq!(
                free.velocity, grip.velocity,
                "{hz} Hz raised={raised}: unsupported tyre grip absorbed rebound momentum"
            );
            // The retained source skin can recapture a small rebound; grip
            // eligibility and exact replay remain independent contracts.
            sim.restore(&impact);
            sim.step([Input::NEUTRAL]);
            assert_eq!(sim.snapshot(), after);
        }
    }
}

#[test]
#[allow(
    clippy::cast_possible_truncation,
    reason = "Install the independently measured plane clearance in runtime coordinates"
)]
fn leaving_a_sloped_support_does_not_apply_grip_inside_the_contact_margin() {
    let cases = matrix_metrics::Case::all();
    for hz in [20, 21, 60, 120, 240] {
        let mut case = selected_case(&cases, 0, 0).clone();
        case.surface = 3;
        let mut sim = simulation(&case, hz, true);
        let mut start = sim.snapshot();
        let car = &mut start.cars[0];
        car.body.x = 0.0;
        car.body.z = 0.0;
        car.body.y = -300.0;
        car.physics.pzy = 15.0;
        car.body.zy = 15.0;
        let points = matrix_metrics::support_points(car, crate::car::BUILTIN_SPECS[0].flipy);
        let clearance = case.plane().normal_clearance(points[0]);
        car.body.y += (clearance / f64::from(crate::legacy_physics::cos(15.0))) as f32;
        car.physics.scy = [-80.0; 4];
        car.physics.scx = [0.0; 4];
        car.physics.scz = [0.0; 4];
        car.physics.speed = 0.0;
        car.physics.mtouch = true;
        car.physics.wtouch = true;
        sim.restore(&start);
        let trace = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
        let free = trace.iter().find(|s| s.stage == "free").unwrap();
        let grip = trace.iter().find(|s| s.stage == "collision").unwrap();
        assert_eq!(
            free.velocity, grip.velocity,
            "{hz} Hz: slope margin applied grip to a departing car"
        );
        let after = sim.snapshot();
        assert!(after.cars[0].body.y < start.cars[0].body.y);
        sim.restore(&start);
        sim.step([Input::NEUTRAL]);
        assert_eq!(sim.snapshot(), after);
    }
}

#[test]
fn a_fresh_floor_crossing_cannot_be_resolved_as_a_separating_repair() {
    let cases = matrix_metrics::Case::all();
    let mut case = selected_case(&cases, 7, 0).clone();
    case.descent = 220.0;
    case.forward = 282.0;
    let mut sim = simulation(&case, 120, true);
    let mut contacted = false;
    for tick in 1..=72 {
        let before = sim.snapshot();
        let phases = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
        let after = sim.snapshot();
        let stage = |name| phases.iter().find(|s| s.stage == name).unwrap();
        let entry = stage("entry");
        let free = stage("free");
        let incoming = stage("collision");
        let projected = stage("projected");
        let corrected: Vec<_> = (0..4)
            .filter(|&k| free.points[1][k].to_bits() != projected.points[1][k].to_bits())
            .collect();
        contacted |= after.cars[0].physics.wtouch;
        if let [k] = corrected[..]
            && entry.points[1][k] < 250.0
            && free.points[1][k] > 250.0
        {
            sim.restore(&before);
            sim.step([Input::NEUTRAL]);
            assert_eq!(sim.snapshot(), after, "floor crossing must replay exactly");
            let impulse = projected.velocity.iter().sum::<f32>() / 4.0
                - incoming.velocity.iter().sum::<f32>() / 4.0;
            // An actual new downward crossing needs a reaction. A future fix
            // may remove this false crossing instead; no height/angle is fitted.
            assert!(
                impulse < 0.0,
                "tick {tick} wheel {k}: fresh downward floor crossing {:.3} -> {:.3} cm uses stored upward rate {:.3} and produces no rebound impulse; contact instead turns roll {:.3} -> {:.3} degrees",
                entry.points[1][k],
                free.points[1][k],
                incoming.velocity[k],
                projected.pose[0],
                stage("aligned").pose[0]
            );
        }
    }
    assert!(contacted, "the reproduction must reach the floor");
}

#[test]
fn a_banked_rebound_obeys_the_authored_free_rate_in_weak_and_compressed_states() {
    let cases = matrix_metrics::Case::all();
    let mut case = selected_case(&cases, 1, 0).clone();
    case.descent = 220.0;
    case.forward = 282.0;
    for hz in [60, 120, 240] {
        let mut sim = simulation(&case, hz, true);
        let h = LEGACY_UPDATES_PER_SECOND / hz as f32;
        // Retain an explicit weak-branch control. The evolved rebound below
        // can legitimately enter compression when contact changes its rates.
        let mut weak = sim.snapshot();
        weak.cars[0].body.y -= 1000.0;
        weak.cars[0].physics.wtouch = false;
        weak.cars[0].physics.mtouch = false;
        let dx = (weak.cars[0].body.geometry.keyx[1] - weak.cars[0].body.geometry.keyx[0]) as f32;
        weak.cars[0].physics.scy = [
            -60.0,
            -60.0 + 5.0 * dx.signum(),
            -60.0,
            -60.0 + 5.0 * dx.signum(),
        ];
        sim.restore(&weak);
        sim.step([Input::NEUTRAL]);
        let weak_turn = delta(weak.cars[0].physics.pxy, sim.snapshot().cars[0].physics.pxy);
        assert!((weak_turn.abs() - h).abs() < 0.001);
        sim = simulation(&case, hz, true);
        let mut impacted = false;
        let mut observed = 0;
        for _ in 0..hz / 5 {
            let before = sim.snapshot();
            sim.step([Input::NEUTRAL]);
            let after = sim.snapshot();
            impacted |= after.cars[0].physics.wtouch;
            let previous = &before.cars[0];
            let next = &after.cars[0];
            if impacted && !previous.physics.wtouch && !next.physics.wtouch {
                // Independently evaluate the authored-unit virtual chord. Do
                // not assume all later states stay in the one-degree branch:
                // genuine pair compression can produce a larger authored rate.
                let geometry = previous.body.geometry;
                let dx = f64::from(geometry.keyx[1] - geometry.keyx[0]);
                let span = f64::from(geometry.keyx[0].abs() + geometry.keyx[1].abs());
                let dy = dx
                    * f64::from(previous.physics.pxy).to_radians().sin()
                    * f64::from(previous.physics.pzy).to_radians().cos();
                let relative =
                    f64::from(previous.physics.scy[1]) - f64::from(previous.physics.scy[0]);
                let ratio_squared = 1.0
                    + (2.0 * dy * relative + relative * relative * f64::from(h)) / (span * span);
                let strong = ratio_squared.clamp(0.0, 1.0).sqrt().acos().to_degrees();
                let weak = 1.0;
                let expected = relative.signum() * strong.max(weak) * f64::from(h);
                let turn = f64::from(delta(previous.physics.pxy, next.physics.pxy));
                assert!(
                    (turn - expected).abs() < 0.001,
                    "{hz} Hz: contact-free rebound turned {turn} degrees, expected {expected} in {h} authored updates; roll {} -> {}, wheel rates {:?} -> {:?}",
                    previous.physics.pxy,
                    next.physics.pxy,
                    previous.physics.scy,
                    next.physics.scy,
                );
                sim.restore(&before);
                sim.step([Input::NEUTRAL]);
                assert_eq!(sim.snapshot(), after, "free rebound must replay exactly");
                observed += 1;
            }
        }
        assert!(observed > 0, "{hz} Hz: no free rebound was exercised");
    }
}

#[test]
#[ignore = "first-update comparison from a shared source-generated combined-angle landing"]
fn report_combined_landing_first_update() {
    let definition = contacts::definition();
    let initial = contacts::before_contact(&definition, 40.0, 20.0);
    for (name, step) in [
        ("source", Step::SOURCE),
        ("source_same_contact_phase21", Step::SOURCE),
        ("baseline21", Step::at(21)),
        ("default21", Step::at(21).with_experimental_scaling(true)),
        ("default120", Step::at(120).with_experimental_scaling(true)),
    ] {
        let mut sim = Simulation::from_definition(&definition);
        let mut start = initial.clone();
        if name == "source_same_contact_phase21" {
            let h = Step::at(21).authored_dt;
            let velocity = start.cars[0].physics.scy.iter().sum::<f32>() / 4.0;
            // Diagnostic only: align the free endpoint to isolate the contact
            // set from the different duration of one source / 21 Hz update.
            start.cars[0].body.y += (velocity + 7.0 * h) * h - (velocity + 7.0);
        }
        sim.restore(&start);
        let mut angles = Vec::new();
        let phases = contact_trace::capture(|| {
            angles = contact_trace::capture_alignment(|| {
                sim.step_with_timing(&[Input::NEUTRAL], step);
            });
        });
        for phase in phases {
            println!("FIRST_UPDATE,{name},{}", phase.row(1));
        }
        for angle in angles {
            println!("FIRST_ANGLE,{name},{angle:?}");
        }
    }
}

#[test]
fn oblique_floor_landings_do_not_rebury_repaired_anchors_and_replay_exactly() {
    let cases = matrix_metrics::Case::all();
    for hz in [21, 60, 120, 240] {
        for descent in [220.0, 600.0] {
            let mut case = selected_case(&cases, 7, 0).clone();
            case.descent = descent;
            let mut sim = simulation(&case, hz, true);
            let mut repaired = false;
            for _ in 0..hz / 2 {
                let before = sim.snapshot();
                let phases = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
                let after = sim.snapshot();
                let Some(raw) = phases.iter().find(|p| p.stage == "before_floor_repair") else {
                    continue;
                };
                let rebuilt = phases.iter().find(|p| p.stage == "reconstructed").unwrap();
                contact_trace::assert_floor_repair(&phases);
                let deepest = rebuilt.points[1]
                    .into_iter()
                    .fold(f32::NEG_INFINITY, f32::max);
                let roundoff = 16.0 * f32::EPSILON * (rebuilt.origin[1].abs() + 500.0);
                assert!(
                    deepest <= 250.0 + roundoff,
                    "{hz} Hz descent={descent}: {deepest}"
                );
                if !repaired && raw.points[1].iter().any(|&y| y > 250.01) {
                    sim.restore(&before);
                    sim.step([Input::NEUTRAL]);
                    assert_eq!(sim.snapshot(), after);
                    repaired = true;
                }
            }
            assert!(
                repaired,
                "exercise actual reconstruction overlap and replay it"
            );
        }
    }
}
