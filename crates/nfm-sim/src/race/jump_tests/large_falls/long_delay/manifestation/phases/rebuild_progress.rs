//! Short, same-state contact/progress checks with compression only.
//! No runtime probe state, replacement poses, input changes or invented impulses.
//! A bounded test-only handoff isolates discarded geometry; it is not a solver policy.
use super::*;
use contact_trace::Sample;

fn phase<'a>(samples: &'a [Sample], stage: &str) -> &'a Sample {
    samples.iter().find(|s| s.stage == stage).unwrap()
}
fn average(values: [f32; 4]) -> f64 {
    values.into_iter().map(f64::from).sum::<f64>() / 4.0
}
struct Budget {
    free: f64,
    centroid: f64,
    projection: f64,
    inverse_shift: f64,
    rotation: f64,
    discarded: f64,
    floor_shift: f64,
    actual: f64,
    start_gap: f64,
    probe_gap: f64,
    free_gap: f64,
    final_gap: f64,
    incoming: f32,
    outgoing: f32,
    reflected: bool,
}
fn budget(samples: &[Sample], k: usize) -> Budget {
    let start = phase(samples, "entry");
    let probe = phase(samples, "probe_start");
    // Neutral controls do not rotate/translate the chassis before prediction.
    // Keep the rigid anchor separate from a deliberately offset virtual probe.
    assert_eq!(start.pose, probe.pose);
    assert_eq!(start.origin, probe.origin);
    let free = phase(samples, "free");
    let projected = phase(samples, "projected");
    let inverse = samples
        .iter()
        .find(|s| s.stage == "before_floor_repair")
        .unwrap_or_else(|| phase(samples, "reconstructed"));
    let final_points = phase(samples, "reconstructed");
    assert_eq!(
        projected.velocity.map(f32::to_bits),
        final_points.velocity.map(f32::to_bits),
        "reconstruction/floor geometry must not reset a velocity channel"
    );
    let relative = |s: &Sample| f64::from(s.points[1][k]) - average(s.points[1]);
    let centroid = average(free.points[1]) - average(start.points[1]);
    let projection = average(projected.points[1]) - average(free.points[1]);
    let inverse_shift = average(inverse.points[1]) - average(projected.points[1]);
    let rotation = relative(inverse) - relative(start);
    let floor_shift = f64::from(final_points.points[1][k]) - f64::from(inverse.points[1][k]);
    let actual = f64::from(final_points.points[1][k]) - f64::from(start.points[1][k]);
    assert!(
        (actual - (centroid + projection + inverse_shift + rotation + floor_shift)).abs() < 1e-8
    );
    let incoming = phase(samples, "collision").velocity[k];
    let outgoing = projected.velocity[k];
    Budget {
        free: f64::from(free.points[1][k]) - f64::from(probe.points[1][k]),
        centroid,
        projection,
        inverse_shift,
        rotation,
        discarded: relative(projected) - relative(inverse),
        floor_shift,
        actual,
        start_gap: 245.0 - f64::from(start.points[1][k]),
        probe_gap: 245.0 - f64::from(probe.points[1][k]),
        free_gap: 245.0 - f64::from(free.points[1][k]),
        final_gap: 245.0 - f64::from(final_points.points[1][k]),
        incoming,
        outgoing,
        reflected: incoming > 0.0 && outgoing < 0.0,
    }
}
fn short_run(
    case: Case,
    start: &Snapshot,
    k: usize,
    hz: u32,
    translation: f32,
    handoff: bool,
) -> Vec<Budget> {
    let mode = Mode { hz, ..MODES[4] };
    let mut sim = rotation::simulation_with_rotation(
        hz,
        mode.fixes,
        mode.scaling,
        WheelRotation::Compression,
        case,
    );
    let mut saved = start.clone();
    saved.cars[0].body.y -= translation;
    sim.restore(&saved);
    let mut offset: Option<[[f32; 4]; 3]> = None;
    // Exactly 25 ms for every rate. The optional handoff restores the previous
    // temporary shape before the next prediction, without moving the body or
    // changing its channels. It has no lifetime/release policy beyond this
    // short counterfactual and is not a proposed persistent-probe implementation.
    (0..hz / 40)
        .map(|_| {
            let mut samples = Vec::new();
            let mut run = || {
                samples = contact_trace::capture(|| advance(&mut sim, mode));
            };
            if let Some(offset) = offset {
                contact_trace::with_probe_offset(offset, run);
            } else {
                run();
            }
            if handoff {
                let projected = phase(&samples, "projected");
                let rebuilt = phase(&samples, "reconstructed");
                offset = Some(std::array::from_fn(|axis| {
                    let residual = std::array::from_fn::<_, 4, _>(|k| {
                        projected.points[axis][k] - rebuilt.points[axis][k]
                    });
                    let mean = mean(residual);
                    residual.map(|r| r - mean)
                }));
            }
            budget(&samples, k)
        })
        .collect()
}

#[test]
fn rebuilding_substeps_prevents_the_pending_contact_seen_by_one_coarse_step() {
    for (name, case) in selected()
        .into_iter()
        .filter(|(name, _)| *name != "phase101")
    {
        let (start, k) = super::residual::saved_cancellation(case, MODES[4]);
        let coarse = short_run(case, &start, k, 40, 0.0, false);
        assert!(
            coarse[0].reflected,
            "{name}: one 25 ms free prediction must reach the surface"
        );
        assert!(coarse[0].free_gap < 0.0);
        for hz in [120, 240] {
            let fine = short_run(case, &start, k, hz, 0.0, false);
            assert!(
                fine.iter().all(|b| !b.reflected),
                "{name} {hz}: reproduce delayed contact, not an expected gameplay invariant"
            );
            assert!(fine.iter().all(|b| b.start_gap > 0.0 && b.free_gap > 0.0));
            assert!(fine.iter().all(|b| b.outgoing > 0.0 && b.free > 0.0));
            let roundoff =
                16.0 * f64::from(f32::EPSILON) * f64::from(coarse[0].incoming.abs().max(1.0));
            assert!(
                (f64::from(fine.last().unwrap().outgoing) - f64::from(coarse[0].incoming)).abs()
                    <= roundoff,
                "gravity advances the pending channel over the same physical duration"
            );
            assert!(
                fine.iter()
                    .all(|b| b.projection.abs() < 0.001 && b.floor_shift.abs() < 0.001)
            );
            assert!(fine.iter().all(|b| b.inverse_shift.abs() < 0.001));
            assert!(
                fine.iter().any(|b| b.actual < 0.0),
                "some real downward prediction is rebuilt upward"
            );
        }
    }
}

#[test]
fn a_short_handoff_of_discarded_probe_geometry_restores_the_pending_contact() {
    for (_, case) in selected()
        .into_iter()
        .filter(|(name, _)| *name != "phase101")
    {
        let (start, k) = super::residual::saved_cancellation(case, MODES[4]);
        for hz in [120, 240] {
            let ordinary = short_run(case, &start, k, hz, 0.0, false);
            let handed = short_run(case, &start, k, hz, 0.0, true);
            assert_eq!(ordinary[0].actual.to_bits(), handed[0].actual.to_bits());
            assert_eq!(ordinary[0].outgoing.to_bits(), handed[0].outgoing.to_bits());
            assert!(ordinary.iter().all(|b| !b.reflected));
            assert!(
                handed.iter().any(|b| b.reflected),
                "carrying discarded geometry must change the existing collision decision within the same 25 ms"
            );
        }
    }
}

#[test]
fn java_rebuilds_a_downward_probe_upward_without_projection_or_a_channel_reset() {
    let case = selected()[0].1;
    let trace = trace_source_fall(rotation::simulation(21, false, false, case), Input::NEUTRAL);
    contact_trace::assert_java_phases(
        include_str!("../../../../../../../tests/fixtures/landing_native_phase_gap101_steps.csv"),
        &trace,
    );
    let mut still_upward_without_drift = false;
    for tick in [4, 5] {
        let samples = &trace[(tick - 1) * 7..tick * 7];
        let start = phase(samples, "entry");
        let free = phase(samples, "free");
        let projected = phase(samples, "projected");
        let rebuilt = phase(samples, "reconstructed");
        assert_eq!(
            free.points, projected.points,
            "the source contact pass made no correction"
        );
        assert_eq!(projected.velocity, rebuilt.velocity);
        assert!(projected.velocity[0] > 0.0);
        assert!(free.points[1][0] > start.points[1][0]);
        assert!(rebuilt.points[1][0] < start.points[1][0]);
        // Remove the source inverse's common origin drift. The cancelled
        // descent survives; this is not evidence of another inverse bug.
        let centroid_correction = average(projected.points[1]) - average(rebuilt.points[1]);
        let corrected_descent =
            f64::from(rebuilt.points[1][0]) + centroid_correction - f64::from(start.points[1][0]);
        let predicted_descent = f64::from(free.points[1][0]) - f64::from(start.points[1][0]);
        assert!(corrected_descent < predicted_descent);
        still_upward_without_drift |= corrected_descent < 0.0;
    }
    assert!(
        still_upward_without_drift,
        "at least one native upward rebuild survives removing common inverse drift"
    );
}

#[test]
#[ignore = "25 ms from identical pending-wheel states; separate averaging, rotation and floor repair"]
fn report_rebuild_progress_loss() {
    let mut csv = String::from(
        "case,hz,translation,handoff,step,pending,rigid_start_skin_gap,probe_start_skin_gap,free_skin_gap,final_skin_gap,free_descent,centroid_travel,contact_mean_shift,inverse_mean_shift,rotation_relative_travel,discarded_relative_travel,floor_shift,actual_descent,incoming,outgoing,reflected\n",
    );
    for (name, case) in selected()
        .into_iter()
        .filter(|(name, _)| *name != "phase101")
    {
        let (start, k) = super::residual::saved_cancellation(case, MODES[4]);
        for hz in [40, 120, 240] {
            for translation in [0.0, 4096.0] {
                for handoff in [false, true] {
                    for (step, b) in short_run(case, &start, k, hz, translation, handoff)
                        .iter()
                        .enumerate()
                    {
                        writeln!(csv,"{name},{hz},{translation},{handoff},{step},{k},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                            b.start_gap,b.probe_gap,b.free_gap,b.final_gap,b.free,b.centroid,b.projection,b.inverse_shift,b.rotation,
                            b.discarded,b.floor_shift,b.actual,b.incoming,b.outgoing,b.reflected).unwrap();
                    }
                }
            }
        }
    }
    fs::write(
        std::env::temp_dir().join("nfm-rebuild-progress-loss.csv"),
        csv,
    )
    .unwrap();
}
