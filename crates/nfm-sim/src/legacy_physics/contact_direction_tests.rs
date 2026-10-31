//! Source bug: reflected channel ordering can turn away from contact projection.
use super::{contact_trace, *};
use crate::input::Input;

fn seed() -> (Body, VehicleDynamics) {
    (
        Body {
            x: 0.0,
            y: 169.0,
            z: 1325.0,
            xz: 0.0,
            xy: 0.0,
            zy: 25.0,
            wxz: 0.0,
            geometry: crate::car::CarDefinition::tornado().geometry(),
            polygons: Vec::new().into(),
            max_radius: 220,
        },
        VehicleDynamics {
            pzy: 25.0,
            wtouch: true,
            mtouch: false,
            scy: [-15.467_069, -15.467_069, -7.181_020_7, -7.181_020_7],
            ..VehicleDynamics::default()
        },
    )
}

fn movement(step: Step, y: f32) -> Vec<contact_trace::Sample> {
    let (mut body, mut physics) = seed();
    body.y = y;
    let mut integration = Integration::default();
    contact_trace::capture(|| {
        advance_motion(
            &mut physics,
            &mut body,
            Input::NEUTRAL,
            TORNADO,
            &[],
            &mut PhysicsRandom::default(),
            &mut MotionStep::new(step, &mut integration),
        );
        finish_stunts(&mut physics, &mut body, TORNADO, step, &mut integration);
        contact_trace::record("final", &physics, &body, body.geometry.grat, None);
    })
}

#[test]
fn source_contact_turn_away_from_projection_is_reproduced_in_java() {
    let phases = movement(Step::SOURCE, 169.0);
    contact_trace::assert_java_phases(
        include_str!("../../tests/fixtures/contact_direction.csv"),
        &phases,
    );
    let projected = phases.iter().find(|p| p.stage == "projected").unwrap();
    let aligned = phases.iter().find(|p| p.stage == "aligned").unwrap();
    assert!(projected.velocity.into_iter().all(|v| v < 0.0));
    assert_eq!(projected.points[1][2], 250.0);
    assert_eq!(aligned.pose[1], 37.0);
    assert!(
        aligned.pose[1] > projected.pose[1],
        "source must reproduce the turn away from its projected patch"
    );
}

#[test]
fn java_bug_fix_reverses_contact_direction_without_changing_its_strength_or_impulses() {
    for timing in std::iter::once(Step::SOURCE).chain([20, 21, 59, 60, 120, 144, 240].map(Step::at))
    {
        for experimental in [false, true] {
            let step = timing.with_experimental_scaling(experimental);
            let source = movement(step, 169.0);
            let fixed = movement(step.with_java_bug_fixes(true), 169.0);
            let phase = |trace: &[contact_trace::Sample], name| {
                trace.iter().find(|p| p.stage == name).unwrap().clone()
            };
            let projected = phase(&source, "projected");
            let fixed_projected = phase(&fixed, "projected");
            let aligned = phase(&source, "aligned");
            let fixed_aligned = phase(&fixed, "aligned");
            assert_eq!(projected.points, fixed_projected.points);
            assert_eq!(projected.velocity, fixed_projected.velocity);
            let turn = aligned.pose[1] - projected.pose[1];
            let fixed_turn = fixed_aligned.pose[1] - fixed_projected.pose[1];
            assert!(turn > 0.0);
            assert!(
                fixed_turn < 0.0,
                "experimental={experimental}: contact still turns away by {fixed_turn}"
            );
            // Subtracting the two f32 poses introduces different cancellation
            // roundoff after positive and negative additions to the same origin.
            let rounding = 2.0
                * f32::EPSILON
                * aligned.pose[1]
                    .abs()
                    .max(fixed_aligned.pose[1].abs())
                    .max(projected.pose[1].abs());
            assert!(
                (fixed_turn + turn).abs() <= rounding,
                "repair only the direction, not the authored magnitude"
            );
            let free_source = movement(step, -1000.0);
            let free_fixed = movement(step.with_java_bug_fixes(true), -1000.0);
            assert_eq!(
                phase(&free_source, "aligned").pose,
                phase(&free_fixed, "aligned").pose,
                "free rotation must keep the source velocity-order sign"
            );
        }
    }
}
