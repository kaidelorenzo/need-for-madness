//! Test-only negative-compression curves without geometric limits or filters.
use std::cell::Cell;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Curve {
    Mirrored,
    Reciprocal,
}
thread_local! {
    static CURVE: Cell<Option<Curve>> = const { Cell::new(None) };
    static STRENGTH: Cell<f32> = const { Cell::new(1.0) };
    static OPPOSING_ONLY: Cell<bool> = const { Cell::new(false) };
}
pub(crate) fn enabled() -> bool {
    CURVE.get().is_some()
}
pub(crate) fn with_curve<R>(curve: Curve, run: impl FnOnce() -> R) -> R {
    struct Reset(Option<Curve>);
    impl Drop for Reset {
        fn drop(&mut self) {
            CURVE.set(self.0);
        }
    }
    let _reset = Reset(CURVE.replace(Some(curve)));
    run()
}

/// Deliberate world-ground-relative scope, not an intrinsic strain condition.
pub(crate) fn with_opposing_pairs<R>(run: impl FnOnce() -> R) -> R {
    struct Reset(bool);
    impl Drop for Reset {
        fn drop(&mut self) {
            OPPOSING_ONLY.set(self.0);
        }
    }
    let _reset = Reset(OPPOSING_ONLY.replace(true));
    run()
}
pub(crate) fn pair_allowed(a: f32, b: f32) -> bool {
    !OPPOSING_ONLY.get() || (a > 0.0 && b < 0.0) || (a < 0.0 && b > 0.0)
}

/// Scale the signed addition to the source candidate, with exact endpoints.
/// This also applies when testing the current bounded response, without a curve scope.
pub(crate) fn with_strength<R>(strength: f32, run: impl FnOnce() -> R) -> R {
    struct Reset(f32);
    impl Drop for Reset {
        fn drop(&mut self) {
            STRENGTH.set(self.0);
        }
    }
    assert!(strength.is_finite() && (0.0..=1.0).contains(&strength));
    let _reset = Reset(STRENGTH.replace(strength));
    run()
}
#[expect(
    clippy::float_cmp,
    reason = "Exact unit strength bypasses interpolation to preserve the existing increment bit-for-bit"
)]
pub(crate) fn scale(source: f32, extended: f32) -> f32 {
    let strength = STRENGTH.get();
    if strength == 0.0 {
        source
    } else if strength == 1.0 {
        extended
    } else {
        source + strength * (extended - source)
    }
}
pub(crate) const STRENGTHS: [f32; 8] = [0.0, 0.03125, 0.0625, 0.125, 0.25, 0.5, 0.75, 1.0];

/// Reuse the source sign/minimum and authored angular clock. The mirrored
/// positive curve is compared with the current reciprocal curve; neither
/// candidate uses a transverse limit, projection filter or new direction rule.
#[expect(
    clippy::cast_possible_truncation,
    reason = "Return the diagnostic increment to source angle storage"
)]
pub(crate) fn response(source: f32, shortening: f64, elapsed: f32) -> f32 {
    if shortening >= 0.0 {
        return source;
    }
    let radians = match CURVE
        .get()
        .expect("simple response requires its scoped curve")
    {
        Curve::Mirrored => super::super::chassis::compression_radians(-shortening),
        Curve::Reciprocal => super::super::wheel_rotation::strain_radians(shortening),
    };
    let magnitude = (f64::from(elapsed) * radians).to_degrees() as f32;
    magnitude.max(source.abs()) * source.signum()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn simple_stretch_preserves_positive_strain_and_the_source_minimum() {
        for curve in [Curve::Mirrored, Curve::Reciprocal] {
            with_curve(curve, || {
                for h in [1.0, 0.173, 0.01] {
                    for source in [-h, h] {
                        for q in [0.0, 1e-12, 0.25, 1.0, 2.0] {
                            assert_eq!(response(source, q, h).to_bits(), source.to_bits());
                        }
                        assert_eq!(response(source, -1e-14, h).to_bits(), source.to_bits());
                    }
                }
            });
        }
    }
    #[test]
    fn simple_stretch_uses_the_selected_curve_and_one_elapsed_clock() {
        for curve in [Curve::Mirrored, Curve::Reciprocal] {
            with_curve(curve, || {
                for q in [-0.01, -0.25, -1.0, -2.0] {
                    for h in [1.0, 0.173, 0.01] {
                        for sign in [-1.0, 1.0] {
                            let result = response(sign * h, q, h);
                            let radians = match curve {
                                Curve::Mirrored => {
                                    super::super::super::chassis::compression_radians(-q)
                                }
                                Curve::Reciprocal => {
                                    super::super::super::wheel_rotation::strain_radians(q)
                                }
                            };
                            let expected = f64::from(h) * radians.to_degrees() * f64::from(sign);
                            assert!((f64::from(result) - expected).abs() < 1e-5);
                        }
                    }
                }
            });
        }
    }
    #[test]
    fn stretch_strength_keeps_endpoints_exact_and_scales_only_the_signed_addition() {
        for (source, extended) in [(0.173, 12.0), (-0.173, -12.0), (0.173, -12.0)] {
            with_strength(0.0, || {
                assert_eq!(scale(source, extended).to_bits(), source.to_bits());
            });
            with_strength(1.0, || {
                assert_eq!(scale(source, extended).to_bits(), extended.to_bits());
            });
            with_strength(0.25, || {
                assert!(
                    (scale(source, extended) - (source + 0.25 * (extended - source))).abs() < 1e-6
                );
            });
        }
        with_strength(0.25, || {
            with_strength(0.5, || assert_eq!(STRENGTH.get(), 0.5));
            assert_eq!(STRENGTH.get(), 0.25);
        });
        let _panic = std::panic::catch_unwind(|| with_strength(0.25, || panic!("strength scope")));
        assert_eq!(STRENGTH.get(), 1.0);
    }
    #[test]
    fn opposing_stretch_scope_requires_opposite_nonzero_ground_relative_directions() {
        assert!(pair_allowed(-10.0, -20.0));
        with_opposing_pairs(|| {
            for (a, b) in [(10.0, -20.0), (-10.0, 20.0)] {
                assert!(pair_allowed(a, b));
            }
            for (a, b) in [(10.0, 20.0), (-10.0, -20.0), (0.0, 10.0), (-10.0, 0.0)] {
                assert!(!pair_allowed(a, b));
            }
            // A common vertical boost changes this deliberate landing heuristic.
            assert!(pair_allowed(10.0, -10.0));
            assert!(!pair_allowed(110.0, 90.0));
            with_opposing_pairs(|| assert!(!pair_allowed(-10.0, -20.0)));
            assert!(!pair_allowed(-10.0, -20.0));
        });
        let _panic = std::panic::catch_unwind(|| with_opposing_pairs(|| panic!("opposing scope")));
        assert!(pair_allowed(-10.0, -20.0));
    }
    #[test]
    fn simple_stretch_scope_restores_after_nesting_and_unwinding() {
        assert!(!enabled());
        with_curve(Curve::Mirrored, || {
            with_curve(Curve::Reciprocal, || {
                assert_eq!(CURVE.get(), Some(Curve::Reciprocal));
            });
            assert_eq!(CURVE.get(), Some(Curve::Mirrored));
        });
        assert!(!enabled());
        let _panic =
            std::panic::catch_unwind(|| with_curve(Curve::Mirrored, || panic!("diagnostic scope")));
        assert!(!enabled());
    }
}
