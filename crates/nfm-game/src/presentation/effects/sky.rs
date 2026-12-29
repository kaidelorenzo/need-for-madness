//! Minimal star twinkle and storm-sky pulses using presentation time.
//!
//! Java references: [Medium.newstars](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Medium.java#L1542),
//! [Medium.d lightning](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Medium.java#L1734).
use bevy::{color::LinearRgba, light::NotShadowCaster, prelude::*};
use nfm_sim::race::{LEGACY_UPDATES_PER_SECOND, Track};

// Keep stars behind the newly expanded cloud/mountain geometry while preserving
// their previous angular size. They share the existing camera and depth buffer.
const STAR_DISTANCE: f32 = super::super::SCENERY_FAR_PLANE * 0.75;

#[derive(Component)]
pub(crate) struct Star {
    phase: f32,
    size: f32,
}

pub(crate) struct Storm {
    brightness: u8,
    target: u8,
    updates: f64,
    random: fastrand::Rng,
}

impl Default for Storm {
    fn default() -> Self {
        Self {
            brightness: 217,
            target: 217,
            updates: 0.0,
            random: fastrand::Rng::new(),
        }
    }
}

impl Storm {
    fn advance(&mut self, seconds: f64) {
        self.updates += seconds * f64::from(LEGACY_UPDATES_PER_SECOND);
        while self.updates >= 1.0 {
            self.updates -= 1.0;
            // The original picks a threshold on the opposite side only after
            // reaching or crossing the last one. The steps can overshoot it.
            match self.target {
                217..=232 if self.brightness > self.target => self.brightness -= 3,
                217..=232 => self.target = self.random.u8(233..=248),
                _ if self.brightness < self.target => self.brightness += 7,
                _ => self.target = self.random.u8(217..=232),
            }
        }
    }
}
pub(crate) fn spawn(
    commands: &mut ChildSpawnerCommands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<crate::presentation::StageMaterial>,
    track: &Track,
) {
    if !track.atmosphere.lights_on {
        return;
    }
    let mesh = meshes.add(
        Sphere::new(0.4 * STAR_DISTANCE / 250.0)
            .mesh()
            .ico(1)
            .expect("one subdivision is valid"),
    );
    let material = materials.add(crate::presentation::StageMaterial {
        extension: super::super::road_material::RoadDepth::GROUND,
        base: StandardMaterial {
            alpha_mode: AlphaMode::Blend,
            base_color: Color::srgb(0.85, 0.9, 1.0),
            emissive: LinearRgba::rgb(1.2, 1.3, 1.5),
            unlit: true,
            fog_enabled: false,
            ..default()
        },
    });
    commands
        .spawn((
            super::super::AtmosphereAnchor,
            super::super::SkyScenery,
            Transform::default(),
            Visibility::default(),
        ))
        .with_children(|sky| {
            for index in 0..40_u32 {
                let seed = index.wrapping_mul(0x9e37_79b9) ^ track.scenery.mountain_seed;
                let angle = (seed & 0xffff) as f32 / 65_535.0 * std::f32::consts::TAU;
                let rise = 0.15 + ((seed >> 16) as f32 / 65_535.0) * 0.85;
                let direction = Vec3::new(angle.cos(), rise, angle.sin()).normalize();
                let size = 0.7 + (index % 5) as f32 * 0.2;
                sky.spawn((
                    Star { phase: angle, size },
                    super::super::ground_relief::StageOrder::Ground(0),
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    NotShadowCaster,
                    Transform::from_translation(direction * STAR_DISTANCE)
                        .with_scale(Vec3::splat(size)),
                ));
            }
        });
}
pub(crate) fn animate(
    time: Res<Time>,
    track: Res<Track>,
    mut sky: ResMut<ClearColor>,
    mut stars: Query<(&Star, &mut Transform)>,
    mut storm: Local<Storm>,
) {
    let seconds = time.elapsed_secs_wrapped();
    for (star, mut transform) in &mut stars {
        transform.scale = Vec3::splat(star.size * (0.8 + 0.2 * (seconds * 2.0 + star.phase).sin()));
    }
    if track.atmosphere.sky_flash {
        if track.is_changed() {
            *storm = Storm::default();
        }
        storm.advance(time.delta_secs_f64());
        let [r, g, b] =
            nfm_sim::scenery::snapped_color([storm.brightness; 3], track.scenery.color_snap);
        let color = Color::srgb_u8(r, g, b);
        if sky.0 != color {
            sky.0 = color;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn storm_alternates_random_thresholds_and_uses_the_source_steps() {
        let mut storm = Storm {
            random: fastrand::Rng::with_seed(19),
            ..default()
        };
        let mut targets = std::collections::BTreeSet::new();
        let step_seconds = (1.0 / f64::from(LEGACY_UPDATES_PER_SECOND)).next_up();
        for _ in 0..210 {
            let (target, before) = (storm.target, storm.brightness);
            storm.advance(step_seconds);
            if storm.target == target {
                assert_eq!(
                    storm.brightness,
                    if target < 233 { before - 3 } else { before + 7 }
                );
            } else {
                assert_eq!(storm.brightness, before);
                assert_ne!(target < 233, storm.target < 233);
                targets.insert(storm.target);
            }
        }
        assert!(targets.len() > 4);
    }
    #[test]
    fn night_stars_twinkle_and_storm_sky_changes_without_simulation_ticks() {
        let mut track = Track::default();
        track.atmosphere.lights_on = true;
        track.atmosphere.sky_flash = true;
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<crate::presentation::StageMaterial>>()
            .init_resource::<ClearColor>()
            .insert_resource(track)
            .add_systems(
                Startup,
                |mut commands: Commands,
                 mut meshes: ResMut<Assets<Mesh>>,
                 mut materials: ResMut<Assets<crate::presentation::StageMaterial>>,
                 track: Res<Track>| {
                    commands.spawn_empty().with_children(|children| {
                        spawn(children, &mut meshes, &mut materials, &track);
                    });
                },
            )
            .add_systems(Update, animate);
        app.update();
        let before: Vec<_> = app
            .world_mut()
            .query::<(&Star, &Transform)>()
            .iter(app.world())
            .map(|(_, transform)| *transform)
            .collect();
        let color = app.world().resource::<ClearColor>().0;
        assert_eq!(before.len(), 40);
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(300));
        app.update();
        let after: Vec<_> = app
            .world_mut()
            .query::<(&Star, &Transform)>()
            .iter(app.world())
            .map(|(_, transform)| *transform)
            .collect();
        assert_ne!(before, after);
        assert_ne!(color, app.world().resource::<ClearColor>().0);
    }
}
