//! Origin reconstruction must invert a rigid pose rather than translate it again.
use super::{contact_trace, *};
use crate::input::Input;

fn seed() -> (Body, VehicleDynamics) {
    (
        Body {
            x: 0.0,
            y: -19820.0,
            z: 0.0,
            xz: 0.0,
            xy: 0.0,
            zy: -60.0,
            wxz: 0.0,
            geometry: crate::car::CarDefinition::tornado().geometry(),
            polygons: Vec::new().into(),
            max_radius: 220,
        },
        VehicleDynamics {
            pzy: -60.0,
            mtouch: false,
            wtouch: false,
            ..VehicleDynamics::default()
        },
    )
}

fn step(
    body: &mut Body,
    physics: &mut VehicleDynamics,
    timing: Step,
    integration: &mut Integration,
    random: &mut PhysicsRandom,
) {
    advance_motion(
        physics,
        body,
        Input::NEUTRAL,
        TORNADO,
        &[],
        random,
        &mut MotionStep::new(timing, integration),
    );
    finish_stunts(physics, body, TORNADO, timing, integration);
    contact_trace::record("final", physics, body, body.geometry.grat, None);
}

#[test]
fn java_free_fall_reconstruction_translates_again_despite_unchanged_orientation() {
    let (mut body, mut physics) = seed();
    let mut integration = Integration::default();
    let mut random = PhysicsRandom::default();
    let phases = contact_trace::capture(|| {
        for _ in 0..6 {
            step(
                &mut body,
                &mut physics,
                Step::SOURCE,
                &mut integration,
                &mut random,
            );
        }
    });
    contact_trace::assert_java_phases(
        include_str!("../../tests/fixtures/free_fall_origin_steps.csv"),
        &phases,
    );
    let projected = phases.iter().find(|p| p.stage == "projected").unwrap();
    let rebuilt = phases.iter().find(|p| p.stage == "reconstructed").unwrap();
    assert_eq!(projected.pose, rebuilt.pose);
    assert_eq!(projected.velocity, rebuilt.velocity);
    assert!(rebuilt.velocity.into_iter().all(|v| v > 0.0));
    assert!(
        rebuilt.origin[1] < projected.origin[1],
        "source origin moves upward despite gravity"
    );
    assert_eq!(
        rebuilt.origin[2], 23.0,
        "source also moves horizontally with zero horizontal velocity"
    );
}

#[test]
fn java_bug_fix_inverts_the_actual_anchors_without_changing_gravity_or_pose() {
    for timing in std::iter::once(Step::SOURCE).chain([20, 21, 59, 60, 120, 144, 240].map(Step::at))
    {
        for experimental in [false, true] {
            let timing = timing.with_experimental_scaling(experimental);
            let (mut source_body, mut source_physics) = seed();
            let (mut fixed_body, mut fixed_physics) = seed();
            // Keep coordinates modest for the fractional-displacement contract.
            source_body.y = -1000.0;
            fixed_body.y = -1000.0;
            let source = contact_trace::capture(|| {
                step(
                    &mut source_body,
                    &mut source_physics,
                    timing,
                    &mut Integration::default(),
                    &mut PhysicsRandom::default(),
                );
            });
            let fixed = contact_trace::capture(|| {
                step(
                    &mut fixed_body,
                    &mut fixed_physics,
                    timing.with_java_bug_fixes(true),
                    &mut Integration::default(),
                    &mut PhysicsRandom::default(),
                );
            });
            let phase = |trace: &[contact_trace::Sample], name| {
                trace.iter().find(|p| p.stage == name).unwrap().clone()
            };
            assert_eq!(
                phase(&source, "projected").points,
                phase(&fixed, "projected").points
            );
            assert_eq!(
                phase(&source, "projected").velocity,
                phase(&fixed, "projected").velocity
            );
            assert_eq!(
                phase(&source, "reconstructed").pose,
                phase(&fixed, "reconstructed").pose
            );
            let h = f64::from(timing.authored_dt);
            let expected_dy = if experimental { 3.5 } else { 7.0 } * h * h;
            // Source arithmetic still narrows the recovered origin to an integer.
            let tolerance = if timing.uses_source_arithmetic() {
                1.002
            } else {
                0.002
            };
            assert!(
                (f64::from(fixed_body.y + 1000.0) - expected_dy).abs() < tolerance,
                "h={} experimental={experimental}: y={} expected_dy={expected_dy}",
                timing.authored_dt,
                fixed_body.y
            );
            assert!(fixed_body.x.abs() < 0.002 && fixed_body.z.abs() < 0.002);
        }
    }
}
