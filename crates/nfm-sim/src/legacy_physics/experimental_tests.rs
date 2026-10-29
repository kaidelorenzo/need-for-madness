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
fn angled_ground_impacts_keep_restitution_in_the_active_velocity_convention() {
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
                // The experimental flow has dy/dt = stored_rate + g/2.
                // Impulse deltas are unchanged by this affine frame conversion.
                let motion_incoming = incoming + if enabled { 7.0 / 2.0 } else { 0.0 };
                let expected = incoming - (motion_incoming * factor).abs();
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
        scheduled_roughness: false,
    };
    let mut integration = Integration::default();
    let step = MotionStep::new(timing, &mut integration);
    assert!((step.adjustment(8.0) - 2.0).abs() < 1e-6);
    assert!((step.noise(8.0) - 4.0).abs() < 1e-6);
    assert!((step.heading_rate_from_change(8.0) - 32.0).abs() < 1e-6);
    let mut integration = Integration::default();
    let baseline = MotionStep::new(timing.with_experimental_scaling(false), &mut integration);
    assert!((baseline.adjustment(8.0) - 8.0).abs() < 1e-6);
    assert!((baseline.noise(8.0) - 8.0).abs() < 1e-6);
    assert!((baseline.heading_rate_from_change(8.0) - 8.0).abs() < 1e-6);
}

#[test]
fn static_slope_overlap_does_not_turn_into_an_inverse_timestep_launch() {
    for longitudinal in [false, true] {
        let response = |timing: Step| {
            let mut body = body();
            body.x = 0.0;
            body.z = 0.0;
            body.y =
                -1000.0 - f32::from(i16::try_from(body.geometry.grat).unwrap()) / cos(30.0) + 20.0;
            body.xy = if longitudinal { 0.0 } else { 30.0 };
            body.zy = if longitudinal { 30.0 } else { 0.0 };
            let mut physics = VehicleDynamics {
                pxy: body.xy,
                pzy: body.zy,
                ..Default::default()
            };
            let tracker = Tracker {
                y: -1000,
                xy: if longitudinal { 0 } else { 30 },
                zy: if longitudinal { -30 } else { 0 },
                radx: 2000,
                rady: 1000,
                radz: 2000,
                x: 0,
                z: 0,
                skid: 0,
                damage: 0,
                notwall: false,
            };
            advance_motion(
                &mut physics,
                &mut body,
                Input::NEUTRAL,
                TORNADO,
                &[tracker],
                &mut PhysicsRandom::new(0),
                &mut MotionStep::new(timing, &mut Integration::default()),
            );
            assert!(physics.wtouch);
            physics.scy.iter().sum::<f32>() / 4.0 - 7.0 * timing.scale
        };
        let native = response(Step::SOURCE.with_experimental_scaling(true));
        for hz in [21, 60, 120, 240] {
            let step = Step::at(hz).with_experimental_scaling(true);
            let actual = response(step);
            // Same stationary overlap. Only gravity's integrated displacement
            // differs: g*h²; rotation of the plane and its divisor cannot amplify it.
            let gravity_displacement_difference = 7.0 * (1.0 - step.scale * step.scale).abs();
            assert!(
                (actual - native).abs() <= gravity_displacement_difference + 0.01,
                "{hz} Hz longitudinal={longitudinal}: overlap feedback {actual} vs {native}"
            );
        }
    }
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
