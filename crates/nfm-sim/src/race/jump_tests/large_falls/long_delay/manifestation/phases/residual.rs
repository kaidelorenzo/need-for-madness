//! Test whether discarded deformation identifies contact-induced motion.
//! Counterfactual branches and vertical translations are diagnostics only.
use super::*;
use contact_trace::Sample;

fn phase<'a>(samples: &'a [Sample], name: &str) -> &'a Sample {
    samples.iter().find(|s| s.stage == name).unwrap()
}
fn inverse(samples: &[Sample]) -> &Sample {
    samples
        .iter()
        .find(|s| s.stage == "before_floor_repair")
        .unwrap_or_else(|| phase(samples, "reconstructed"))
}
fn step(sim: &mut Simulation, mode: Mode) -> Vec<Sample> {
    contact_trace::capture(|| advance(sim, mode))
}
#[expect(
    clippy::float_cmp,
    reason = "Detect an exact no-op in the source contact pass; a tolerance could hide a genuine correction"
)]
fn current_response(samples: &[Sample]) -> bool {
    phase(samples, "probe_start").points != phase(samples, "geometric").points
        || phase(samples, "free").points != phase(samples, "projected").points
        || phase(samples, "free").velocity != phase(samples, "projected").velocity
        || phase(samples, "free").forward_velocity != phase(samples, "projected").forward_velocity
        || phase(samples, "free").lateral_velocity != phase(samples, "projected").lateral_velocity
}
fn reflection_mask(samples: &[Sample]) -> u8 {
    let incoming = phase(samples, "collision").velocity;
    let outgoing = phase(samples, "projected").velocity;
    (0..4).fold(0, |mask, k| {
        mask | if incoming[k] > 0.0 && outgoing[k] < 0.0 {
            1 << k
        } else {
            0
        }
    })
}
fn residual(samples: &[Sample]) -> [[f64; 4]; 3] {
    let projected = phase(samples, "projected").points;
    let rebuilt = inverse(samples).points;
    std::array::from_fn(|a| {
        std::array::from_fn(|k| f64::from(projected[a][k]) - f64::from(rebuilt[a][k]))
    })
}
fn roundoff(samples: &[Sample], translation: f32) -> f64 {
    let scale = samples
        .iter()
        .flat_map(|s| s.points.into_iter().flatten())
        .map(f32::abs)
        .fold(1.0_f32, f32::max)
        + translation.abs();
    32.0 * f64::from(f32::EPSILON) * f64::from(scale)
}
pub(super) fn saved_cancellation(case: Case, mode: Mode) -> (Snapshot, usize) {
    let mut sim =
        rotation::simulation_with_rotation(mode.hz, mode.fixes, mode.scaling, mode.rotation, case);
    let mut seen = 0_u8;
    for _ in 0..mode.frames() {
        let before = sim.snapshot();
        let samples = step(&mut sim, mode);
        seen |= reflection_mask(&samples);
        if seen.count_ones() != 3 || current_response(&samples) {
            continue;
        }
        let start = phase(&samples, "probe_start");
        let free = phase(&samples, "free");
        let rebuilt = inverse(&samples);
        // Pick a clearly resolved sign, beyond translation-scale roundoff.
        let epsilon = roundoff(&samples, 4096.0);
        for k in 0..4 {
            if seen & (1 << k) == 0
                && free.velocity[k] > 0.0
                && f64::from(free.points[1][k] - start.points[1][k]) > epsilon
                && f64::from(rebuilt.points[1][k] - start.points[1][k]) < -epsilon
            {
                return (before, k);
            }
        }
    }
    panic!("the unchanged compression path must reproduce a cancelled pending descent");
}
fn observe(case: Case, mode: Mode, start: &Snapshot, translation: f32) -> Vec<Sample> {
    let mut sim =
        rotation::simulation_with_rotation(mode.hz, mode.fixes, mode.scaling, mode.rotation, case);
    let mut state = start.clone();
    state.cars[0].body.y -= translation;
    sim.restore(&state);
    step(&mut sim, mode)
}

#[test]
fn a_cancelled_pending_descent_has_the_same_residual_without_current_surface_response() {
    for (_, case) in selected()
        .into_iter()
        .filter(|(name, _)| *name != "phase101")
    {
        let base = MODES[4];
        let (start, k) = saved_cancellation(case, base);
        for rotation in [
            WheelRotation::Compression,
            WheelRotation::CompressionWithStretch,
        ] {
            let mode = Mode { rotation, ..base };
            let near = observe(case, mode, &start, 0.0);
            let far = observe(case, mode, &start, 4096.0);
            assert!(!current_response(&near));
            assert!(!current_response(&far));
            assert_eq!(phase(&near, "free").velocity, phase(&far, "free").velocity);
            assert_eq!(
                phase(&near, "projected").velocity,
                phase(&far, "projected").velocity
            );
            let a = residual(&near);
            let b = residual(&far);
            let epsilon = roundoff(&near, 4096.0).max(roundoff(&far, 0.0));
            for axis in 0..3 {
                for wheel in 0..4 {
                    assert!((a[axis][wheel] - b[axis][wheel]).abs() <= epsilon);
                }
                assert!(a[axis].into_iter().sum::<f64>().abs() <= 4.0 * epsilon);
            }
            if rotation == WheelRotation::Compression {
                for s in [&near, &far] {
                    assert!(phase(s, "free").points[1][k] > phase(s, "probe_start").points[1][k]);
                    assert!(inverse(s).points[1][k] < phase(s, "probe_start").points[1][k]);
                }
            }
        }
    }
}

#[test]
#[ignore = "compare discarded deformation near the real floor and in a translated contact-free control"]
fn report_reconstruction_residual_scope() {
    let mut csv = String::from(
        "case,rotation,translation,tick,pending,skin_gap,free_descent,rebuilt_descent,discarded_pending,current_response,v0,v1,v2,v3\n",
    );
    for (name, case) in selected()
        .into_iter()
        .filter(|(name, _)| *name != "phase101")
    {
        let base = MODES[4];
        let (start, k) = saved_cancellation(case, base);
        for rotation in [
            WheelRotation::Compression,
            WheelRotation::CompressionWithStretch,
        ] {
            for translation in [0.0, 4096.0] {
                let samples = observe(case, Mode { rotation, ..base }, &start, translation);
                let begin = phase(&samples, "probe_start");
                let free = phase(&samples, "free");
                let rebuilt = inverse(&samples);
                let r = residual(&samples);
                writeln!(
                    csv,
                    "{name},{rotation:?},{translation},{},{k},{},{},{},{},{},{},{},{},{}",
                    start.frame + 1,
                    245.0 - begin.points[1][k],
                    free.points[1][k] - begin.points[1][k],
                    rebuilt.points[1][k] - begin.points[1][k],
                    r[1][k],
                    current_response(&samples),
                    free.velocity[0],
                    free.velocity[1],
                    free.velocity[2],
                    free.velocity[3]
                )
                .unwrap();
                println!(
                    "RESIDUAL_SCOPE case={name} rotation={rotation:?} shift={translation} tick={} pending={k} gap={} free_down={} rebuilt_down={} residual={} response={}",
                    start.frame + 1,
                    245.0 - begin.points[1][k],
                    free.points[1][k] - begin.points[1][k],
                    rebuilt.points[1][k] - begin.points[1][k],
                    r[1][k],
                    current_response(&samples)
                );
            }
        }
    }
    fs::write(
        std::env::temp_dir().join("nfm-reconstruction-residual-scope.csv"),
        csv,
    )
    .unwrap();
}

fn contact_pass_continuation(
    case: Case,
    base: Mode,
    start: &Snapshot,
) -> (Vec<Observation>, usize, usize) {
    let shared = Mode {
        rotation: WheelRotation::CompressionWithStretch,
        ..base
    };
    let mut free =
        rotation::simulation_with_rotation(base.hz, base.fixes, base.scaling, base.rotation, case);
    let mut contact = rotation::simulation_with_rotation(
        shared.hz,
        shared.fixes,
        shared.scaling,
        shared.rotation,
        case,
    );
    let mut saved = start.clone();
    let mut observations = vec![observation(start, [0.0; 2])];
    let (mut accepted, mut excluded) = (0, 0);
    for _ in start.frame..base.frames() {
        free.restore(&saved);
        contact.restore(&saved);
        let plain = step(&mut free, base);
        let extended = step(&mut contact, shared);
        assert_eq!(
            phase(&plain, "free").points,
            phase(&extended, "free").points
        );
        assert_eq!(
            phase(&plain, "projected").points,
            phase(&extended, "projected").points
        );
        assert_eq!(
            phase(&plain, "projected").velocity,
            phase(&extended, "projected").velocity
        );
        assert_eq!(
            phase(&plain, "projected").forward_velocity,
            phase(&extended, "projected").forward_velocity
        );
        assert_eq!(
            phase(&plain, "projected").lateral_velocity,
            phase(&extended, "projected").lateral_velocity
        );
        // This is a deliberately generous diagnostic: on affected steps it
        // admits the complete existing extension, not merely a residual term.
        // It is not an engine setting or a proposed production phase filter.
        if current_response(&plain) {
            saved = contact.snapshot();
            accepted += 1;
        } else {
            saved = free.snapshot();
            excluded += 1;
        }
        observations.push(observation(&saved, [0.0; 2]));
    }
    (observations, accepted, excluded)
}
pub(super) fn wave_metrics(samples: &[Observation], rate: f64) -> (Option<f64>, u32, f32) {
    let first = samples.iter().position(|s| s.contact).unwrap();
    let mut seen = [false; 4];
    let mut last = None;
    let mut rises = 0;
    let mut first_up = None;
    let mut peak_rise = 0.0_f32;
    for (i, pair) in samples.windows(2).enumerate() {
        let a = pair[0];
        let b = pair[1];
        let before = a.velocity.into_iter().sum::<f32>() / 4.0;
        let after = b.velocity.into_iter().sum::<f32>() / 4.0;
        if last.is_none() {
            if before >= 0.0 && after < 0.0 {
                rises += 1;
                first_up.get_or_insert(b.center);
            }
            for (s, v) in seen.iter_mut().zip(b.velocity) {
                *s |= v < 0.0;
            }
            if seen.into_iter().all(|v| v) {
                last = Some(i + 1);
            }
        }
        if let Some(center) = first_up {
            peak_rise = peak_rise.max(center - b.center);
        }
    }
    let delay =
        last.map(|last| f64::from(samples[last].tick - samples[first].tick) / rate * 1000.0);
    (delay, rises, peak_rise)
}

#[test]
#[ignore = "controlled current-contact-pass-only ablation, not a runtime response gate"]
fn report_current_contact_pass_residual_ablation() {
    let mut csv = String::from(
        "case,hz,policy,last_reflection_delay_ms,initial_rises,rise_cm,accepted_steps,excluded_steps\n",
    );
    for (name, case) in selected()
        .into_iter()
        .filter(|(name, _)| *name != "phase101")
    {
        for base in [MODES[3], MODES[4]] {
            let (source, states) = rust_samples(case, base);
            let first = source.iter().position(|s| s.contact).unwrap();
            let start = &states[first - 1];
            let shared = Mode {
                rotation: WheelRotation::CompressionWithStretch,
                ..base
            };
            let mut sim = rotation::simulation_with_rotation(
                shared.hz,
                shared.fixes,
                shared.scaling,
                shared.rotation,
                case,
            );
            sim.restore(start);
            let continuous = collect_samples(sim, shared).0;
            let (local, accepted, excluded) = contact_pass_continuation(case, base, start);
            for (label, samples, a, e) in [
                ("compression", source, 0, 0),
                ("stretch", continuous, 0, 0),
                ("current-pass-only", local, accepted, excluded),
            ] {
                let (delay, rises, rise) = wave_metrics(&samples, base.rate());
                let delay = delay.map_or(String::new(), |v| v.to_string());
                writeln!(
                    csv,
                    "{name},{},{label},{delay},{rises},{rise},{a},{e}",
                    base.hz
                )
                .unwrap();
                println!(
                    "CURRENT_PASS_ABLATION case={name} hz={} policy={label} delay_ms={delay} rises={rises} rise_cm={rise} accepted={a} excluded={e}",
                    base.hz
                );
            }
        }
    }
    fs::write(
        std::env::temp_dir().join("nfm-current-contact-pass-ablation.csv"),
        csv,
    )
    .unwrap();
}

#[test]
fn current_pass_classification_does_not_confuse_discarded_deformation_with_a_projection() {
    let case = selected()
        .into_iter()
        .find(|(name, _)| *name == "combined75")
        .unwrap()
        .1;
    let mode = MODES[4];
    let (saved, k) = saved_cancellation(case, mode);
    let original = observe(case, mode, &saved, 0.0);
    assert!(!current_response(&original));
    assert!(residual(&original)[1][k] > 0.0);
    for stage in ["geometric", "projected"] {
        let mut changed = original.clone();
        let sample = changed.iter_mut().find(|s| s.stage == stage).unwrap();
        let y = sample.points[1][k];
        sample.points[1][k] = f32::from_bits(y.to_bits() + 1);
        assert!(
            current_response(&changed),
            "detect even a one-ULP {stage} correction"
        );
    }
    for axis in 0..2 {
        let mut changed = original.clone();
        let sample = changed.iter_mut().find(|s| s.stage == "projected").unwrap();
        let channels = if axis == 0 {
            &mut sample.forward_velocity
        } else {
            &mut sample.lateral_velocity
        };
        channels[k] += 1.0;
        assert!(current_response(&changed), "detect horizontal axis {axis}");
    }
    let mut changed = original;
    let sample = changed.iter_mut().find(|s| s.stage == "projected").unwrap();
    let v = sample.velocity[k];
    sample.velocity[k] = f32::from_bits(v.to_bits() + 1);
    assert!(current_response(&changed));
}
