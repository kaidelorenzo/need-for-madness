//! Counterfactual shared-translation gate. This never enables a runtime option.
use super::*;
use contact_trace::{Sample, translation_gate};

struct Run {
    samples: Vec<Observation>,
    withheld: Vec<f32>,
    lowest_anchor: Vec<f32>,
}
fn phase<'a>(samples: &'a [Sample], stage: &str) -> &'a Sample {
    samples.iter().find(|s| s.stage == stage).unwrap()
}
fn run(case: Case, mode: Mode, start: &Snapshot, gated: bool) -> Run {
    let mut sim =
        rotation::simulation_with_rotation(mode.hz, mode.fixes, mode.scaling, mode.rotation, case);
    sim.restore(start);
    let mut result = Run {
        samples: vec![observation(start, [0.0; 2])],
        withheld: vec![0.0],
        lowest_anchor: vec![f32::NEG_INFINITY],
    };
    let mut advance_all = || {
        for _ in start.frame..mode.frames() {
            let trace = contact_trace::capture(|| advance(&mut sim, mode));
            let withheld = if gated {
                mean(phase(&trace, "free").points[1])
                    - mean(phase(&trace, "ungated_prediction").points[1])
            } else {
                0.0
            };
            result.withheld.push(withheld);
            result.lowest_anchor.push(
                phase(&trace, "reconstructed").points[1]
                    .into_iter()
                    .fold(f32::NEG_INFINITY, f32::max),
            );
            result.samples.push(observation(&sim.snapshot(), [0.0; 2]));
        }
    };
    if gated {
        translation_gate::with_enabled(advance_all);
    } else {
        advance_all();
    }
    result
}
fn last_initial(samples: &[Observation]) -> Option<usize> {
    let first = samples.iter().position(|s| s.contact)?;
    let mut seen = [false; 4];
    (first..samples.len()).find(|&i| {
        for (seen, v) in seen.iter_mut().zip(samples[i].velocity) {
            *seen |= v < 0.0;
        }
        seen.into_iter().all(|v| v)
    })
}
fn delay(samples: &[Observation], i: Option<usize>, rate: f64) -> String {
    i.map_or(String::new(), |i| {
        let first = samples.iter().position(|s| s.contact).unwrap();
        (f64::from(samples[i].tick - samples[first].tick) * 1000.0 / rate).to_string()
    })
}
fn report_row(name: &str, mode: Mode, label: &str, run: &Run) -> String {
    let samples = &run.samples;
    let first = samples.iter().position(|s| s.contact).unwrap();
    let last = last_initial(samples);
    let all_up = (first..samples.len()).find(|&i| samples[i].velocity.into_iter().all(|v| v < 0.0));
    // Observe the first-reflection interval plus two authored updates. This is
    // a measurement boundary only; neither the gate nor simulation uses it.
    let end = last.map_or(samples.len(), |i| {
        (i + window_steps(mode) + 1).min(samples.len())
    });
    let mut travel = Travel::default();
    let mut rising = false;
    let mut body_rises = 0;
    let mut premature_rises = 0;
    let mut held = 0;
    let mut longest_hold = 0;
    let mut max_release_change = 0.0_f64;
    let mut previous_speed = 0.0_f64;
    for i in first..end {
        travel.add(samples[i - 1], samples[i]);
        let displacement = samples[i - 1].center - samples[i].center;
        // Resolve direction above sub-millimetre coordinate roundoff. This
        // tolerance is an observer convention, not a gate/physics threshold.
        let up = displacement > 0.001;
        if up && !rising {
            body_rises += 1;
        }
        rising = up;
        premature_rises += usize::from(up && all_up.is_none_or(|last| i < last));
    }
    // Measure the largest actual upward excursion through the first detached
    // rebound, rather than calling the next 100 ms the bounce's apex.
    let mut detached = false;
    let rebound_end = last.map_or(samples.len(), |last| {
        ((last + 1)..samples.len())
            .find(|&i| {
                if !samples[i].contact {
                    detached = true;
                }
                detached && samples[i].contact
            })
            .unwrap_or(samples.len())
    });
    for i in first..rebound_end {
        let displacement = samples[i - 1].center - samples[i].center;
        let speed = f64::from(displacement) * mode.rate();
        if run.withheld[i] > 0.001 {
            held += 1;
            longest_hold = longest_hold.max(held);
        } else {
            if held > 0 {
                max_release_change = max_release_change.max((speed - previous_speed).abs());
            }
            held = 0;
        }
        previous_speed = speed;
    }
    let mut bottom = samples[first].center;
    let mut peak = 0.0_f32;
    for sample in &samples[first..rebound_end] {
        bottom = bottom.max(sample.center);
        peak = peak.max(bottom - sample.center);
    }
    let max_overlap = run.lowest_anchor[first..rebound_end]
        .iter()
        .map(|y| y - 250.0)
        .fold(0.0_f32, f32::max);
    let held_steps = run.withheld[..rebound_end]
        .iter()
        .filter(|&&d| d > 0.001)
        .count();
    let max_withheld = run.withheld[..rebound_end]
        .iter()
        .copied()
        .fold(0.0_f32, f32::max);
    let held_after_last = last.map_or(0, |last| {
        run.withheld[(last + 1)..rebound_end]
            .iter()
            .filter(|&&d| d > 0.001)
            .count()
    });
    format!(
        "{name},{},{label},{},{},{body_rises},{premature_rises},{peak},{},{},{held_steps},{},{max_withheld},{max_release_change},{max_overlap},{held_after_last}\n",
        mode.hz,
        delay(samples, last, mode.rate()),
        delay(samples, all_up, mode.rate()),
        travel.physical[0],
        travel.physical[1],
        f64::from(longest_hold) * 1000.0 / mode.rate(),
    )
}
fn cases() -> Vec<(&'static str, Case)> {
    let mut cases = selected().to_vec();
    let base = cases[1].1;
    for (name, roll, pitch, spread) in [
        ("flat", 0.0, 0.0, 0.0),
        ("near-flat", 0.0, 5.0, 0.0),
        ("pitch55", 0.0, 55.0, 0.0),
        ("side", 65.0, 0.0, 0.0),
        ("inverted", 175.0, 0.0, 0.0),
        ("combined-uniform", 20.0, 65.0, 0.0),
    ] {
        cases.push((
            name,
            Case {
                roll,
                pitch,
                spread,
                ..base
            },
        ));
    }
    cases
}

#[test]
#[ignore = "matched-approach common-translation gate, with original wheel channels and no stretch"]
fn report_partial_upward_translation_gate() {
    let mut csv = String::from(
        "case,hz,policy,last_initial_ms,all_up_ms,body_rises,up_steps_before_all_up,first_rebound_excursion_cm,roll_travel,pitch_travel,held_steps,longest_hold_ms,max_withheld_cm,max_release_speed_change_cm_s,max_anchor_overlap_cm,held_after_last\n",
    );
    let mut timeline =
        String::from("case,hz,policy,tick,center,roll,pitch,v0,v1,v2,v3,contact,withheld_cm\n");
    for (name, case) in cases() {
        for mode in [MODES[3], MODES[4]] {
            let (_, states) = rust_samples(case, mode);
            let first = states
                .iter()
                .position(|s| s.cars[0].physics.wtouch)
                .unwrap();
            let start = &states[first - 1];
            for (label, rotation, gated) in [
                ("compression", WheelRotation::Compression, false),
                ("translation-gate", WheelRotation::Compression, true),
                ("stretch", WheelRotation::CompressionWithStretch, false),
            ] {
                let result = run(case, Mode { rotation, ..mode }, start, gated);
                let row = report_row(name, mode, label, &result);
                print!("TRANSLATION_GATE {row}");
                csv.push_str(&row);
                for (s, withheld) in result.samples.iter().zip(result.withheld) {
                    writeln!(
                        timeline,
                        "{name},{},{label},{},{},{},{},{},{},{},{},{},{withheld}",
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
    fs::write(dir.join("nfm-translation-gate.csv"), csv).unwrap();
    fs::write(dir.join("nfm-translation-gate-timeline.csv"), timeline).unwrap();
}

#[test]
fn partial_upward_translation_preserves_one_step_channels_and_relative_prediction() {
    let case = selected()[1].1;
    let mode = MODES[4];
    let (saved, _) = super::residual::saved_cancellation(case, mode);
    let mut plain = rotation::simulation(mode.hz, mode.fixes, mode.scaling, case);
    let mut gated = rotation::simulation(mode.hz, mode.fixes, mode.scaling, case);
    plain.restore(&saved);
    gated.restore(&saved);
    let a = contact_trace::capture(|| advance(&mut plain, mode));
    let b = translation_gate::with_enabled(|| contact_trace::capture(|| advance(&mut gated, mode)));
    let free = phase(&a, "free");
    let changed = phase(&b, "free");
    assert_eq!(free.velocity, changed.velocity);
    assert_eq!(free.forward_velocity, changed.forward_velocity);
    assert_eq!(free.lateral_velocity, changed.lateral_velocity);
    let before = phase(&b, "probe_start");
    assert!(mean(free.points[1]) < mean(before.points[1]));
    assert!((mean(changed.points[1]) - mean(before.points[1])).abs() < 0.001);
    for i in 0..4 {
        for j in 0..4 {
            let old = free.points[1][i] - free.points[1][j];
            let new = changed.points[1][i] - changed.points[1][j];
            assert!((old - new).abs() < 0.001);
        }
    }
}

#[test]
#[ignore = "measure whether the proposed sign gate can suppress an unsupported ascent"]
fn report_partial_upward_translation_free_flight() {
    let case = selected()[1].1;
    let mode = MODES[4];
    let (mut start, _) = super::residual::saved_cancellation(case, mode);
    // Keep exactly the existing rates, but remove current/nearby support.
    // This deliberately retains the history which produced those rates.
    start.cars[0].body.y -= 16384.0;
    let mut csv =
        String::from("policy,contact_steps,held_steps,all_up_steps,peak_rise_cm,longest_hold_ms\n");
    for (label, gated) in [("compression", false), ("translation-gate", true)] {
        let result = run(case, mode, &start, gated);
        let mut longest = 0;
        let mut held = 0;
        for &withheld in &result.withheld {
            held = if withheld > 0.001 { held + 1 } else { 0 };
            longest = longest.max(held);
        }
        let rise = result
            .samples
            .iter()
            .map(|s| result.samples[0].center - s.center)
            .fold(0.0_f32, f32::max);
        let contacts = result.samples.iter().filter(|s| s.contact).count();
        assert_eq!(
            contacts, 0,
            "translated control must stay clear of the floor"
        );
        let all_up = result
            .samples
            .iter()
            .filter(|s| s.velocity.into_iter().all(|v| v < 0.0))
            .count();
        let held = result.withheld.iter().filter(|&&d| d > 0.001).count();
        writeln!(
            csv,
            "{label},{contacts},{held},{all_up},{rise},{}",
            f64::from(longest) * 1000.0 / mode.rate()
        )
        .unwrap();
    }
    fs::write(
        std::env::temp_dir().join("nfm-translation-gate-free-flight.csv"),
        csv,
    )
    .unwrap();
}
