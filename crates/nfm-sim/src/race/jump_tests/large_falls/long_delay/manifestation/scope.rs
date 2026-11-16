//! Same-state angular comparisons along both natural trajectories.
use super::*;

#[test]
#[ignore = "attribute stretch to unresolved channels and counterfactual source reconstruction"]
fn report_stretch_rebound_scope() {
    let mut csv = String::from(
        "case,hz,driver,tick,axis,i,j,extra,free_vi,free_vj,out_vi,out_vj,descending,ascending,source_inverse_di,source_inverse_dj,source_final_di,source_final_dj,stretch_di,stretch_dj\n",
    );
    for (name, case) in selected() {
        for base_mode in [MODES[3], MODES[4]] {
            for driver in ["compression", "stretch"] {
                let mode = Mode {
                    rotation: WheelRotation::CompressionWithStretch,
                    ..base_mode
                };
                let mut actual = rotation::simulation_with_rotation(
                    mode.hz,
                    mode.fixes,
                    mode.scaling,
                    mode.rotation,
                    case,
                );
                let mut control = rotation::simulation_with_rotation(
                    base_mode.hz,
                    base_mode.fixes,
                    base_mode.scaling,
                    base_mode.rotation,
                    case,
                );
                let mut counts = [0_u32; 4];
                let mut saved = actual.snapshot();
                for tick in 1..=mode.frames() {
                    actual.restore(&saved);
                    control.restore(&saved);
                    let source = contact_trace::capture(|| advance(&mut control, base_mode));
                    let mut observed = Vec::new();
                    let angles = contact_trace::capture_alignment(|| {
                        observed = contact_trace::capture(|| advance(&mut actual, mode));
                    });
                    let phase = |samples: &[contact_trace::Sample], name| {
                        samples.iter().find(|s| s.stage == name).unwrap().clone()
                    };
                    let start = phase(&observed, "probe_start");
                    let free = phase(&observed, "free");
                    let outgoing = phase(&observed, "projected");
                    let rebuilt = phase(&source, "reconstructed");
                    // No repair stage is emitted when this step encountered no floor.
                    let inverse = source
                        .iter()
                        .find(|s| s.stage == "before_floor_repair")
                        .unwrap_or(&rebuilt);
                    let changed = phase(&observed, "reconstructed");
                    assert_eq!(
                        phase(&source, "projected").velocity,
                        outgoing.velocity,
                        "the optional angular response must not change this step's contact impulses"
                    );
                    let descending = outgoing.velocity.into_iter().filter(|v| *v > 0.0).count();
                    let ascending = outgoing.velocity.into_iter().filter(|v| *v < 0.0).count();
                    for pair in angles.into_iter().filter(|a| a.stretch != 0.0) {
                        counts[0] += 1;
                        let [i, j] = pair.pair;
                        let opposed =
                            |v: [f32; 4]| (v[i] < 0.0 && v[j] > 0.0) || (v[j] < 0.0 && v[i] > 0.0);
                        counts[1] += u32::from(opposed(free.velocity));
                        counts[2] += u32::from(opposed(outgoing.velocity));
                        counts[3] += u32::from([i, j].into_iter().any(|k| {
                            outgoing.velocity[k] > 0.0 && inverse.points[1][k] <= start.points[1][k]
                        }));
                        writeln!(csv, "{name},{},{driver},{tick},{},{i},{j},{},{},{},{},{},{descending},{ascending},{},{},{},{},{},{}",
                        mode.hz, pair.axis, pair.stretch,
                        free.velocity[i],free.velocity[j],outgoing.velocity[i],outgoing.velocity[j],
                        inverse.points[1][i]-start.points[1][i],inverse.points[1][j]-start.points[1][j],
                        rebuilt.points[1][i]-start.points[1][i],rebuilt.points[1][j]-start.points[1][j],
                        changed.points[1][i]-start.points[1][i],changed.points[1][j]-start.points[1][j]
                    ).unwrap();
                    }
                    saved = if driver == "stretch" {
                        actual.snapshot()
                    } else {
                        control.snapshot()
                    };
                }
                println!(
                    "STRETCH_SCOPE case={name} driver={driver} hz={} extra_pair_steps={} opposed_free={} opposed_outgoing={} cancelled_source_descent={}",
                    mode.hz, counts[0], counts[1], counts[2], counts[3]
                );
            }
        }
    }
    fs::write(
        std::env::temp_dir().join("nfm-stretch-rebound-scope.csv"),
        csv,
    )
    .unwrap();
}
