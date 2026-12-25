//! Diagnostic fractional powers of the horizontal two-wheel transfer.
use super::CarSpec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Method {
    Linear,
    // Take the matrix power then apply the source impulse caps.
    Post,
    // Freeze each local coefficient at the ratio implied by its source cap.
    Local,
    // Preserve the instantaneous turn and scale only the amplification.
    Gain,
}

impl Method {
    #[allow(clippy::cast_precision_loss)]
    pub(super) fn apply(
        self,
        hit: Option<(f32, f32, f32)>,
        a: f32,
        b: f32,
        spec: CarSpec,
        elapsed: f32,
    ) -> Option<(f32, f32, f32)> {
        let (reverse, push, lift) = hit?;
        if elapsed.to_bits() == 1_f32.to_bits() {
            return hit;
        }
        if self == Self::Linear {
            return super::follow_up::scaled(hit, elapsed);
        }
        let coefficient = |raw: i32, v: f32| {
            let c = raw as f32;
            if matches!(self, Self::Local | Self::Gain) && (v * c).abs() > 300. {
                300. / v.abs()
            } else {
                c
            }
        };
        let forward = coefficient(spec.push, a);
        let backward = coefficient(spec.revpush, b);
        if self == Self::Gain {
            let factor = libm::powf(1. + forward * backward, 0.5 * (elapsed - 1.));
            return Some((
                (a - factor * (a - reverse)).clamp(-300., 300.),
                (factor * (b + push) - b).clamp(-300., 300.),
                lift,
            ));
        }
        let [da, db] = delta(a, b, forward, backward, elapsed);
        Some((
            (-da).clamp(-300., 300.),
            db.clamp(-300., 300.),
            lift * elapsed,
        ))
    }
}

// M = I + J, J² = -pr I. The positive branch rotates by elapsed atan(sqrt(pr))
// in weighted coordinates and scales by (1+pr)^(elapsed/2).
fn delta(a: f32, b: f32, forward: f32, backward: f32, elapsed: f32) -> [f32; 2] {
    let root = libm::sqrtf(forward * backward);
    if root == 0. {
        return [-elapsed * backward * b, elapsed * forward * a];
    }
    let gain = libm::powf(1. + forward * backward, 0.5 * elapsed);
    let angle = elapsed * libm::atanf(root);
    let diagonal = gain * libm::cosf(angle) - 1.;
    let cross = gain * libm::sinf(angle) / root;
    [
        diagonal * a - cross * backward * b,
        diagonal * b + cross * forward * a,
    ]
}

#[test]
fn fractional_steps_compose_for_fixed_uncapped_coefficients() {
    for (p, r) in [(2., 2.), (2., 1.), (3., 2.), (4., 1.), (0., 1.)] {
        for steps in [2_u16, 3, 6, 12, 24] {
            let (mut a, mut b) = (30., -10.);
            for _ in 0..steps {
                let [da, db] = delta(a, b, p, r, 1. / f32::from(steps));
                a += da;
                b += db;
            }
            assert!((a - (30. + 10. * r)).abs() < 0.001);
            assert!((b - (-10. + 30. * p)).abs() < 0.001);
        }
    }
}
