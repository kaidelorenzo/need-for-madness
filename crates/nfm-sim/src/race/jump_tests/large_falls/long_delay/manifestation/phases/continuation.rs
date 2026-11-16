//! A controlled continuation, not a proposed runtime landing-state filter.
use super::*;

struct Continued {
    samples: Vec<Observation>,
    travel: Travel,
    contact_steps: u32,
    reflections: u32,
}
fn continue_from(case: Case, mode: Mode, start: &Snapshot, steps: usize) -> Continued {
    let mut sim =
        rotation::simulation_with_rotation(mode.hz, mode.fixes, mode.scaling, mode.rotation, case);
    sim.restore(start);
    assert_eq!(
        sim.snapshot(),
        *start,
        "changing the comparison option must not change the saved dynamic state"
    );
    let mut result = Continued {
        samples: vec![observation(&sim.snapshot(), [0.0; 2])],
        travel: Travel::default(),
        contact_steps: 0,
        reflections: 0,
    };
    for _ in 0..steps {
        let mut phases = Vec::new();
        let angles = contact_trace::capture_alignment(|| {
            phases = contact_trace::capture(|| advance(&mut sim, mode));
        });
        let phase = |name| phases.iter().find(|p| p.stage == name).unwrap();
        for k in 0..4 {
            result.reflections += u32::from(
                phase("collision").velocity[k] > 0.0 && phase("projected").velocity[k] < 0.0,
            );
        }
        let after = observation(&sim.snapshot(), selected_delta(&angles));
        result.contact_steps += u32::from(after.contact);
        result.travel.add(*result.samples.last().unwrap(), after);
        result.samples.push(after);
    }
    result
}

#[test]
#[ignore = "same completed-rebound state, then compare optional response with unchanged compression"]
fn report_rebound_after_last_counterfactual() {
    let mut csv = String::from(
        "case,hz,continuation,window_ms,all_up_at_start,roll,pitch,view_roll,view_pitch,extra_roll,extra_pitch,contact_steps,new_reflections,max_channel_difference,max_centroid_difference,last_roll,last_pitch,v0,v1,v2,v3\n",
    );
    for (name, case) in selected() {
        for base in [MODES[3], MODES[4]] {
            let mode = Mode {
                rotation: WheelRotation::CompressionWithStretch,
                ..base
            };
            let (samples, states) = rust_samples(case, mode);
            let steps = window_steps(mode);
            let summary = summarize(&samples, steps);
            let start = &states[summary.last];
            let shared = continue_from(case, mode, start, steps);
            let compression = continue_from(case, base, start, steps);
            let mut velocity_difference = 0.0_f32;
            let mut center_difference = 0.0_f32;
            for (a, b) in shared.samples.iter().zip(&compression.samples) {
                center_difference = center_difference.max((a.center - b.center).abs());
                for k in 0..4 {
                    velocity_difference =
                        velocity_difference.max((a.velocity[k] - b.velocity[k]).abs());
                }
            }
            let seed = shared.samples[0];
            for (label, result) in [("stretch", shared), ("compression", compression)] {
                let t = result.travel;
                let ms = f64::from(u32::try_from(steps).unwrap()) / mode.rate() * 1000.0;
                writeln!(csv,"{name},{},{label},{ms},{},{},{},{},{},{},{},{},{},{velocity_difference},{center_difference},{},{},{},{},{},{}",
                    mode.hz,seed.velocity.into_iter().all(|v|v<0.0),t.physical[0],t.physical[1],t.visual[0],t.visual[1],t.extra[0],t.extra[1],
                    result.contact_steps,result.reflections,seed.physical[0],seed.physical[1],seed.velocity[0],seed.velocity[1],seed.velocity[2],seed.velocity[3]).unwrap();
                println!(
                    "REBOUND_CONTINUATION case={name} hz={} mode={label} physical={:?} visual={:?} contacts={} reflections={} max_dv={velocity_difference} max_dcenter={center_difference}",
                    mode.hz, t.physical, t.visual, result.contact_steps, result.reflections
                );
            }
        }
    }
    fs::write(std::env::temp_dir().join("nfm-rebound-after-last.csv"), csv).unwrap();
}

#[test]
fn post_rebound_comparisons_start_identically_and_preserve_channels_without_new_contacts() {
    for (name, case) in selected()
        .into_iter()
        .filter(|(name, _)| *name != "phase101")
    {
        let base = MODES[4];
        let mode = Mode {
            rotation: WheelRotation::CompressionWithStretch,
            ..base
        };
        let (samples, states) = rust_samples(case, mode);
        let steps = window_steps(mode);
        let summary = summarize(&samples, steps);
        let start = &states[summary.last];
        assert!(
            start.cars[0].physics.scy.into_iter().all(|v| v < 0.0),
            "{name}"
        );
        let shared = continue_from(case, mode, start, steps);
        let source = continue_from(case, base, start, steps);
        assert_eq!(shared.contact_steps, 0);
        assert_eq!(source.contact_steps, 0);
        assert_eq!(shared.reflections, 0);
        assert_eq!(source.reflections, 0);
        for (a, b) in shared.samples.iter().zip(&source.samples) {
            assert_eq!(a.velocity, b.velocity, "{name} tick {}", a.tick);
        }
    }
}
