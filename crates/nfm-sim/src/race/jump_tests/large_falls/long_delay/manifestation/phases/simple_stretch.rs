//! Matched contact approaches: compression, current stretch and minimal stretch.
use super::*;
use contact_trace::simple_stretch;

#[test]
#[ignore = "compare the minimal mirrored curve from identical pre-contact snapshots"]
fn report_simple_stretch_landings() {
    let mut csv = String::from(
        "case,hz,policy,last_initial_ms,mean_channel_rises,peak_rise_cm,initial_roll_travel,initial_pitch_travel,max_roll_step,max_pitch_step\n",
    );
    let mut timeline = String::from("case,hz,policy,tick,center,roll,pitch,v0,v1,v2,v3,contact\n");
    for (name, case) in landing_cases() {
        for base in [MODES[3], MODES[4]] {
            let (_, states) = rust_samples(case, base);
            let first = states
                .iter()
                .position(|s| s.cars[0].physics.wtouch)
                .unwrap();
            let start = &states[first - 1];
            for (label, rotation, simple) in [
                ("compression", WheelRotation::Compression, None),
                (
                    "current-stretch",
                    WheelRotation::CompressionWithStretch,
                    None,
                ),
                (
                    "simple-stretch",
                    WheelRotation::CompressionWithStretch,
                    Some(contact_trace::simple_stretch::Curve::Mirrored),
                ),
                (
                    "simple-reciprocal",
                    WheelRotation::CompressionWithStretch,
                    Some(contact_trace::simple_stretch::Curve::Reciprocal),
                ),
            ] {
                let mode = Mode { rotation, ..base };
                let mut sim = rotation::simulation_with_rotation(
                    mode.hz,
                    mode.fixes,
                    mode.scaling,
                    rotation,
                    case,
                );
                sim.restore(start);
                let run = || collect_samples(sim, mode).0;
                let samples = if let Some(curve) = simple {
                    simple_stretch::with_curve(curve, run)
                } else {
                    run()
                };
                let (delay, rises, peak) = super::residual::wave_metrics(&samples, mode.rate());
                let first = samples.iter().position(|s| s.contact).unwrap();
                let mut initial = Travel::default();
                let mut maximum = [0.0_f64; 2];
                for i in first..samples.len() {
                    if i < first + window_steps(mode) {
                        initial.add(samples[i - 1], samples[i]);
                    }
                    for (axis, max) in maximum.iter_mut().enumerate() {
                        *max = max.max(
                            difference(samples[i - 1].physical[axis], samples[i].physical[axis])
                                .abs(),
                        );
                    }
                }
                let delay = delay.map_or(String::new(), |v| v.to_string());
                writeln!(
                    csv,
                    "{name},{},{label},{delay},{rises},{peak},{},{},{},{}",
                    mode.hz, initial.physical[0], initial.physical[1], maximum[0], maximum[1]
                )
                .unwrap();
                for s in samples {
                    writeln!(
                        timeline,
                        "{name},{},{label},{},{},{},{},{},{},{},{},{}",
                        mode.hz,
                        s.tick,
                        s.center,
                        s.physical[0],
                        s.physical[1],
                        s.velocity[0],
                        s.velocity[1],
                        s.velocity[2],
                        s.velocity[3],
                        s.contact
                    )
                    .unwrap();
                }
            }
        }
    }
    let dir = std::env::temp_dir();
    fs::write(dir.join("nfm-simple-stretch-landings.csv"), csv).unwrap();
    fs::write(dir.join("nfm-simple-stretch-timeline.csv"), timeline).unwrap();
}

#[test]
#[ignore = "coarse strength sweep from matched approaches; no strength is selected automatically"]
fn report_stretch_strength_landings() {
    strength_landings("nfm-stretch-strength-landings.csv");
}

#[test]
#[ignore = "same matched strength sweep restricted to opposing outgoing pairs"]
fn report_opposing_stretch_landings() {
    simple_stretch::with_opposing_pairs(|| strength_landings("nfm-opposing-stretch-landings.csv"));
}

fn strength_landings(output: &str) {
    let mut csv = String::from(
        "case,hz,policy,strength,last_initial_ms,mean_channel_rises,initial_roll_travel,initial_pitch_travel\n",
    );
    for (name, case) in landing_cases() {
        for hz in [21, 60, 120, 240] {
            let base = Mode { hz, ..MODES[4] };
            let (_, states) = rust_samples(case, base);
            let first = states
                .iter()
                .position(|s| s.cars[0].physics.wtouch)
                .unwrap();
            let start = &states[first - 1];
            for (label, curve) in [
                ("current", None),
                ("mirror", Some(simple_stretch::Curve::Mirrored)),
                ("reciprocal", Some(simple_stretch::Curve::Reciprocal)),
            ] {
                for strength in simple_stretch::STRENGTHS {
                    let mode = Mode {
                        rotation: WheelRotation::CompressionWithStretch,
                        ..base
                    };
                    let mut sim = rotation::simulation_with_rotation(
                        hz,
                        mode.fixes,
                        mode.scaling,
                        mode.rotation,
                        case,
                    );
                    sim.restore(start);
                    let run = || collect_samples(sim, mode).0;
                    let samples = simple_stretch::with_strength(strength, || {
                        if let Some(curve) = curve {
                            simple_stretch::with_curve(curve, run)
                        } else {
                            run()
                        }
                    });
                    let (delay, rises, _) = super::residual::wave_metrics(&samples, mode.rate());
                    let first = samples.iter().position(|s| s.contact).unwrap();
                    let mut travel = Travel::default();
                    for i in first..(first + window_steps(mode)).min(samples.len()) {
                        travel.add(samples[i - 1], samples[i]);
                    }
                    let delay = delay.map_or(String::new(), |v| v.to_string());
                    writeln!(
                        csv,
                        "{name},{hz},{label},{strength},{delay},{rises},{},{}",
                        travel.physical[0], travel.physical[1]
                    )
                    .unwrap();
                }
            }
        }
    }
    fs::write(std::env::temp_dir().join(output), csv).unwrap();
}

#[test]
fn zero_stretch_strength_replays_compression_snapshots_exactly() {
    for (_, case) in selected() {
        for mode in [MODES[3], MODES[4]] {
            let (expected, states) = rust_samples(case, mode);
            for curve in [
                None,
                Some(simple_stretch::Curve::Mirrored),
                Some(simple_stretch::Curve::Reciprocal),
            ] {
                let changed = Mode {
                    rotation: WheelRotation::CompressionWithStretch,
                    ..mode
                };
                let mut sim = rotation::simulation_with_rotation(
                    mode.hz,
                    mode.fixes,
                    mode.scaling,
                    changed.rotation,
                    case,
                );
                sim.restore(&states[0]);
                let run = || collect_samples(sim, changed);
                let (_, actual) = simple_stretch::with_strength(0.0, || {
                    if let Some(curve) = curve {
                        simple_stretch::with_curve(curve, run)
                    } else {
                        run()
                    }
                });
                assert_eq!(
                    actual, states,
                    "zero strength must preserve full snapshots, not only measured angles"
                );
                assert_eq!(expected.len(), actual.len());
            }
        }
    }
}

#[test]
fn opposing_stretch_leaves_an_all_rising_update_identical_to_compression() {
    for (_, case) in selected() {
        let mode = MODES[4];
        let (_, states) = rust_samples(case, mode);
        let mut checked = false;
        for before in states {
            let mut original = rotation::simulation(mode.hz, mode.fixes, mode.scaling, case);
            original.restore(&before);
            let phases = contact_trace::capture(|| advance(&mut original, mode));
            let outgoing = phases.iter().find(|p| p.stage == "projected").unwrap();
            if !outgoing.velocity.into_iter().all(|v| v < 0.0) {
                continue;
            }
            let changed = Mode {
                rotation: WheelRotation::CompressionWithStretch,
                ..mode
            };
            let mut candidate = rotation::simulation_with_rotation(
                changed.hz,
                changed.fixes,
                changed.scaling,
                changed.rotation,
                case,
            );
            candidate.restore(&before);
            simple_stretch::with_opposing_pairs(|| advance(&mut candidate, changed));
            assert_eq!(candidate.snapshot(), original.snapshot());
            checked = true;
            break;
        }
        assert!(
            checked,
            "each saved case must reach a real all-upward update"
        );
    }
}
