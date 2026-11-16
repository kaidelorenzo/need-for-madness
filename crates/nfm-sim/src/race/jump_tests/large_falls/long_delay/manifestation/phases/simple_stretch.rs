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
