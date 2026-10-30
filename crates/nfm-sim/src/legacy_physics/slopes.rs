//! Continuous interpretation of Mad.drive's unilateral slope controller.
//! Position projection stays in the source movement pass. This pure function
//! returns a vertical velocity correction, not a geometric displacement.
//! [Source feedback](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L1184).

#[allow(
    clippy::cast_possible_truncation,
    reason = "Return the source f32 velocity representation"
)]
pub(super) fn velocity_correction(
    depth: f32,
    start_depth: f32,
    normal_y: f32,
    divisor: f32,
    acceleration: f32,
    elapsed: f32,
) -> f32 {
    debug_assert!(
        elapsed.is_finite() && elapsed > 0.0,
        "positive authored duration required"
    );
    let fraction = f64::from(normal_y) / f64::from(divisor);
    if !(fraction > 0.0 && fraction < 1.0) {
        // Overhanging/degenerate source planes have no upward-facing
        // relaxation model; retain their original response, not a clamped r.
        return depth / divisor;
    }
    let h = f64::from(elapsed);
    let c = f64::from(normal_y);
    let gravity = f64::from(acceleration);
    let start = f64::from(start_depth);
    // Infer the free trajectory's initial normal rate. This is the same
    // geometry which the source feedback observes, before applying its kick.
    let initial = (f64::from(depth) - start) / h - gravity * c * h * 0.5;
    let Some(entry) = super::rates::first_plane_entry(start, initial, gravity * c) else {
        return 0.0;
    };
    let duration = (h - entry).max(0.0);
    let incoming = initial + gravity * c * entry;
    let rate = -libm::log1p(-fraction);
    let fade = -libm::expm1(-rate * duration);
    // The source recurrence at fixed geometric error s is affine:
    // v' = r*v - s/D, r=1-c/D. Its fixed target is -s/c in authored
    // velocity units. The same retention must integrate both terms;
    // adding s/D on every fractional tick repeats a full authored kick.
    // Positional projection remains independent and unscaled in Mad.drive.
    let correction = fade / c * (incoming + start.max(0.0)) + gravity * (duration - fade / rate);
    // A unilateral ramp may push out but cannot pull a separating point in.
    correction.max(0.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existing_slope_error_is_an_affine_controller_not_a_repeated_impulse() {
        for (normal, divisor) in [(0.5_f32, 1.0), (0.866, 1.6667), (0.966, 2.1667)] {
            for overlap in [0.0_f32, 5.0, 20.0] {
                let retention = 1.0 - normal / divisor;
                for incoming in [20.0_f32, 80.0] {
                    let expected = retention * incoming - overlap / divisor;
                    for subdivisions in [1_u16, 2, 6, 12, 24] {
                        let h = 1.0 / f32::from(subdivisions);
                        let mut velocity = incoming;
                        for _ in 0..subdivisions {
                            let depth = overlap + normal * velocity * h;
                            velocity -=
                                velocity_correction(depth, overlap, normal, divisor, 0.0, h);
                        }
                        // The affine authored map is v' = r*v - overlap/D.
                        // Its fractional flow must compose while this same
                        // prescribed position error is held constant.
                        assert!(
                            (velocity - expected).abs() < 0.001,
                            "n={normal} D={divisor} error={overlap} v={incoming} pieces={subdivisions}: {velocity} vs {expected}"
                        );
                    }
                }
            }
        }
    }
}
