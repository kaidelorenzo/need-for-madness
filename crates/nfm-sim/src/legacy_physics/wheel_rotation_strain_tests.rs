//! Constitutive-law contracts, independent of the geometric travel limit.
use super::{
    tests::{GEOMETRY, flat},
    *,
};
use crate::legacy_physics::chassis;

#[test]
fn exchanging_measured_and_rest_lengths_preserves_the_response_magnitude() {
    for ratio in [0.05_f64, 0.25, 0.5, 0.9, 0.9999] {
        let compression = 1.0 - ratio * ratio;
        let inverse = 1.0 / ratio;
        let tension = 1.0 - inverse * inverse;
        let angle = libm::acos(ratio);
        assert!((strain_radians(compression) - angle).abs() < 1e-10);
        assert!((strain_radians(tension) - angle).abs() < 1e-10);
    }
}

#[test]
fn positive_strain_keeps_the_exact_source_curve_including_saturation() {
    for q in [-0.0, 0.0, 1e-12, 0.01, 0.25, 0.75, 1.0, 2.0, 1000.0] {
        assert_eq!(
            strain_radians(q).to_bits(),
            chassis::compression_radians(q).to_bits()
        );
    }
}

#[test]
fn both_sides_have_the_same_square_root_limit_at_zero_strain() {
    for magnitude in [1e-4, 1e-6, 1e-8, 1e-12] {
        for q in [-magnitude, magnitude] {
            let coefficient = strain_radians(q) / libm::sqrt(magnitude);
            // Taylor remainders are O(|q|); allow only numerical roundoff beyond it.
            assert!((coefficient - 1.0).abs() <= magnitude + 4.0 * f64::EPSILON);
        }
    }
}

#[test]
fn a_fixed_free_strain_rate_uses_the_same_clock_at_different_durations() {
    let mut reference = None;
    for elapsed in [1.0_f32, 0.5, 0.173, 0.01] {
        for heading in [0.0, 37.0, 90.0] {
            let mut frame = flat(heading);
            frame.wheel_rotation = WheelRotation::CompressionWithStretch;
            // On a flat pair, normalized squared strain is proportional to
            // u²*h. Hold it fixed, rather than assuming the virtual channels
            // directly specify rigid-body angular velocity.
            let amplitude = 20.0 / elapsed.sqrt();
            let velocity = [amplitude, -amplitude, amplitude, -amplitude];
            frame.free_velocity = velocity;
            let mut free = frame.start;
            for (y, v) in free[1].iter_mut().zip(velocity) {
                *y += v * elapsed;
            }
            let (pitch, roll) =
                chassis::experimental_alignment(GEOMETRY, velocity, free, free, elapsed, frame);
            assert!(pitch.abs() < 1e-6);
            let rate = roll / elapsed;
            let authored = *reference.get_or_insert(rate);
            assert!(
                (rate - authored).abs() < 1e-4,
                "h={elapsed} heading={heading} rate={rate} authored={authored}"
            );
        }
    }
}

#[test]
fn projected_strain_crossing_zero_cannot_switch_to_a_finite_geometric_turn() {
    let start = [200.0, 0.0, 0.0];
    let free = [200.0, 200.0, 0.0];
    let axis = [0.0, 0.0, 1.0];
    for elapsed in [1.0_f32, 0.173, 0.01] {
        for q in [-1e-6_f64, 0.0, 1e-6] {
            let component = 200.0 * libm::sqrt((1.0 - q) / 2.0);
            let projected = [component, component, 0.0];
            let allowed = transverse_limit(elapsed, q, start, free, projected, axis, 1.0);
            if q < 0.0 {
                assert!(allowed > 30.0, "reproduce the old finite switch across q=0");
            }
            let actual = stretch_response(elapsed, q, elapsed, allowed);
            assert_eq!(
                actual.to_bits(),
                elapsed.to_bits(),
                "the source minimum owns this neighbourhood"
            );
        }
    }
}

#[test]
fn strain_response_cannot_exceed_geometric_permission_or_replace_the_source_minimum() {
    for elapsed in [1.0_f32, 0.173, 0.01] {
        for source_sign in [-1.0, 1.0] {
            let source = source_sign * elapsed;
            for allowed_sign in [-1.0, 1.0] {
                for factor in [1.0, 5.0, 100.0] {
                    let allowed = allowed_sign * elapsed * factor;
                    for q in [-1e-12, -0.04, -0.25, -1.0, -1000.0] {
                        let actual = stretch_response(source, q, elapsed, allowed);
                        assert!(actual.abs() >= source.abs());
                        assert!(actual.abs() <= allowed.abs());
                        if actual.abs() <= source.abs() {
                            assert_eq!(actual.to_bits(), source.to_bits());
                        } else {
                            assert_eq!(actual.signum().to_bits(), allowed.signum().to_bits());
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn a_tiny_projected_span_change_cannot_create_a_large_chassis_rotation_step() {
    // The free axles are stretched. A slope-style projection leaves their
    // direction practically fixed while their lengths cross the rest span.
    // The old hybrid jumps from the 1-degree minimum to roughly 35 degrees.
    let velocity = [100.0, 100.0, -100.0, -100.0];
    let mut frame = flat(0.0);
    frame.wheel_rotation = WheelRotation::CompressionWithStretch;
    frame.free_velocity = velocity;
    let mut free = frame.start;
    for (y, v) in free[1].iter_mut().zip(velocity) {
        *y += v;
    }
    let mut signs = [false; 2];
    for q in [-1e-6_f32, 1e-6] {
        let component = 200.0 * ((1.0 - q) / 2.0).sqrt();
        let mut projected = frame.start;
        projected[1] = [
            component / 2.0,
            component / 2.0,
            -component / 2.0,
            -component / 2.0,
        ];
        projected[2] = projected[1];
        let mut rotation = None;
        let trace = crate::legacy_physics::contact_trace::capture_alignment(|| {
            rotation = Some(chassis::experimental_alignment(
                GEOMETRY, velocity, free, projected, 1.0, frame,
            ));
        });
        for pair in trace.into_iter().filter(|p| p.axis == 0) {
            signs[usize::from(pair.combined_shortening > 0.0)] = true;
        }
        let (pitch, roll) = rotation.unwrap();
        assert_eq!(pitch.to_bits(), (-1.0_f32).to_bits());
        assert!(roll.abs() <= f32::EPSILON);
    }
    assert!(
        signs.into_iter().all(|seen| seen),
        "exercise both sides of zero strain"
    );
}
