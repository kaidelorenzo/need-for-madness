//! Longer history/reset controls; body pose still reconstructs every tick.
use super::*;
use contact_trace::probe_history::{self, Policy};

fn measure(
    name: &str,
    label: &str,
    samples: &[Observation],
    history: &[probe_history::Sample],
    hz: u32,
    pending: bool,
) -> String {
    assert_eq!(history.len() + 1, samples.len());
    let first = samples.iter().position(|s| s.contact);
    let last = (0..4)
        .map(|k| samples.iter().position(|s| s.velocity[k] < 0.0))
        .collect::<Option<Vec<_>>>()
        .and_then(|v| v.into_iter().max());
    let end_of_wave = last.unwrap_or(samples.len() - 1);
    let mut rises = u32::from(mean(samples[0].velocity) < 0.0);
    let mut at_up = (rises > 0).then_some(samples[0].center);
    let mut peak = 0.0_f32;
    for (i, pair) in samples.windows(2).enumerate() {
        if i < end_of_wave && mean(pair[0].velocity) >= 0.0 && mean(pair[1].velocity) < 0.0 {
            rises += 1;
            at_up.get_or_insert(pair[1].center);
        }
        if let Some(y) = at_up {
            peak = peak.max(y - pair[1].center);
        }
    }
    let first_window = if pending { Some(1) } else { first };
    let mut travel = Travel::default();
    if let Some(first) = first_window {
        for i in first.max(1)..(first + usize::try_from(hz / 10).unwrap()).min(samples.len()) {
            travel.add(samples[i - 1], samples[i]);
        }
    }
    let max_step = samples
        .windows(2)
        .flat_map(|w| (0..2).map(move |a| difference(w[0].physical[a], w[1].physical[a]).abs()))
        .fold(0.0, f64::max);
    let elapsed = |index: Option<usize>| {
        index.map_or(String::new(), |i| {
            (f64::from(samples[i].tick - samples[0].tick) * 1000.0 / f64::from(hz)).to_string()
        })
    };
    let reset = history.iter().map(|h| h.reset).fold(0.0, f64::max);
    let residual = history.iter().map(|h| h.residual).fold(0.0, f64::max);
    let applied = history.iter().map(|h| h.applied).fold(0.0, f64::max);
    format!(
        "{name},{label},{},{},{rises},{peak},{},{},{max_step},{reset},{residual},{applied}\n",
        elapsed(first),
        elapsed(last),
        travel.physical[0],
        travel.physical[1]
    )
}

#[test]
#[ignore = "longer probe-history/reset clocks; phase variation is measured rather than required to match"]
fn report_probe_history_lifetimes() {
    let mode = MODES[4];
    let mut csv = String::from(
        "case,policy,first_contact_ms,last_initial_ms,mean_channel_rises,peak_rise_cm,initial_roll_travel,initial_pitch_travel,max_angle_step,max_probe_reset_cm,max_residual_cm,max_applied_cm\n",
    );
    let mut timeline = String::from(
        "case,policy,tick,center,roll,pitch,v0,v1,v2,v3,contact,applied_cm,reset_cm,residual_cm\n",
    );
    for (name, case) in landing_cases() {
        for pending in [false, true] {
            if pending && name != "combined75" && name != "high2000" {
                continue;
            }
            let name = if pending {
                format!("{name}-pending")
            } else {
                name.to_owned()
            };
            let initial = if pending {
                super::residual::saved_cancellation(case, mode).0
            } else {
                rotation::simulation(mode.hz, mode.fixes, mode.scaling, case).snapshot()
            };
            for (label, policy) in probe_history::policies() {
                let mut sim = rotation::simulation(mode.hz, mode.fixes, mode.scaling, case);
                sim.restore(&initial);
                let ((samples, _), history) =
                    probe_history::with_policy(policy, || collect_samples(sim, mode));
                csv.push_str(&measure(
                    &name, &label, &samples, &history, mode.hz, pending,
                ));
                for (sample, h) in samples.iter().skip(1).zip(history) {
                    assert_eq!(h.tick, sample.tick - initial.frame - 1);
                    writeln!(
                        timeline,
                        "{name},{label},{},{},{},{},{},{},{},{},{},{},{},{}",
                        sample.tick,
                        sample.center,
                        sample.physical[0],
                        sample.physical[1],
                        sample.velocity[0],
                        sample.velocity[1],
                        sample.velocity[2],
                        sample.velocity[3],
                        sample.contact,
                        h.applied,
                        h.reset,
                        h.residual
                    )
                    .unwrap();
                }
            }
        }
    }
    let dir = std::env::temp_dir();
    fs::write(dir.join("nfm-probe-history-landings.csv"), csv).unwrap();
    fs::write(dir.join("nfm-probe-history-timeline.csv"), timeline).unwrap();
}

#[test]
fn probe_history_every_tick_reset_preserves_compression_snapshots() {
    let mode = MODES[4];
    for (_, case) in selected() {
        let expected = rust_samples(case, mode).1;
        for policy in [
            Policy::Periodic {
                interval: 1,
                phase: 0,
            },
            // A whole authored relaxation step must discard exactly as much
            // history as source regeneration, independently of the replay rate.
            Policy::Relaxed { elapsed: 1.0 },
        ] {
            let (actual, history) =
                probe_history::with_policy(policy, || rust_samples(case, mode).1);
            assert_eq!(actual, expected);
            assert_eq!(history.len(), usize::try_from(mode.frames()).unwrap());
            assert!(history.iter().all(|h| h.applied.abs() < f64::EPSILON));
        }
    }
}

#[test]
#[ignore = "unsupported mixed-channel control: body/probe separation without ground responses"]
fn report_probe_history_unsupported_flight() {
    unsupported_flight(
        probe_history::Component::All,
        "nfm-probe-history-flight.csv",
    );
}

fn unsupported_flight(component: probe_history::Component, output: &str) {
    let mode = MODES[4];
    let case = selected()[2].1;
    let (mut start, _) = super::residual::saved_cancellation(case, mode);
    start.cars[0].body.y -= 16384.0;
    let mut csv = String::from(
        "policy,contact_steps,max_probe_reset_cm,max_residual_cm,max_applied_cm,max_origin_difference_cm,max_angle_difference\n",
    );
    let mut baseline = rotation::simulation(mode.hz, mode.fixes, mode.scaling, case);
    baseline.restore(&start);
    let baseline: Vec<_> = (0..mode.hz)
        .map(|_| {
            advance(&mut baseline, mode);
            baseline.snapshot()
        })
        .collect();
    for (label, policy) in component_policies(mode.hz) {
        let mut sim = rotation::simulation(mode.hz, mode.fixes, mode.scaling, case);
        sim.restore(&start);
        let (actual, history) = probe_history::with_component(policy, component, || {
            (0..mode.hz)
                .map(|_| {
                    advance(&mut sim, mode);
                    sim.snapshot()
                })
                .collect::<Vec<_>>()
        });
        let contacts = actual.iter().filter(|s| s.cars[0].physics.wtouch).count();
        assert_eq!(contacts, 0, "the translated control remains unsupported");
        let mut max_origin = 0.0_f64;
        let mut max_angle = 0.0_f64;
        for (a, b) in actual.iter().zip(&baseline) {
            let a = &a.cars[0];
            let b = &b.cars[0];
            max_origin = max_origin.max(libm::sqrt(
                [
                    a.body.x - b.body.x,
                    a.body.y - b.body.y,
                    a.body.z - b.body.z,
                ]
                .into_iter()
                .map(|v| f64::from(v).powi(2))
                .sum(),
            ));
            max_angle = max_angle
                .max(difference(f64::from(a.physics.pxy), f64::from(b.physics.pxy)).abs())
                .max(difference(f64::from(a.physics.pzy), f64::from(b.physics.pzy)).abs());
        }
        let reset = history.iter().map(|h| h.reset).fold(0.0, f64::max);
        let residual = history.iter().map(|h| h.residual).fold(0.0, f64::max);
        let applied = history.iter().map(|h| h.applied).fold(0.0, f64::max);
        writeln!(
            csv,
            "{label},{contacts},{reset},{residual},{applied},{max_origin},{max_angle}"
        )
        .unwrap();
    }
    fs::write(std::env::temp_dir().join(output), csv).unwrap();
}

#[test]
#[ignore = "nominal 20 Hz probe resets at 20/60/120/240 Hz physics, including every phase"]
fn report_probe_history_rate_landings() {
    let mut csv = String::from(
        "hz,interval,case,policy,first_contact_ms,last_initial_ms,mean_channel_rises,peak_rise_cm,initial_roll_travel,initial_pitch_travel,max_angle_step,max_probe_reset_cm,max_residual_cm,max_applied_cm\n",
    );
    for hz in [20, 60, 120, 240] {
        let interval = hz / 20;
        let mode = Mode { hz, ..MODES[4] };
        for (name, case) in selected() {
            for phase in 0..interval {
                let sim = rotation::simulation(mode.hz, mode.fixes, mode.scaling, case);
                let ((samples, _), history) =
                    probe_history::with_policy(Policy::Periodic { interval, phase }, || {
                        collect_samples(sim, mode)
                    });
                write!(
                    csv,
                    "{hz},{interval},{}",
                    measure(
                        name,
                        &format!("phase-{phase}"),
                        &samples,
                        &history,
                        hz,
                        false
                    )
                )
                .unwrap();
            }
        }
    }
    fs::write(
        std::env::temp_dir().join("nfm-probe-history-rate-landings.csv"),
        csv,
    )
    .unwrap();
}

mod components;
use components::component_policies;
