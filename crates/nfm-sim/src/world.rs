//! Canonical right-handed world coordinates shared by gameplay and presentation.
//!
//! Legacy physics uses screen-era Java coordinates: Y points down and vehicle
//! forward is +Z. The Bevy-facing world uses Y up and vehicle forward -Z. Keep
//! this conversion at the solver boundary instead of teaching gameplay systems
//! the legacy handedness.

/// World-space vehicle pose in exact simulation units and integer degrees.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorldPose {
    pub position: [i32; 3],
    pub yaw: i32,
    pub pitch: i32,
    pub roll: i32,
}

/// Convert a legacy point to the canonical right-handed world.
#[must_use]
pub const fn position([x, y, z]: [i32; 3]) -> [i32; 3] {
    [x, 250 - y, -z]
}

/// Convert a legacy model-local point to canonical axes.
#[must_use]
pub const fn model_position([x, y, z]: [i32; 3]) -> [i32; 3] {
    [x, -y, -z]
}

/// Convert a legacy world-axis velocity to canonical axes.
#[must_use]
pub fn velocity([x, y, z]: [f32; 3]) -> [f32; 3] {
    [x, -y, -z]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversion_is_exact_and_self_inverse_around_the_ground_plane() {
        let point = [123, -456, 789];
        assert_eq!(position(position(point)), point);
        assert_eq!(model_position(model_position(point)), point);
        assert_eq!(
            velocity(velocity([1.0, -2.0, 3.0])).map(f32::to_bits),
            [1.0, -2.0, 3.0].map(f32::to_bits)
        );
    }
}
