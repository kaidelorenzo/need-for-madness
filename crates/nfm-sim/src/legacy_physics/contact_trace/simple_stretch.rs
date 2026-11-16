//! Test-only negative-compression curves without geometric limits or filters.
use std::cell::Cell;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Curve {
    Mirrored,
    Reciprocal,
}
thread_local! {
    static CURVE: Cell<Option<Curve>> = const { Cell::new(None) };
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
