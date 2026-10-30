//! Discrete source responses. These functions deliberately take no timestep:
//! the contact solver decides when a new arriving channel is reflected.

/// Mad.drive's horizontal-floor response. `multiplier` is the source impulse
/// multiplier (1 + restitution), not an acceleration or a per-second gain.
/// Preserve its arithmetic and its positive-arrival guard exactly.
pub(super) fn horizontal_rebound(incoming: f32, multiplier: f32) -> f32 {
    if incoming > 0.0 {
        incoming - (incoming * multiplier).abs()
    } else {
        incoming
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_separating_channel_is_neither_reflected_nor_strengthened() {
        for velocity in [-200.0_f32, -1.0, -0.0, 0.0] {
            assert_eq!(
                horizontal_rebound(velocity, 1.25).to_bits(),
                velocity.to_bits()
            );
        }
    }

    #[test]
    fn a_single_impact_uses_restitution_and_does_not_repeat_while_departing() {
        for incoming in [1.0_f32, 20.0, 80.0, 220.0] {
            for multiplier in [1.25_f32, 1.5, 2.0] {
                let reflected = horizontal_rebound(incoming, multiplier);
                assert!((reflected + incoming * (multiplier - 1.0)).abs() < f32::EPSILON);
                assert_eq!(
                    horizontal_rebound(reflected, multiplier).to_bits(),
                    reflected.to_bits()
                );
            }
        }
    }
}
