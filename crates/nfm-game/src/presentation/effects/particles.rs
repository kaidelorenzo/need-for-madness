//! Shared particle assets and render-time integration; no physics or rollback state.
use bevy::{
    asset::RenderAssetUsages,
    color::LinearRgba,
    light::NotShadowCaster,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use nfm_sim::{definition::RaceDefinition, race::PlayerId};

pub(super) const LIMIT: usize = 2048;
#[derive(Resource)]
pub(crate) struct EffectAssets {
    puff: Handle<Mesh>,
    streak: Handle<Mesh>,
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
    WallSpark,
    Dust,
    TireSmoke,
    Smoke,
    Fire,
    Repair,
    Flash,
    RepairFlash,
    Fragment(usize),
}
impl Kind {
    fn streak(self) -> bool {
        matches!(self, Self::Spark | Self::WallSpark | Self::Repair)
    }

    fn scale(self, size: f32, aspect: f32) -> Vec3 {
        let length = if self == Self::WallSpark { 1.6 } else { 1.0 };
        Vec3::new(size * aspect, size * length, size)
    }

    fn mesh(self, assets: &EffectAssets) -> Handle<Mesh> {
        match self {
            Self::Fragment(_) => assets.chip.clone(),
            kind if kind.streak() => assets.streak.clone(),
            _ => assets.puff.clone(),
        }
    }

    fn billboard(self) -> bool {
        matches!(
            self,
            Self::Dust
                | Self::TireSmoke
                | Self::Smoke
                | Self::Fire
                | Self::Flash
                | Self::RepairFlash
        )
    }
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
    aspect: f32,
    angle: f32,
}
pub(in crate::presentation) fn translucent(color: Color) -> StandardMaterial {
    StandardMaterial {
        base_color: color,
        alpha_mode: AlphaMode::Blend,
        cull_mode: None,
        unlit: true,
        ..default()
    }
}

pub(crate) fn prepare(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    definition: &RaceDefinition,
) {
    let emissive = |color: LinearRgba| StandardMaterial {
        base_color: Color::linear_rgb(color.red, color.green, color.blue),
        emissive: color,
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
        puff: meshes.add(puff_mesh()),
        streak: meshes.add(Cuboid::new(0.024, 0.16, 0.024)),
        chip: meshes.add(Cuboid::new(0.18, 0.025, 0.25)),
        spark: materials.add(emissive(LinearRgba::rgb(8.0, 2.2, 0.1))),
        dust: materials.add(translucent(Color::srgba_u8(
            ground[0].saturating_add(32),
            ground[1].saturating_add(26),
            ground[2].saturating_add(16),
            125,
        ))),
        tire_smoke: materials.add(translucent(Color::srgba(0.82, 0.84, 0.86, 0.38))),
        smoke: materials.add(translucent(Color::srgba(0.16, 0.14, 0.13, 0.75))),
        fire: materials.add(translucent(Color::linear_rgba(3.0, 0.42, 0.03, 0.83))),
        repair: materials.add(emissive(LinearRgba::rgb(0.1, 4.0, 5.0))),
        flash: materials.add(translucent(Color::linear_rgba(4.0, 1.2, 0.16, 0.50))),
        repair_flash: materials.add(translucent(Color::linear_rgba(0.1, 1.2, 1.7, 0.34))),
        fragments,
    });
}

/// A feathered, slightly irregular disc. Vertex alpha gives each puff a soft
/// edge on both HDR and LDR targets, and all billboard effects share the mesh.
pub(in crate::presentation) fn puff_mesh() -> Mesh {
    const SIDES: u32 = 12;
    let mut positions = vec![[0.0; 3]];
    let mut colors = vec![[1.0; 4]];
    let mut indices = Vec::new();
    for (radius, alpha) in [(0.038, 0.64), (0.062, 0.24), (0.08, 0.0)] {
        for i in 0..SIDES {
            let angle = std::f32::consts::TAU * f32::from(u16::try_from(i).unwrap()) / 12.0;
            let (sin, cos) = angle.sin_cos();
            let radius = radius * (1.0 + 0.12 * (angle * 3.0 + 0.6).sin());
            positions.push([cos * radius, sin * radius, 0.0]);
            colors.push([1.0, 1.0, 1.0, alpha]);
        }
    }
    for i in 0..SIDES {
        let next = (i + 1) % SIDES;
        indices.extend([0, 1 + i, 1 + next]);
        for start in [1, 1 + SIDES] {
            let a = start + i;
            let b = start + next;
            indices.extend([a, a + SIDES, b + SIDES, a, b + SIDES, b]);
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_NORMAL,
        vec![[0.0, 0.0, 1.0]; positions.len()],
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}
pub(super) struct Emitter<'a, 'w, 's> {
    pub commands: &'a mut Commands<'w, 's>,
    pub assets: &'a EffectAssets,
    pub remaining: usize,
}
impl Emitter<'_, '_, '_> {
    pub fn burst(&mut self, center: Vec3, seed: u32, count: usize, kind: Kind) {
        self.burst_moving(center, seed, count, kind, Vec3::ZERO);
    }

    pub fn burst_moving(&mut self, center: Vec3, seed: u32, count: usize, kind: Kind, drift: Vec3) {
        let count = count.min(self.remaining);
        self.remaining -= count;
        for index in 0..count {
            let direction = direction(seed, u32::try_from(index).expect("bounded particles"));
            let variation = 0.75 + direction.y * 0.6;
            let (material, velocity, lifetime, growth, scale, gravity) = match kind {
                Kind::Spark | Kind::WallSpark => {
                    (&self.assets.spark, direction * 6.0, 0.34, -0.7, 1.4, 11.0)
                }
                Kind::Dust => (
                    &self.assets.dust,
                    direction * 0.35 + Vec3::Y * 0.35,
                    0.65,
                    1.6,
                    2.3,
                    0.0,
                ),
                Kind::TireSmoke => (
                    &self.assets.tire_smoke,
                    direction * 0.3 + Vec3::Y * 0.4,
                    0.55,
                    1.5,
                    1.9,
                    0.0,
                ),
                Kind::Smoke => (
                    &self.assets.smoke,
                    direction * 0.15 + Vec3::Y * 0.7,
                    1.6,
                    1.1,
                    4.2,
                    -0.2,
                ),
                Kind::Fire => (
                    &self.assets.fire,
                    direction * 0.25 + Vec3::Y * 0.9,
                    0.55,
                    1.1,
                    2.8,
                    -0.1,
                ),
                Kind::Repair => (&self.assets.repair, direction * 3.5, 0.8, -0.3, 0.8, -1.8),
                Kind::Flash => (&self.assets.flash, Vec3::ZERO, 0.22, 5.0, 19.0, 0.0),
                Kind::RepairFlash => (&self.assets.repair_flash, Vec3::ZERO, 0.5, 1.4, 16.0, 0.0),
                Kind::Fragment(id) => (
                    &self.assets.fragments[id],
                    direction * 3.0,
                    1.3,
                    0.0,
                    1.0,
                    9.8,
                ),
            };
            let velocity = velocity * variation + drift;
            let billboard = kind.billboard();
            let aspect = match kind {
                Kind::Fire => 0.52 + direction.y * 0.22,
                _ if billboard => 0.85 + direction.y * 0.55,
                _ => 1.0,
            };
            let origin = if matches!(kind, Kind::Smoke | Kind::Fire) {
                center + direction * 0.30
            } else {
                center
            };
            let scale = scale * variation;
            let rotation = if kind.streak() {
                Quat::from_rotation_arc(Vec3::Y, velocity.normalize_or(Vec3::Y))
            } else {
                Quat::IDENTITY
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
                    lifetime: lifetime * variation,
                    growth,
                    initial_scale: scale,
                    aspect,
                    angle: direction.z.atan2(direction.x),
                },
                Mesh3d(kind.mesh(self.assets)),
                MeshMaterial3d(material.clone()),
                NotShadowCaster,
                Transform::from_translation(origin)
                    .with_rotation(rotation)
                    .with_scale(kind.scale(scale, aspect)),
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
    camera: Query<&Transform, (With<super::super::RaceCamera>, Without<RaceParticle>)>,
    mut particles: Query<(Entity, &mut RaceParticle, &mut Transform)>,
) {
    bevy::tasks::ComputeTaskPool::get_or_init(bevy::tasks::TaskPool::new);
    let elapsed = time.delta_secs();
    let view = camera.single().map_or(Quat::IDENTITY, |pose| pose.rotation);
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
            match particle.kind {
                Kind::Fragment(_) => transform.rotate(Quat::from_scaled_axis(particle.spin * dt)),
                kind if kind.streak() => {
                    transform.rotation =
                        Quat::from_rotation_arc(Vec3::Y, particle.velocity.normalize_or(Vec3::Y));
                }
                _ => {
                    transform.rotation =
                        view * Quat::from_rotation_z(particle.angle + particle.age * 0.5);
                }
            }
            let fade = (1.0 - particle.age / particle.lifetime).sqrt();
            let scale =
                particle.initial_scale * (1.0 + particle.growth * particle.age).max(0.05) * fade;
            transform.scale = particle.kind.scale(scale, particle.aspect);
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
