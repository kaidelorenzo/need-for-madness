//! Reproduce the neutral drop which never reaches its support at finer rates.
use super::{rotation_alarm::falling, *};
use crate::legacy_physics::contact_trace;

#[test]
fn ordinary_unfixed_drop_reproduces_origin_drift_and_missing_ground_contact() {
    let mut sim = falling(120, false, false, 10.0);
    let initial = sim.snapshot();
    let h = LEGACY_UPDATES_PER_SECOND / 120.0;
    let phases = contact_trace::capture(|| sim.step([Input::NEUTRAL]));
    let projected = phases.iter().find(|p| p.stage == "projected").unwrap();
    let rebuilt = phases.iter().find(|p| p.stage == "reconstructed").unwrap();
    let actual = sim.snapshot();
    let y0 = initial.cars[0].body.y;
    let motion = actual.cars[0].body.y - y0;
    let expected_motion = 10.0 * h + 7.0 * h * h;
    assert!(
        motion < 0.0,
        "saved drop must move upward despite positive downward velocity"
    );
    assert!(actual.cars[0].physics.scy.into_iter().all(|v| v > 0.0));
    assert_eq!(projected.velocity, rebuilt.velocity);
    let mean_z = initial.cars[0]
        .body
        .geometry
        .keyz
        .into_iter()
        .map(f64::from)
        .sum::<f64>()
        / 4.0;
    let pitch = f64::from(initial.cars[0].physics.pzy).to_radians();
    let bias_y = -mean_z * pitch.sin();
    let bias_z = mean_z * (pitch.cos() - 1.0);
    assert!((f64::from(motion - expected_motion) - bias_y).abs() < 0.002);
    assert!((f64::from(actual.cars[0].body.z - initial.cars[0].body.z) - bias_z).abs() < 0.002);
    println!(
        "MISSING_CONTACT first_tick dy={motion} kick_drift_dy={expected_motion} reconstruction_error={} pose={:?}",
        motion - expected_motion,
        rebuilt.pose
    );
    for _ in 1..240 {
        sim.step([Input::NEUTRAL]);
        assert!(!sim.snapshot().cars[0].physics.wtouch);
    }
    let end = sim.snapshot();
    println!(
        "MISSING_CONTACT final_y={} final_vy={:?}",
        end.cars[0].body.y, end.cars[0].physics.scy
    );
}

#[test]
fn java_bug_fixed_drop_reaches_the_ground_at_the_configured_gravity_contact_tick() {
    for hz in [20, 21, 59, 60, 120, 144, 240] {
        for experimental in [false, true] {
            let mut sim = falling(hz, experimental, true, 10.0);
            let h = f64::from(LEGACY_UPDATES_PER_SECOND / hz as f32);
            let expected_tick = (1..=hz)
                .find(|tick| {
                    let t = f64::from(*tick) * h;
                    // Twenty centimetres of physical clearance and Java's five-cm
                    // speculative reach: first eligibility is travel >15 cm.
                    10.0 * t + 3.5 * t * (t + if experimental { 0.0 } else { h }) > 15.0
                })
                .unwrap();
            let mut contact_tick = None;
            for tick in 1..=hz {
                sim.step([Input::NEUTRAL]);
                if sim.snapshot().cars[0].physics.wtouch {
                    contact_tick = Some(tick);
                    break;
                }
            }
            assert_eq!(
                contact_tick,
                Some(expected_tick),
                "{hz} Hz experimental={experimental}"
            );
        }
    }
}
