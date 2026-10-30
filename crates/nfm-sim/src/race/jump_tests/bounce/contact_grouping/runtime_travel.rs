//! Saved-state checks for the real experimental movement path, not the scoped
//! intervention. These do not impose a Java-height acceptance threshold.
use super::*;

#[test]
fn carried_contacts_are_hashed_and_replay_from_every_tick() {
    let cases = matrix_metrics::Case::all();
    let mut case = selected_case(&cases, 7, 0).clone();
    case.descent = 220.0;
    case.forward = 282.0;
    for hz in [21, 60, 120, 240] {
        let mut direct = simulation(&case, hz, true);
        let mut replay = simulation(&case, hz, true);
        let mut saw_pending = false;
        let mut saw_release = false;
        for _ in 0..hz / 2 {
            let before = direct.snapshot();
            direct.step([Input::NEUTRAL]);
            let after = direct.snapshot();
            replay.restore(&before);
            replay.step([Input::NEUTRAL]);
            assert_eq!(replay.snapshot(), after);
            if let Some(travel) = after.cars[0].integration.probe_travel {
                saw_pending = true;
                for field in 0..3 {
                    let mut changed = after.clone();
                    let p = changed.cars[0].integration.probe_travel.as_mut().unwrap();
                    match field {
                        0 => p.local[1][0] += 0.25,
                        1 => p.pending ^= 1,
                        _ => p.support_offset += 1,
                    }
                    assert_ne!(changed.digest(), after.digest());
                }
                assert_ne!(travel.pending, 0);
            } else if saw_pending {
                saw_release = true;
            }
        }
        assert!(
            saw_pending && saw_release,
            "{hz} Hz fixture must exercise the saved contact lifecycle"
        );
    }
}

#[test]
fn repair_clears_carried_geometry() {
    let (_, mut start) = shared_start();
    let car = &mut start.cars[0];
    assert!(car.integration.probe_travel.is_some());
    let pristine = car.body.polygons.clone();
    crate::legacy_physics::repair_vehicle(
        &mut car.physics,
        &mut car.body,
        &mut car.integration,
        &pristine,
    );
    assert!(car.integration.probe_travel.is_none());
}

#[test]
fn ordinary_comparison_discards_experimental_probe_state() {
    let (case, initial) = shared_start();
    for hz in [21, 120, 240] {
        let mut a = simulation(&case, hz, false);
        let mut b = simulation(&case, hz, false);
        a.restore(&initial);
        let mut cleared = initial.clone();
        cleared.cars[0].integration.probe_travel = None;
        b.restore(&cleared);
        a.step([Input::NEUTRAL]);
        b.step([Input::NEUTRAL]);
        assert_eq!(a.snapshot(), b.snapshot());
        assert!(a.snapshot().cars[0].integration.probe_travel.is_none());
    }
}

#[test]
fn a_real_side_rebound_keeps_its_within_update_compression_response() {
    // Preserve the already-investigated endpoint blind spot as a live-solver
    // regression alongside saved travel. The free curve must observe its peak.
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
    let actual = strongest.free.abs() / f64::from(Step::at(120).scale);
    assert!(
        (actual - expected).abs() < 0.005,
        "endpoint re-expansion discarded traversed compression: {actual} versus {expected}"
    );
}
