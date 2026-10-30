//! Diagnostic separating the source endpoint curve from the peak alternative.
use super::*;

#[test]
#[ignore = "source endpoint and peak response are different model choices, not a gameplay target"]
fn report_source_endpoint_and_peak_response() {
    // Observe the source's actual authored endpoint without asserting that
    // a different peak response is a required high-rate correction.
    let cases = matrix_metrics::Case::all();
    let case = selected_case(&cases, 2, 0);
    let mut sim = simulation(case, 120, true);
    let mut state = None;
    for _ in 0..120 {
        sim.step([Input::NEUTRAL]);
        let snapshot = sim.snapshot();
        if snapshot.cars[0].physics.scy.iter().any(|v| *v < 0.0) {
            state = Some(snapshot);
            break;
        }
    }
    let mut state = state.expect("side drop must impact");
    state.cars[0].body.y -= 1000.0;
    state.cars[0].physics.mtouch = false;
    state.cars[0].physics.wtouch = false;
    sim.restore(&state);
    let mut angles = Vec::new();
    let phases = contact_trace::capture(|| {
        angles = contact_trace::capture_alignment(|| sim.step([Input::NEUTRAL]));
    });
    let phase = |name| phases.iter().find(|s| s.stage == name).unwrap();
    assert_eq!(phase("free").points, phase("projected").points);
    let strongest = strongest(&angles, 1).unwrap();
    let [i, j] = strongest.pair;
    let edge: [f64; 3] = std::array::from_fn(|a| {
        f64::from(phase("entry").points[a][j]) - f64::from(phase("entry").points[a][i])
    });
    let relative = f64::from(phase("free").velocity[j]) - f64::from(phase("free").velocity[i]);
    let closest = (-edge[1] / relative).clamp(0.0, 1.0);
    let at_peak = [edge[0], edge[1] + closest * relative, edge[2]];
    let geometry = state.cars[0].body.geometry;
    let rest = f64::from(geometry.keyx[i].abs() + geometry.keyx[j].abs());
    let length = at_peak.into_iter().map(|v| v * v).sum::<f64>().sqrt();
    let expected = (length / rest).clamp(0.0, 1.0).acos().to_degrees();
    assert!(
        expected > 1.0,
        "fixture must traverse a substantial compression peak"
    );
    let actual = strongest.free.abs() / f64::from(Step::at(120).authored_dt);
    let end = [edge[0], edge[1] + relative, edge[2]];
    let endpoint = (end.into_iter().map(|v| v * v).sum::<f64>().sqrt() / rest)
        .clamp(0.0, 1.0)
        .acos()
        .to_degrees();
    assert!(
        (actual - endpoint).abs() < 0.005,
        "source reference endpoint: {actual} vs {endpoint}"
    );
    println!("source endpoint={actual:.6} degrees/authored update; alternative peak={expected:.6}");
}
