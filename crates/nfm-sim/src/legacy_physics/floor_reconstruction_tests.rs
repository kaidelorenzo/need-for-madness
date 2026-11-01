//! Trace floor projection separately from rebuilding Java's temporary probes.
use super::{chassis::Orientation, contact_trace, *};
use crate::input::Input;

fn falling_car(roll: f32, descent: f32) -> (Body, VehicleDynamics) {
    let geometry = crate::car::CarDefinition::tornado().geometry();
    let points = chassis::wheel_points(
        geometry,
        geometry.grat,
        Orientation {
            heading: 0.0,
            roll,
            pitch: 0.0,
        },
        [0.0; 3],
    );
    let lowest = points[1].into_iter().fold(f32::NEG_INFINITY, f32::max);
    (
        Body {
            x: 0.0,
            y: 250.0 - 20.0 - lowest,
            z: 0.0,
            xz: 0.0,
            xy: roll,
            zy: 0.0,
            wxz: 0.0,
            geometry,
            polygons: Vec::new().into(),
            max_radius: 220,
        },
        VehicleDynamics {
            pxy: roll,
            scy: [descent; 4],
            mtouch: false,
            wtouch: false,
            ..VehicleDynamics::default()
        },
    )
}

fn source_trace(descent: f32, ticks: usize) -> Vec<contact_trace::Sample> {
    let (mut body, mut physics) = falling_car(-30.0, descent);
    body.y = body.y.floor(); // Java fixture starts from an integer origin.
    let mut integration = Integration::default();
    let mut rng = PhysicsRandom::default();
    contact_trace::capture(|| {
        for _ in 0..ticks {
            physics.power = 98.0;
            advance_motion(
                &mut physics,
                &mut body,
                Input::NEUTRAL,
                TORNADO,
                &[],
                &mut rng,
                &mut MotionStep::new(Step::SOURCE, &mut integration),
            );
            finish_stunts(
                &mut physics,
                &mut body,
                TORNADO,
                Step::SOURCE,
                &mut integration,
            );
            contact_trace::record("final", &physics, &body, body.geometry.grat, None);
        }
    })
}

#[test]
fn whole_floor_impact_and_its_reentry_match_java_phase_by_phase() {
    let phases = source_trace(100.0, 6);
    contact_trace::assert_java_phases(
        include_str!("../../tests/fixtures/landing_floor_projection_steps.csv"),
        &phases,
    );
    let first = &phases[..7];
    let projected = first.iter().find(|p| p.stage == "projected").unwrap();
    let rebuilt = first.iter().find(|p| p.stage == "reconstructed").unwrap();
    assert_eq!(projected.points[1], [250.0; 4]);
    assert!(rebuilt.points[1].into_iter().any(|y| y > 250.0));
    assert_eq!(projected.velocity, rebuilt.velocity);
    // Angle normalization changes -30 to 330, not the car's orientation.
    assert_eq!((rebuilt.pose[0] - projected.pose[0]).rem_euclid(360.0), 0.0);
    let second = &phases[7..14];
    let incoming = second.iter().find(|p| p.stage == "collision").unwrap();
    let projected = second.iter().find(|p| p.stage == "projected").unwrap();
    assert!(incoming.velocity.into_iter().all(|v| v < 0.0));
    assert_ne!(
        incoming.points, projected.points,
        "source speculative skin must be exercised"
    );
    assert_eq!(
        incoming.velocity, projected.velocity,
        "projection must not add a second kick"
    );
}

#[test]
fn full_floor_projection_rebuilds_the_retained_tilt_without_an_extra_impulse() {
    for step in [Step::SOURCE, Step::at(20), Step::at(21)] {
        for experimental in [false, true] {
            for fixes in [false, true] {
                let step = step
                    .with_experimental_scaling(experimental)
                    .with_java_bug_fixes(fixes);
                let (mut body, mut physics) = falling_car(-30.0, 100.0);
                if step.uses_source_arithmetic() {
                    body.y = body.y.floor();
                }
                let mut integration = Integration::default();
                let mut rng = PhysicsRandom::default();
                let phases = contact_trace::capture(|| {
                    advance_motion(
                        &mut physics,
                        &mut body,
                        Input::NEUTRAL,
                        TORNADO,
                        &[],
                        &mut rng,
                        &mut MotionStep::new(step, &mut integration),
                    );
                });
                let projected = phases.iter().find(|p| p.stage == "projected").unwrap();
                let rebuilt = contact_trace::assert_floor_repair(&phases);
                assert_eq!(projected.points[1], [250.0; 4]);
                assert!(projected.velocity.into_iter().all(|v| v < 0.0));
                // Exact equality is the source angular controller's guard.
                assert_eq!(projected.velocity, [projected.velocity[0]; 4]);
                assert_eq!(projected.velocity, rebuilt.velocity);
                assert_eq!((rebuilt.pose[0] - projected.pose[0]).rem_euclid(360.0), 0.0);
                // With no pitch, centered transverse anchors give +/- half the
                // vertical wheel spread about the projected centroid. Source
                // integer origin narrowing contributes only a common offset.
                let mean = |values: [f32; 4]| values.into_iter().map(f64::from).sum::<f64>() / 4.0;
                let expected_half_spread = 65.0 * 30.0_f64.to_radians().sin();
                let center = mean(rebuilt.points[1]);
                for (k, y) in rebuilt.points[1].into_iter().enumerate() {
                    let expected = if k == 0 || k == 2 {
                        expected_half_spread
                    } else {
                        -expected_half_spread
                    };
                    assert!((f64::from(y) - center - expected).abs() < 0.002);
                }
                let centroid_error = center - 250.0;
                if step.uses_source_arithmetic() {
                    assert!(centroid_error > -1.0 && centroid_error <= 0.0);
                } else {
                    assert!(centroid_error.abs() < 0.002);
                }
                let next = contact_trace::capture(|| {
                    advance_motion(
                        &mut physics,
                        &mut body,
                        Input::NEUTRAL,
                        TORNADO,
                        &[],
                        &mut rng,
                        &mut MotionStep::new(step, &mut integration),
                    );
                });
                let incoming = next.iter().find(|p| p.stage == "collision").unwrap();
                let projected = next.iter().find(|p| p.stage == "projected").unwrap();
                assert!(incoming.velocity.into_iter().all(|v| v < 0.0));
                assert_eq!(incoming.velocity, projected.velocity);
                println!(
                    "FULL_FLOOR h={} experimental={experimental} java_bug_fixes={fixes} centroid_error_cm={centroid_error:.6} lower_corner_depth_cm={:.6}",
                    step.authored_dt,
                    center + expected_half_spread - 250.0
                );
            }
        }
    }
}

#[test]
fn saved_side_first_overlap_splits_into_rotation_travel_and_projection_residuals() {
    let mean = |values: [f32; 4]| values.into_iter().map(f64::from).sum::<f64>() / 4.0;
    for (hz, experimental, descent) in [
        (20, false, 10.0),
        (60, true, 10.0),
        (120, true, 100.0),
        (240, true, 100.0),
    ] {
        for fixes in [false, true] {
            let step = Step::at(hz)
                .with_experimental_scaling(experimental)
                .with_java_bug_fixes(fixes);
            let (mut body, mut physics) = falling_car(-30.0, descent);
            let mut integration = Integration::default();
            let mut rng = PhysicsRandom::default();
            let mut witnessed = false;
            for tick in 1..=hz {
                let phases = contact_trace::capture(|| {
                    advance_motion(
                        &mut physics,
                        &mut body,
                        Input::NEUTRAL,
                        TORNADO,
                        &[],
                        &mut rng,
                        &mut MotionStep::new(step, &mut integration),
                    );
                    finish_stunts(&mut physics, &mut body, TORNADO, step, &mut integration);
                });
                let phase = |name| phases.iter().find(|p| p.stage == name).unwrap();
                let rebuilt = phase("reconstructed");
                if !rebuilt.points[1].into_iter().any(|y| y > 250.1) {
                    continue;
                }
                let start = phase(if experimental { "probe_start" } else { "entry" });
                let free = phase("collision");
                let projected = phase("projected");
                assert!(projected.points[1].into_iter().all(|y| y <= 250.0));
                assert_eq!(projected.velocity, rebuilt.velocity);
                assert_eq!(start.pose[1], 0.0);
                assert_eq!(rebuilt.pose[1], 0.0);
                assert!((mean(projected.points[1]) - mean(rebuilt.points[1])).abs() < 0.002);
                let travel = std::array::from_fn(|k| free.points[1][k] - start.points[1][k]);
                let correction =
                    std::array::from_fn(|k| projected.points[1][k] - free.points[1][k]);
                for k in 0..4 {
                    // Rebuilding discards the nonrigid part of both relative
                    // travel and projection; the new pose also changes shape.
                    let rotation = f64::from(body.geometry.keyx[k])
                        * (f64::from(sin(rebuilt.pose[0])) - f64::from(sin(start.pose[0])));
                    let relative_travel = mean(travel) - f64::from(travel[k]);
                    let relative_projection = mean(correction) - f64::from(correction[k]);
                    let observed = f64::from(rebuilt.points[1][k] - projected.points[1][k]);
                    assert!(
                        (observed - rotation - relative_travel - relative_projection).abs() < 0.002
                    );
                    if rebuilt.points[1][k] > 250.1 {
                        println!(
                            "FLOOR_RESIDUAL hz={hz} experimental={experimental} java_bug_fixes={fixes} tick={tick} wheel={k} projected_y={} rebuilt_y={} rotation_cm={rotation:.6} travel_cm={relative_travel:.6} projection_cm={relative_projection:.6}",
                            projected.points[1][k], rebuilt.points[1][k]
                        );
                    }
                }
                witnessed = true;
                break;
            }
            // A bug repair may remove the saved overlap. Keep its original
            // reproducer strict on the unchanged ordinary path with fixes off;
            // a revised experimental clock may remove the saved overlap too.
            // Validate the decomposition wherever an overlap still occurs.
            if !fixes && !experimental {
                assert!(
                    witnessed,
                    "{hz} Hz descent={descent}: saved overlap was not reproduced"
                );
            }
            println!(
                "FLOOR_RESIDUAL_OUTCOME hz={hz} experimental={experimental} java_bug_fixes={fixes} witnessed={witnessed}"
            );
        }
    }
}

#[test]
fn staggered_floor_impact_reconstruction_matches_java_phase_by_phase() {
    let phases = source_trace(10.0, 8);
    contact_trace::assert_java_phases(
        include_str!("../../tests/fixtures/landing_staggered_floor_steps.csv"),
        &phases,
    );
    assert!(
        phases
            .iter()
            .filter(|p| p.stage == "projected")
            .all(|p| p.points[1].into_iter().all(|y| y <= 250.0))
    );
    assert!(
        phases
            .iter()
            .filter(|p| p.stage == "reconstructed")
            .any(|p| p.points[1].into_iter().any(|y| y > 250.0))
    );
}

#[test]
fn rebuilding_a_floor_contact_does_not_put_the_repaired_rigid_anchors_back_under_ground() {
    for hz in [20, 21, 60, 120, 240] {
        for roll in [-60.0, -30.0, 30.0, 60.0] {
            for descent in [100.0, 220.0, 600.0] {
                let (mut body, mut physics) = falling_car(roll, descent);
                let timing = Step::at(hz)
                    .with_experimental_scaling(true)
                    .with_java_bug_fixes(true);
                let mut integration = Integration::default();
                let mut rng = PhysicsRandom::default();
                let mut touched = false;
                for tick in 0..hz / 2 {
                    let phases = contact_trace::capture(|| {
                        advance_motion(
                            &mut physics,
                            &mut body,
                            Input::NEUTRAL,
                            TORNADO,
                            &[],
                            &mut rng,
                            &mut MotionStep::new(timing, &mut integration),
                        );
                    });
                    let projected = phases.iter().find(|p| p.stage == "projected").unwrap();
                    if !projected.support[1] {
                        continue;
                    }
                    touched = true;
                    let rebuilt = phases.iter().find(|p| p.stage == "reconstructed").unwrap();
                    contact_trace::assert_floor_repair(&phases);
                    let deepest = rebuilt.points[1]
                        .into_iter()
                        .fold(f32::NEG_INFINITY, f32::max);
                    let roundoff = 16.0
                        * f64::from(f32::EPSILON)
                        * (f64::from(body.y.abs()) + f64::from(body.max_radius) + 250.0);
                    assert!(
                        f64::from(deepest) <= 250.0 + roundoff,
                        "{hz} Hz roll={roll} descent={descent} tick={tick}: repaired contacts became a buried rigid anchor at {deepest}"
                    );
                    assert_eq!(
                        rebuilt.velocity, projected.velocity,
                        "position repair must not invent another impulse"
                    );
                }
                assert!(touched);
            }
        }
    }
}
