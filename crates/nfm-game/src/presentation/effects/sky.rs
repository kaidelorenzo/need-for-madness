//! Minimal star twinkle and storm-sky pulses using presentation time.
//!
//! Java references: [Medium.newstars](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Medium.java#L1542),
//! [Medium.d lightning](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Medium.java#L1734).
use bevy::{color::LinearRgba, light::NotShadowCaster, prelude::*};
use nfm_sim::race::Track;

// Keep stars behind the newly expanded cloud/mountain geometry while preserving
// their previous angular size. They share the existing camera and depth buffer.
const STAR_DISTANCE: f32 = super::super::SCENERY_FAR_PLANE * 0.75;

#[derive(Component)]
pub(crate) struct Star {
    phase: f32,
    size: f32,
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
        extension: super::super::road_material::RoadDepth { early: true },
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
) {
    let seconds = time.elapsed_secs_wrapped();
    for (star, mut transform) in &mut stars {
        transform.scale = Vec3::splat(star.size * (0.8 + 0.2 * (seconds * 2.0 + star.phase).sin()));
    }
    if track.atmosphere.sky_flash {
        // A fast brightening and slower fall approximate Medium's asymmetric
        // brightness ramps, without a simulation-rate clock or random draws.
        let phase = seconds.rem_euclid(2.4);
        let pulse = if phase < 0.3 {
            phase / 0.3
        } else {
            1.0 - (phase - 0.3) / 2.1
        };
        let base = 217.0 + pulse * 32.0;
        let snap = track.scenery.color_snap;
        let channel = |index: usize| {
            ((base * (1.0 + f32::from(snap[index]) / 100.0)) / 255.0).clamp(0.0, 1.0)
        };
        sky.0 = Color::srgb(channel(0), channel(1), channel(2));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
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
