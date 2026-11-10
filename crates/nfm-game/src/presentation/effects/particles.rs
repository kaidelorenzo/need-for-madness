//! Shared particle assets and render-time integration; no physics or rollback state.
use bevy::{color::LinearRgba, light::NotShadowCaster, prelude::*};
use nfm_sim::{definition::RaceDefinition, race::PlayerId};

pub(super) const LIMIT: usize = 2048;
#[derive(Resource)]
pub(crate) struct EffectAssets {
    mesh: Handle<Mesh>,
    chip: Handle<Mesh>,
    spark: Handle<StandardMaterial>,
    dust: Handle<StandardMaterial>,
    tire_smoke: Handle<StandardMaterial>,
    smoke: Handle<StandardMaterial>,
    fire: Handle<StandardMaterial>,
    repair: Handle<StandardMaterial>,
    flash: Handle<StandardMaterial>,
    repair_flash: Handle<StandardMaterial>,
    fragments: Vec<Handle<StandardMaterial>>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Spark,
    Dust,
    TireSmoke,
    Smoke,
    Fire,
    Repair,
    Flash,
    RepairFlash,
    Fragment(usize),
}
#[derive(Component)]
pub(crate) struct RaceParticle {
    pub(super) kind: Kind,
    velocity: Vec3,
    spin: Vec3,
    gravity: f32,
    age: f32,
    lifetime: f32,
    growth: f32,
    initial_scale: f32,
}
pub(crate) fn prepare(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    definition: &RaceDefinition,
) {
    let emissive = |color: LinearRgba| StandardMaterial {
        base_color: Color::WHITE,
        emissive: color,
        unlit: true,
        ..default()
    };
    let translucent = |color: Color| StandardMaterial {
        base_color: color,
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    };
    let ground = definition.track().ground;
    let fragments = definition
        .cars()
        .iter()
        .enumerate()
        .map(|(id, car)| {
            let color = definition
                .paint(PlayerId(u8::try_from(id).expect("validated roster")))
                .primary
                .or(car.model().paint_colors()[0])
                .unwrap_or([120; 3]);
            materials.add(StandardMaterial {
                base_color: Color::srgb_u8(color[0], color[1], color[2]),
                metallic: 0.3,
                cull_mode: None,
                ..default()
            })
        })
        .collect();
    commands.insert_resource(EffectAssets {
        mesh: meshes.add(
            Sphere::new(0.08)
                .mesh()
                .ico(1)
                .expect("one subdivision is valid"),
        ),
        chip: meshes.add(Cuboid::new(0.18, 0.025, 0.25)),
        spark: materials.add(emissive(LinearRgba::rgb(8.0, 2.2, 0.1))),
        dust: materials.add(translucent(Color::srgba_u8(
            ground[0], ground[1], ground[2], 100,
        ))),
        tire_smoke: materials.add(translucent(Color::srgba(0.7, 0.7, 0.7, 0.35))),
        smoke: materials.add(translucent(Color::srgba(0.08, 0.08, 0.08, 0.55))),
        fire: materials.add(emissive(LinearRgba::rgb(7.0, 0.7, 0.05))),
        repair: materials.add(emissive(LinearRgba::rgb(0.1, 4.0, 5.0))),
        flash: materials.add(StandardMaterial {
            emissive: LinearRgba::rgb(8.0, 3.0, 0.5),
            ..translucent(Color::srgba(1.0, 0.6, 0.2, 0.25))
        }),
        repair_flash: materials.add(StandardMaterial {
            emissive: LinearRgba::rgb(0.1, 2.0, 3.0),
            ..translucent(Color::srgba(0.2, 0.8, 1.0, 0.15))
        }),
        fragments,
    });
}
pub(super) struct Emitter<'a, 'w, 's> {
    pub commands: &'a mut Commands<'w, 's>,
    pub assets: &'a EffectAssets,
    pub remaining: usize,
}
impl Emitter<'_, '_, '_> {
    pub fn burst(&mut self, center: Vec3, seed: u32, count: usize, kind: Kind) {
        let count = count.min(self.remaining);
        self.remaining -= count;
        for index in 0..count {
            let direction = direction(seed, u32::try_from(index).expect("bounded particles"));
            let (material, velocity, lifetime, growth, scale, gravity) = match kind {
                Kind::Spark => (&self.assets.spark, direction * 4.5, 0.45, -0.7, 0.65, 7.0),
                Kind::Dust => (
                    &self.assets.dust,
                    direction * 0.35 + Vec3::Y * 0.35,
                    0.9,
                    1.5,
                    1.8,
                    0.1,
                ),
                Kind::TireSmoke => (
                    &self.assets.tire_smoke,
                    direction * 0.3 + Vec3::Y * 0.4,
                    1.0,
                    1.5,
                    1.7,
                    0.0,
                ),
                Kind::Smoke => (
                    &self.assets.smoke,
                    direction * 0.15 + Vec3::Y * 0.7,
                    1.6,
                    1.8,
                    2.5,
                    -0.2,
                ),
                Kind::Fire => (
                    &self.assets.fire,
                    direction * 0.25 + Vec3::Y * 0.9,
                    0.55,
                    -0.2,
                    1.2,
                    -0.1,
                ),
                Kind::Repair => (&self.assets.repair, direction * 2.5, 0.8, -0.3, 1.0, 0.0),
                Kind::Flash => (&self.assets.flash, Vec3::ZERO, 0.25, 2.0, 12.0, 0.0),
                Kind::RepairFlash => (&self.assets.repair_flash, Vec3::ZERO, 0.5, 0.6, 18.0, 0.0),
                Kind::Fragment(id) => (
                    &self.assets.fragments[id],
                    direction * 3.0,
                    1.3,
                    0.0,
                    1.0,
                    9.8,
                ),
            };
            self.commands.spawn((
                super::super::RacePresentation,
                RaceParticle {
                    kind,
                    velocity,
                    spin: direction
                        * if matches!(kind, Kind::Fragment(_)) {
                            9.0
                        } else {
                            0.0
                        },
                    gravity,
                    age: 0.0,
                    lifetime,
                    growth,
                    initial_scale: scale,
                },
                Mesh3d(if matches!(kind, Kind::Fragment(_)) {
                    self.assets.chip.clone()
                } else {
                    self.assets.mesh.clone()
                }),
                MeshMaterial3d(material.clone()),
                NotShadowCaster,
                Transform::from_translation(center).with_scale(Vec3::splat(scale)),
            ));
        }
    }
}
fn direction(seed: u32, index: u32) -> Vec3 {
    // Avalanche before extracting angles so a small burst does not fly as one clump.
    let mut value = seed.wrapping_add(index.wrapping_mul(0x85eb_ca6b));
    value ^= value >> 16;
    value = value.wrapping_mul(0x7feb_352d);
    value ^= value >> 15;
    let angle = (value & 0xffff) as f32 / 65_535.0 * std::f32::consts::TAU;
    let rise = 0.25 + ((value >> 16) as f32 / 65_535.0) * 0.75;
    Vec3::new(angle.cos(), rise, angle.sin()).normalize()
}
pub(crate) fn animate(
    commands: bevy::ecs::system::ParallelCommands,
    time: Res<Time>,
    mut particles: Query<(Entity, &mut RaceParticle, &mut Transform)>,
) {
    bevy::tasks::ComputeTaskPool::get_or_init(bevy::tasks::TaskPool::new);
    let elapsed = time.delta_secs();
    particles
        .par_iter_mut()
        .for_each(|(entity, mut particle, mut transform)| {
            particle.age += elapsed;
            if particle.age >= particle.lifetime {
                commands.command_scope(|mut commands| {
                    commands.entity(entity).despawn();
                });
                return;
            }
            let dt = elapsed.min(0.1);
            transform.translation +=
                particle.velocity * dt - Vec3::Y * (0.5 * particle.gravity * dt * dt);
            particle.velocity.y -= particle.gravity * dt;
            if matches!(particle.kind, Kind::Fragment(_)) {
                transform.rotate(Quat::from_scaled_axis(particle.spin * dt));
            }
            let fade = (1.0 - particle.age / particle.lifetime).sqrt();
            transform.scale = Vec3::splat(
                particle.initial_scale * (1.0 + particle.growth * particle.age).max(0.05) * fade,
            );
        });
}
#[cfg(test)]
mod tests {
    use super::direction;
    #[test]
    fn visual_particle_directions_are_deterministic_and_normalized() {
        assert_eq!(direction(42, 3), direction(42, 3));
        assert_ne!(direction(42, 3), direction(42, 4));
        assert!((direction(42, 3).length() - 1.0).abs() < 1e-6);
    }
}
