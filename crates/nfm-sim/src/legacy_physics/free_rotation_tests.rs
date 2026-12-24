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
        for (wheel, &velocity) in physics.scy.iter().enumerate() {
            assert_eq!(velocity, value(4 + wheel), "{row}");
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

#[test]
#[ignore = "bounded free interval report; subdivision is an observation, not Java endpoint parity"]
fn report_free_rotation_over_equal_elapsed_intervals() {
    for axis in [0, 1] {
        for angle in [53.376_774, 10.0, 3.0, 0.0, -3.0] {
            for subdivisions in [1_u32, 2, 6, 12, 48, 192] {
                let (mut body, mut physics) = state(axis, angle, -185.223_02);
                let h = 1.0 / subdivisions as f32;
                let step = Step {
                    authored_dt: h,
                    ..Step::SOURCE
                }
                .with_experimental_scaling(true)
                .with_java_bug_fixes(true);
                let mut integration = Integration::default();
                let mut random = PhysicsRandom::default();
                let mut weak = 0;
                let mut peak_turn = 0.0_f32;
                for _ in 0..subdivisions {
                    let before = if axis == 0 { physics.pzy } else { physics.pxy };
                    advance_motion(
                        &mut physics,
                        &mut body,
                        Input::NEUTRAL,
                        TORNADO,
                        &[],
                        &mut random,
                        &mut MotionStep::new(step, &mut integration),
                    );
                    let after = if axis == 0 { physics.pzy } else { physics.pxy };
                    let turn = (after - before).abs();
                    if (turn - h).abs() < 0.00001 {
                        weak += 1;
                    }
                    peak_turn = peak_turn.max(turn);
                    assert!(!physics.wtouch);
                }
                let after = if axis == 0 { physics.pzy } else { physics.pxy };
                println!(
                    "FREE_INTERVAL axis={axis} angle={angle:.6} n={subdivisions} final={after:.6} total={:.6} weak={weak} peak={peak_turn:.6}",
                    after - angle
                );
            }
        }
    }
}

#[test]
fn free_rotation_subdivision_preserves_ballistic_centroid_and_wheel_rate_differences() {
    for axis in [0, 1] {
        for angle in [-53.376_774, -3.0, 0.0, 3.0, 10.0, 53.376_774] {
            for subdivisions in [1_u32, 2, 6, 12, 48] {
                let (mut body, mut physics) = state(axis, angle, -185.223_02);
                body.y = -1_000.0;
                let initial_velocity = physics.scy;
                let centroid = |body: &Body, physics: &VehicleDynamics| {
                    let points = chassis::wheel_points(
                        body.geometry,
                        body.geometry.grat,
                        chassis::Orientation {
                            heading: body.xz,
                            roll: physics.pxy,
                            pitch: physics.pzy,
                        },
                        [body.x, body.y, body.z],
                    );
                    points[1].into_iter().map(f64::from).sum::<f64>() / 4.0
                };
                let initial_centroid = centroid(&body, &physics);
                let initial_mean = initial_velocity.into_iter().map(f64::from).sum::<f64>() / 4.0;
                let h = 1.0 / subdivisions as f32;
                let step = Step {
                    authored_dt: h,
                    ..Step::SOURCE
                }
                .with_experimental_scaling(true)
                .with_java_bug_fixes(true);
                let mut integration = Integration::default();
                let mut random = PhysicsRandom::default();
                for _ in 0..subdivisions {
                    let before = if axis == 0 { physics.pzy } else { physics.pxy };
                    advance_motion(
                        &mut physics,
                        &mut body,
                        Input::NEUTRAL,
                        TORNADO,
                        &[],
                        &mut random,
                        &mut MotionStep::new(step, &mut integration),
                    );
                    let after = if axis == 0 { physics.pzy } else { physics.pxy };
                    // The authored compression curve is bounded at 90 degrees;
                    // no demand that this nonlinear response compose exactly.
                    assert!((after - before).abs() <= 90.0 * h + 0.00001);
                    assert!(!physics.wtouch);
                }
                for (velocity, initial) in physics.scy.into_iter().zip(initial_velocity) {
                    assert!((velocity - initial - 7.0).abs() < 0.001);
                }
                // Rotation/reconstruction cannot add centroid acceleration.
                // f32 probe coordinates are rebuilt on every substep; allow only
                // their accumulated rounding, not a gameplay-sized travel budget.
                let roundoff = 8.0
                    * f64::from(f32::EPSILON)
                    * initial_centroid.abs()
                    * f64::from(subdivisions);
                let error = centroid(&body, &physics) - initial_centroid - initial_mean - 3.5;
                assert!(
                    error.abs() <= roundoff,
                    "axis={axis} angle={angle} n={subdivisions}: centroid error {error}"
                );
            }
        }
    }
}

#[test]
fn rigid_probe_rebuilding_can_postpone_a_remaining_corner_contact_under_subdivision() {
    // Isolate the near-flat state *after* an uneven impact: three channels have
    // rebounded, one is still descending. No trick inputs, horizontal motion,
    // terrain trackers, visual interpolation or existing floor overlap.
    // Equal elapsed time does not imply equal virtual-probe collision reach.
    let compare = |subdivisions: u32| {
        let (mut body, mut physics) = state(0, 0.0, 0.0);
        body.y = 150.0;
        physics.scy = [140.0, -40.0, -40.0, -40.0];
        let h = 1.0 / subdivisions as f32;
        let step = Step {
            authored_dt: h,
            ..Step::SOURCE
        }
        .with_experimental_scaling(true)
        .with_java_bug_fixes(true);
        let mut integration = Integration::default();
        let mut random = PhysicsRandom::default();
        let mut contacts = 0;
        let mut erased = 0.0;
        for _ in 0..subdivisions {
            let trace = contact_trace::capture(|| {
                advance_motion(
                    &mut physics,
                    &mut body,
                    Input::NEUTRAL,
                    TORNADO,
                    &[],
                    &mut random,
                    &mut MotionStep::new(step, &mut integration),
                );
            });
            let phase = |stage| trace.iter().find(|s| s.stage == stage).unwrap();
            if physics.wtouch {
                contacts += 1;
            }
            // Measure a position residual, not an additional force: restoring
            // rigid geometry discards this corner's relative downward travel.
            erased += phase("projected").points[1][0] - phase("reconstructed").points[1][0];
        }
        (body, physics, contacts, erased)
    };
    let (_, coarse, coarse_contacts, _) = compare(1);
    assert_eq!(coarse_contacts, 1);
    assert!(coarse.scy[0] < 0.0);
    for subdivisions in [6, 12, 24] {
        let (_, fine, contacts, erased) = compare(subdivisions);
        assert_eq!(contacts, 0);
        for (actual, initial) in fine.scy.into_iter().zip([140.0, -40.0, -40.0, -40.0]) {
            assert!((actual - initial - 7.0).abs() < 0.001);
        }
        // The corner's excess downward rate is 140 - mean([140,-40,-40,-40])
        // = 135. Over the shared interval, only the rigid angular change survives.
        // Gravity is common to all channels, so it cancels from this residual.
        let roll = f64::from(fine.pxy).to_radians();
        let pitch = f64::from(fine.pzy).to_radians();
        let rigid_relative_y = -65.0 * roll.sin() * pitch.cos() - 101.0 * pitch.sin();
        assert!((f64::from(erased) - (135.0 - rigid_relative_y)).abs() < 0.003);
        assert!(fine.pxy.abs() < 2.0 && fine.pzy.abs() < 2.0);
    }
}

#[test]
fn post_contact_minimum_turn_has_the_same_authored_rate_under_subdivision() {
    // The captured split landing leaves only ~0.023 difference between the
    // front/rear channels. Native fixtures establish the source's 1° minimum,
    // including its discontinuity from an exactly equal pair. Isolate that
    // branch high above terrain, over exactly eight authored updates.
    for spread in [0.0, 0.011_413_574] {
        for divisions in [1_u32, 2, 6, 12, 24] {
            for fixes in [false, true] {
                let (mut body, mut physics) = state(0, 5.0, 0.0);
                physics.scy = [
                    -28.176_224 - spread,
                    -28.176_224 - spread,
                    -28.176_224 + spread,
                    -28.176_224 + spread,
                ];
                let timing = Step {
                    authored_dt: 1.0 / divisions as f32,
                    ..Step::SOURCE
                }
                .with_experimental_scaling(true)
                .with_java_bug_fixes(fixes);
                let mut integration = Integration::default();
                let mut random = PhysicsRandom::default();
                for _ in 0..8 * divisions {
                    advance_motion(
                        &mut physics,
                        &mut body,
                        Input::NEUTRAL,
                        TORNADO,
                        &[],
                        &mut random,
                        &mut MotionStep::new(timing, &mut integration),
                    );
                    assert!(!physics.wtouch);
                }
                let expected = if spread == 0.0 { 5.0 } else { 13.0 };
                let roundoff = 8.0 * f32::EPSILON * 13.0 * (8 * divisions) as f32;
                assert!(
                    (physics.pzy - expected).abs() <= roundoff,
                    "n={divisions} fixes={fixes} spread={spread}: {}",
                    physics.pzy
                );
            }
        }
    }
}

#[path = "pair_transfer_tests.rs"]
mod pair_transfer_tests;

#[path = "rotation_transfer_tests.rs"]
mod rotation_transfer_tests;
