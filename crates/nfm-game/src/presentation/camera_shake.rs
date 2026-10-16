//! Disposable impact response layered after the canonical follow-camera pose.
use bevy::prelude::*;
use nfm_sim::race::PlayerId;

const DAMAGE_FOR_FULL_TRAUMA: f32 = 400.0;
const TRAUMA_DECAY_PER_SECOND: f32 = 2.0;
const MAX_TRANSLATION: f32 = 0.16;
const MAX_ROTATION_RADIANS: f32 = 1.4_f32.to_radians();

#[derive(Component, Debug, Default)]
pub(super) struct ImpactShake {
    observed: Option<(PlayerId, i32)>,
    trauma: f32,
    phase: f32,
}

impl ImpactShake {
    /// Observe presentation damage, sample a smooth high-frequency offset, and
    /// layer it onto an already-computed camera pose.
    pub(super) fn apply(
        &mut self,
        transform: &mut Transform,
        player: PlayerId,
        damage: i32,
        delta_seconds: f32,
    ) {
        let delta_seconds = delta_seconds.clamp(0.0, 0.1);
        match self.observed {
            Some((observed_player, previous)) if observed_player == player => {
                let impact = damage.saturating_sub(previous);
                self.trauma =
                    (self.trauma + impact as f32 / DAMAGE_FOR_FULL_TRAUMA).clamp(0.0, 1.0);
                self.observed = Some((player, damage));
            }
            _ => {
                self.observed = Some((player, damage));
                self.trauma = 0.0;
            }
        }

        self.phase = (self.phase + delta_seconds).rem_euclid(60.0);
        let strength = self.trauma * self.trauma;
        if strength > 0.0 {
            let translation = Vec3::new(
                (self.phase * 43.0 + 0.7).sin(),
                (self.phase * 37.0 + 2.1).sin(),
                0.0,
            ) * (MAX_TRANSLATION * strength);
            transform.translation += transform.rotation * translation;

            let rotation = Vec3::new(
                (self.phase * 31.0 + 1.3).sin(),
                (self.phase * 29.0 + 2.8).sin(),
                (self.phase * 41.0 + 0.2).sin(),
            ) * (MAX_ROTATION_RADIANS * strength);
            transform.rotation *=
                Quat::from_euler(EulerRot::XYZ, rotation.x, rotation.y, rotation.z);
        }
        self.trauma = (self.trauma - TRAUMA_DECAY_PER_SECOND * delta_seconds).max(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damage_adds_shake_and_it_decays_without_moving_the_base_pose() {
        let player = PlayerId(0);
        let base = Transform::from_xyz(3.0, 4.0, 5.0);
        let mut shake = ImpactShake::default();

        let mut initial = base;
        shake.apply(&mut initial, player, 100, 1.0 / 60.0);
        assert_eq!(initial, base, "initial damage is only a baseline");

        let mut impact = base;
        shake.apply(&mut impact, player, 300, 1.0 / 60.0);
        assert_ne!(impact, base);

        for _ in 0..60 {
            let mut frame = base;
            shake.apply(&mut frame, player, 300, 1.0 / 60.0);
        }
        let mut settled = base;
        shake.apply(&mut settled, player, 300, 1.0 / 60.0);
        assert_eq!(settled, base);
    }

    #[test]
    fn repairs_and_player_changes_do_not_create_impacts() {
        let mut shake = ImpactShake::default();
        let base = Transform::IDENTITY;
        let mut pose = base;
        shake.apply(&mut pose, PlayerId(0), 500, 1.0 / 60.0);
        shake.apply(&mut pose, PlayerId(0), 0, 1.0 / 60.0);
        assert_eq!(pose, base);
        shake.apply(&mut pose, PlayerId(1), 900, 1.0 / 60.0);
        assert_eq!(pose, base);
    }
}
