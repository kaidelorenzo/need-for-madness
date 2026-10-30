//! Diagnostic equal-weight rigid-motion projection. This does not drive the
//! game or prescribe an inertia model. Weights match the source's centroid mean.

#[derive(Debug)]
pub struct Fit {
    pub mean: f64,
    pub roll_rate: f64,
    pub pitch_rate: f64,
    pub rigid: [f64; 4],
    pub residual: [f64; 4],
}

/// Rates are radians/authored update; vertical channels are cm/authored update.
/// The origin may be asymmetric: use derivatives about the anchor centroid.
/// Return None when two angular rates cannot be distinguished numerically from
/// vertical samples. The diagnostic does not invent a fallback physical rule.
pub fn fit(
    lateral: [i32; 4],
    longitudinal: [i32; 4],
    roll: f64,
    pitch: f64,
    v: [f64; 4],
) -> Option<Fit> {
    let mx = lateral.into_iter().map(f64::from).sum::<f64>() / 4.0;
    let mz = longitudinal.into_iter().map(f64::from).sum::<f64>() / 4.0;
    let a = lateral.map(|x| (f64::from(x) - mx) * roll.cos() * pitch.cos());
    let b = std::array::from_fn::<_, 4, _>(|k| {
        -(f64::from(lateral[k]) - mx) * roll.sin() * pitch.sin()
            - (f64::from(longitudinal[k]) - mz) * pitch.cos()
    });
    let dot = |x: [f64; 4], y: [f64; 4]| x.into_iter().zip(y).map(|(x, y)| x * y).sum::<f64>();
    let mean = v.into_iter().sum::<f64>() / 4.0;
    let centered = v.map(|v| v - mean);
    let (aa, ab, bb) = (dot(a, a), dot(a, b), dot(b, b));
    let determinant = aa * bb - ab * ab;
    // Floating-point rank criterion, not a game tuning parameter.
    if determinant <= 16.0 * f64::EPSILON * aa.max(bb).powi(2) {
        return None;
    }
    let (av, bv) = (dot(a, centered), dot(b, centered));
    let roll_rate = (bb * av - ab * bv) / determinant;
    let pitch_rate = (aa * bv - ab * av) / determinant;
    let rigid = std::array::from_fn(|k| mean + a[k] * roll_rate + b[k] * pitch_rate);
    let residual = std::array::from_fn(|k| v[k] - rigid[k]);
    Some(Fit {
        mean,
        roll_rate,
        pitch_rate,
        rigid,
        residual,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const X: [i32; 4] = [-65, 65, -65, 65];
    const Z: [i32; 4] = [55, 55, -147, -147];

    #[test]
    fn a_single_corner_response_separates_into_rigid_and_twist_motion() {
        let result = fit(X, Z, 0.6, 0.4, [220.0, 220.0, 220.0, -120.0]).unwrap();
        assert!((result.mean - 135.0).abs() < 1e-12);
        for (actual, expected) in result.rigid.into_iter().zip([305.0, 135.0, 135.0, -35.0]) {
            assert!((actual - expected).abs() < 1e-10);
        }
        for (actual, expected) in result.residual.into_iter().zip([-85.0, 85.0, 85.0, -85.0]) {
            assert!((actual - expected).abs() < 1e-10);
        }
    }

    #[test]
    fn representable_motion_is_preserved_and_projection_is_idempotent() {
        for (roll, pitch) in [(0.0, 0.0), (0.6, 0.4), (2.4, -0.5)] {
            for input in [
                [220.0, -120.0, 220.0, -120.0],
                [90.0, 10.0, -40.0, 120.0],
                [40.0; 4],
            ] {
                let first = fit(X, Z, roll, pitch, input).unwrap();
                let second = fit(X, Z, roll, pitch, first.rigid).unwrap();
                for k in 0..4 {
                    assert!((second.rigid[k] - first.rigid[k]).abs() < 1e-10);
                }
                assert!(
                    (first.rigid.into_iter().sum::<f64>() - input.into_iter().sum::<f64>()).abs()
                        < 1e-10
                );
                let work = first
                    .rigid
                    .into_iter()
                    .zip(first.residual)
                    .map(|(r, e)| r * e)
                    .sum::<f64>();
                assert!(work.abs() < 1e-8);
                if input[0] == input[2] && input[1] == input[3] {
                    assert!(first.residual.into_iter().all(|e| e.abs() < 1e-10));
                }
            }
        }
    }

    #[test]
    fn unobservable_angular_modes_are_reported_instead_of_dividing_by_zero() {
        assert!(fit([0; 4], Z, 0.0, 0.0, [40.0; 4]).is_none());
        assert!(fit(X, Z, std::f64::consts::FRAC_PI_2, 0.0, [40.0; 4]).is_none());
    }
}
