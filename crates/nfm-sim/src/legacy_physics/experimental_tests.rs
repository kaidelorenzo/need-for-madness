//! Check the experimental boundary without prescribing cross-rate trajectories.
use super::*;
use crate::input::Input;

fn body() -> Body {
    crate::race::Simulation::new(crate::race::Track::default())
        .snapshot()
        .cars
        .remove(0)
        .body
}

#[test]
fn experimental_scaling_is_identity_for_authored_ground_updates() {
    let mut baseline = VehicleDynamics::default();
    let mut experimental = baseline.clone();
    let mut a = body();
    let mut b = a.clone();
    let mut ia = Integration::default();
    let mut ib = ia.clone();
    let mut ra = PhysicsRandom::new(42);
    let mut rb = ra.clone();
    for frame in 0..300 {
        let input = Input::from_bits(
            Input::UP
                | if frame % 100 < 50 {
                    Input::LEFT
                } else {
                    Input::RIGHT
                },
        )
        .unwrap();
        advance_motion(
            &mut baseline,
            &mut a,
            input,
            TORNADO,
            &[],
            &mut ra,
            &mut MotionStep::new(Step::SOURCE, &mut ia),
        );
        advance_motion(
            &mut experimental,
            &mut b,
            input,
            TORNADO,
            &[],
            &mut rb,
            &mut MotionStep::new(Step::SOURCE.with_experimental_scaling(true), &mut ib),
        );
        finish_stunts(&mut baseline, &mut a, TORNADO, Step::SOURCE, &mut ia);
        finish_stunts(
            &mut experimental,
            &mut b,
            TORNADO,
            Step::SOURCE.with_experimental_scaling(true),
            &mut ib,
        );
        assert_eq!(baseline, experimental, "physics at source update {frame}");
        assert_eq!(a, b, "body at source update {frame}");
        assert_eq!(ia, ib);
        assert_eq!(ra, rb);
    }
}

#[test]
fn angled_ground_impacts_keep_the_java_rebound_with_either_flag() {
    for hz in [21, 60, 120, 240] {
        for enabled in [false, true] {
            for angle in [0.0, 20.0, 60.0] {
                let timing = Step::at(hz).with_experimental_scaling(enabled);
                let mut body = body();
                body.y = 300.0;
                body.xy = angle;
                let mut physics = VehicleDynamics {
                    pxy: angle,
                    scy: [80.0; 4],
                    ..Default::default()
                };
                let mut integration = Integration::default();
                let mut random = PhysicsRandom::new(0);
                advance_motion(
                    &mut physics,
                    &mut body,
                    Input::NEUTRAL,
                    TORNADO,
                    &[],
                    &mut random,
                    &mut MotionStep::new(timing, &mut integration),
                );
                let incoming = 80.0 + 7.0 * timing.scale;
                let factor = (TORNADO.bounce + (sin(angle).abs() / 3.0).min(0.4)).max(1.1);
                let expected = incoming - (incoming * factor).abs();
                for velocity in physics.scy {
                    assert!(
                        (velocity - expected).abs() < 0.001,
                        "{hz} Hz experimental={enabled} angle={angle}: {velocity} vs {expected}"
                    );
                }
            }
        }
    }
}

#[test]
fn experimental_corrections_and_noise_use_separate_scalings() {
    let timing = Step {
        scale: 0.25,
        experimental_scaling: true,
    };
    let mut integration = Integration::default();
    let step = MotionStep::new(timing, &mut integration);
    assert!((step.adjustment(8.0) - 2.0).abs() < 1e-6);
    assert!((step.noise(8.0) - 4.0).abs() < 1e-6);
    assert!((step.rate_from_change(8.0) - 32.0).abs() < 1e-6);
    let mut integration = Integration::default();
    let baseline = MotionStep::new(timing.with_experimental_scaling(false), &mut integration);
    assert!((baseline.adjustment(8.0) - 8.0).abs() < 1e-6);
    assert!((baseline.noise(8.0) - 8.0).abs() < 1e-6);
    assert!((baseline.rate_from_change(8.0) - 8.0).abs() < 1e-6);
}

#[test]
fn experimental_down_release_deliberately_fixes_the_source_guard_at_authored_time() {
    let mut pitches = Vec::new();
    for enabled in [false, true] {
        let mut body = body();
        body.y = -1_000_000.0;
        let mut physics = VehicleDynamics {
            loop_state: 2,
            ucomp: -2.0,
            dcomp: 4.0,
            ..Default::default()
        };
        let mut integration = Integration::default();
        advance_motion(
            &mut physics,
            &mut body,
            Input::NEUTRAL,
            TORNADO,
            &[],
            &mut PhysicsRandom::new(0),
            &mut MotionStep::new(
                Step::SOURCE.with_experimental_scaling(enabled),
                &mut integration,
            ),
        );
        let expected = if enabled { 3.5 } else { 4.0 };
        assert!((physics.dcomp - expected).abs() < 1e-6);
        pitches.push(physics.pzy);
    }
    assert!(
        pitches[1] < pitches[0],
        "the guard fix must change actual pitch response too"
    );
}
