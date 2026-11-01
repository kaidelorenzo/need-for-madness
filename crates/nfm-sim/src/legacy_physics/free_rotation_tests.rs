//! Native free-rotation behavior and the rigid rebuild's relative-motion residual.
#![allow(
    clippy::float_cmp,
    clippy::cast_precision_loss,
    reason = "Exact native fixture fields and bounded original model coordinates"
)]
use super::{contact_trace, *};
use crate::input::Input;

fn state(axis: usize, angle: f32, difference: f32) -> (Body, VehicleDynamics) {
    let geometry = crate::car::CarDefinition::tornado().geometry();
    let mut body = Body {
        x: 0.0,
        y: -10_000.0,
        z: 0.0,
        xz: 0.0,
        xy: 0.0,
        zy: 0.0,
        wxz: 0.0,
        geometry,
        polygons: Vec::new().into(),
        max_radius: 220,
    };
    let mut physics = VehicleDynamics::for_geometry(geometry, TORNADO);
    if axis == 0 {
        body.zy = angle;
        physics.pzy = angle;
    } else {
        body.xy = angle;
        physics.pxy = angle;
    }
    physics.scy = std::array::from_fn(|wheel| {
        let shifted = if axis == 0 {
            wheel >= 2
        } else {
            wheel == 1 || wheel == 3
        };
        135.0 + if shifted { difference } else { 0.0 }
    });
    (body, physics)
}

#[test]
fn frozen_free_rotation_matches_independent_java_across_axes_tilts_and_relative_wheel_rates() {
    for row in include_str!("../../tests/fixtures/free_rotation.csv")
        .lines()
        .skip(1)
    {
        let values: Vec<_> = row.split(',').collect();
        assert_eq!(values.len(), 9);
        let axis: usize = values[0].parse().unwrap();
        let value = |column: usize| values[column].parse::<f32>().unwrap();
        let (mut body, mut physics) = state(axis, value(1), value(2));
        advance_motion(
            &mut physics,
            &mut body,
            Input::NEUTRAL,
            TORNADO,
            &[],
            &mut PhysicsRandom::default(),
            &mut MotionStep::new(Step::SOURCE, &mut Integration::default()),
        );
        let after = if axis == 0 { physics.pzy } else { physics.pxy };
        assert_eq!(after - value(1), value(3), "{row}");
        for wheel in 0..4 {
            assert_eq!(physics.scy[wheel], value(4 + wheel), "{row}");
        }
        assert_eq!(body.y, value(8), "{row}");
        assert!(!physics.wtouch);
    }
}

#[test]
fn weak_rotation_discards_relative_probe_travel_while_preserving_the_centroid() {
    for h in [1.0, crate::race::LEGACY_UPDATES_PER_SECOND / 120.0] {
        let (mut body, mut physics) = state(0, 3.0, -185.0);
        let step = Step {
            authored_dt: h,
            ..Step::SOURCE
        }
        .with_experimental_scaling(true)
        .with_java_bug_fixes(true);
        let trace = contact_trace::capture(|| {
            advance_motion(
                &mut physics,
                &mut body,
                Input::NEUTRAL,
                TORNADO,
                &[],
                &mut PhysicsRandom::default(),
                &mut MotionStep::new(step, &mut Integration::default()),
            );
        });
        let phase = |name| trace.iter().find(|sample| sample.stage == name).unwrap();
        let free = phase("free");
        let projected = phase("projected");
        let rebuilt = phase("reconstructed");
        assert_eq!(free.points, projected.points);
        assert_eq!(free.velocity, rebuilt.velocity);
        assert!(!physics.wtouch);
        assert!((physics.pzy - (3.0 - h)).abs() < 0.00001);
        let relative = |points: [[f32; 4]; 3]| points[1][2] - points[1][0];
        assert!(
            relative(free.points) < 0.0,
            "predicted front passed below rear"
        );
        assert!(
            relative(rebuilt.points) > 0.0,
            "weak source response retained opposite rigid tilt"
        );
        let mean = |points: [[f32; 4]; 3]| points[1].into_iter().sum::<f32>() / 4.0;
        assert!((mean(projected.points) - mean(rebuilt.points)).abs() < 0.002);
        println!(
            "FREE_REBUILD h={h:.6} pitch={:.6} free_relative={:.6} rebuilt_relative={:.6} erased_relative={:.6}",
            physics.pzy,
            relative(free.points),
            relative(rebuilt.points),
            relative(rebuilt.points) - relative(free.points)
        );
    }
}
