//! Stateless elapsed-time operators in authored units (one Java update).
//!
//! These implement rate/duration semantics only. They do not choose contact
//! events, alter restitution, project geometry, or infer velocity from overlap.

/// Integrate a rate held constant through the current update.
pub(super) fn integrate(rate: f32, elapsed: f32) -> f32 {
    rate * elapsed
}

/// Travel from the endpoint velocity after an acceleration kick. Keeping the
/// endpoint convention explicit allows Mad.drive to retain its source ordering.
pub(super) fn accelerated_travel(endpoint: f32, acceleration: f32, elapsed: f32) -> f32 {
    endpoint * elapsed - acceleration * elapsed * elapsed * 0.5
}

/// Remaining fraction after elapsed authored time, for repeated proportional
/// relaxation. The caller owns the target and the source arithmetic policy.
pub(super) fn retention(per_update: f32, elapsed: f32) -> f32 {
    libm::powf(per_update, elapsed)
}

/// First nonnegative time at which signed plane depth reaches zero. Positive
/// depth is inside. A stationary/separating trajectory without enough inward
/// acceleration has no entry; do not manufacture an infinite event time.
#[allow(
    clippy::float_cmp,
    reason = "Zero acceleration is a distinct linear trajectory"
)]
pub(super) fn first_plane_entry(depth: f64, velocity: f64, acceleration: f64) -> Option<f64> {
    if depth >= 0.0 {
        return Some(0.0);
    }
    if acceleration == 0.0 {
        return (velocity > 0.0).then(|| -depth / velocity);
    }
    if acceleration < 0.0 && velocity <= 0.0 {
        return None;
    }
    let discriminant = velocity * velocity - 2.0 * acceleration * depth;
    if discriminant < 0.0 {
        return None;
    }
    let root = libm::sqrt(discriminant);
    Some(if velocity >= 0.0 {
        -2.0 * depth / (velocity + root)
    } else {
        (root - velocity) / acceleration
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_rate_changes_compose_over_elapsed_time() {
        for rate in [-220.0, -7.0, 0.0, 7.0, 220.0] {
            for (a, b) in [(0.0, 1.0), (0.125, 0.875), (0.37, 0.43)] {
                let split = integrate(rate, a) + integrate(rate, b);
                assert!((split - integrate(rate, a + b)).abs() < 0.00005);
            }
        }
    }

    #[test]
    fn constant_acceleration_motion_composes_with_its_velocity_state() {
        for initial in [-220.0, 0.0, 220.0] {
            for acceleration in [-7.0, 0.0, 7.0] {
                for divisions in [1_u16, 2, 6, 12, 24] {
                    let elapsed = 1.0 / f32::from(divisions);
                    let mut velocity = initial;
                    let mut displacement = 0.0;
                    for _ in 0..divisions {
                        velocity += integrate(acceleration, elapsed);
                        displacement += accelerated_travel(velocity, acceleration, elapsed);
                    }
                    // Analytic constant-acceleration solution, independent of
                    // implementation ordering or a cross-rate game trajectory.
                    assert!((velocity - (initial + acceleration)).abs() < 0.001);
                    assert!((displacement - (initial + acceleration * 0.5)).abs() < 0.001);
                }
            }
        }
    }

    #[test]
    fn proportional_relaxation_composes_and_has_identity_endpoints() {
        for fraction in [0.0, 0.01, 0.5, 0.75, 0.99, 1.0] {
            assert!((retention(fraction, 1.0) - fraction).abs() < f32::EPSILON);
            for (a, b) in [(0.125, 0.875), (0.37, 0.43)] {
                assert!(
                    (retention(fraction, a) * retention(fraction, b) - retention(fraction, a + b))
                        .abs()
                        < 0.000_001
                );
            }
        }
        assert!((retention(0.75, 0.0) - 1.0).abs() < f32::EPSILON);
    }
}

#[cfg(test)]
mod entry_tests {
    use super::*;

    #[test]
    fn unreachable_linear_and_turning_trajectories_have_no_entry() {
        for (velocity, acceleration) in [(0.0, 0.0), (-20.0, 0.0), (-20.0, -7.0), (1.0, -7.0)] {
            assert!(first_plane_entry(-10.0, velocity, acceleration).is_none());
        }
    }

    #[test]
    fn first_entry_solves_the_trajectory_and_crosses_inward() {
        for (depth, velocity, acceleration) in [
            (-10.0, 80.0, 7.0),
            (-10.0, -80.0, 7.0),
            (-10.0, 0.0, 7.0),
            (-10.0, 80.0, 0.0),
            (-10.0, 80.0, -7.0),
        ] {
            let t = first_plane_entry(depth, velocity, acceleration).unwrap();
            assert!(t >= 0.0 && t.is_finite());
            assert!((depth + velocity * t + acceleration * t * t * 0.5).abs() < 1e-9);
            assert!(velocity + acceleration * t >= 0.0);
        }
        assert_eq!(first_plane_entry(0.0, -80.0, 7.0), Some(0.0));
    }
}
