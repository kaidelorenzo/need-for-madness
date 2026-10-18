//! Disposable race particles derived from snapshots; never simulation inputs.
use crate::race::Race;
use bevy::prelude::*;

#[derive(Resource)]
pub(super) struct EffectAssets {
    mesh: Handle<Mesh>,
    spark: Handle<StandardMaterial>,
    dust: Handle<StandardMaterial>,
    smoke: Handle<StandardMaterial>,
    fire: Handle<StandardMaterial>,
    repair: Handle<StandardMaterial>,
}

#[derive(Component)]
pub(super) struct RaceParticle {
    velocity: Vec3,
    age: f32,
    lifetime: f32,
    growth: f32,
}

#[derive(Resource, Default)]
pub(super) struct EffectObserver {
    frame: Option<u32>,
    round: u32,
}

pub(super) fn prepare(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let emissive = |color: bevy::color::LinearRgba| StandardMaterial {
        base_color: Color::WHITE,
        emissive: color,
        unlit: true,
        ..default()
    };
    commands.insert_resource(EffectAssets {
        mesh: meshes.add(Sphere::new(0.08)),
        spark: materials.add(emissive(bevy::color::LinearRgba::rgb(8.0, 2.2, 0.1))),
        dust: materials.add(StandardMaterial {
            base_color: Color::srgba(0.55, 0.42, 0.25, 0.45),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        }),
        smoke: materials.add(StandardMaterial {
            base_color: Color::srgba(0.08, 0.08, 0.08, 0.55),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        }),
        fire: materials.add(emissive(bevy::color::LinearRgba::rgb(7.0, 0.7, 0.05))),
        repair: materials.add(emissive(bevy::color::LinearRgba::rgb(0.1, 4.0, 5.0))),
    });
}

pub(super) fn emit(
    mut commands: Commands,
    race: Res<Race>,
    assets: Res<EffectAssets>,
    mut observer: ResMut<EffectObserver>,
    particles: Query<Entity, With<RaceParticle>>,
) {
    if observer.round != race.current.race.restart.round {
        observer.round = race.current.race.restart.round;
        observer.frame = None;
        for entity in &particles {
            commands.entity(entity).despawn();
        }
    }
    let frame = race.current.frame;
    if observer.frame.is_some_and(|seen| frame <= seen) {
        return;
    }
    observer.frame = Some(frame);
    let hz = race.definition.tick_hz();
    for current in &race.current.cars {
        let Some(previous) = race.previous.cars.get(usize::from(current.id.0)) else {
            continue;
        };
        let center = super::position(current) + Vec3::Y * 0.35;
        let seed = frame ^ (u32::from(current.id.0) * 0x9e37);
        let damage = current
            .physics
            .hitmag
            .saturating_sub(previous.physics.hitmag);
        if damage > 0 {
            let count =
                usize::try_from((damage / 35).clamp(4, 18)).expect("positive particle count");
            burst(
                &mut commands,
                &assets,
                center,
                seed,
                count,
                ParticleKind::Spark,
            );
        }
        if current.progress.repair.repairs > previous.progress.repair.repairs {
            burst(
                &mut commands,
                &assets,
                center,
                seed,
                24,
                ParticleKind::Repair,
            );
        }
        if current.physics.skid != 0
            && current.physics.wtouch
            && current.physics.speed.abs() > 20.0
            && frame.is_multiple_of((hz / 15).max(1))
        {
            burst(
                &mut commands,
                &assets,
                center - Vec3::Y * 0.3,
                seed,
                2,
                ParticleKind::Dust,
            );
        }
        if current.physics.is_destroyed() && frame.is_multiple_of((hz / 10).max(1)) {
            burst(&mut commands, &assets, center, seed, 1, ParticleKind::Smoke);
            burst(
                &mut commands,
                &assets,
                center,
                seed.rotate_left(11),
                1,
                ParticleKind::Fire,
            );
        }
    }
}

#[derive(Clone, Copy)]
enum ParticleKind {
    Spark,
    Dust,
    Smoke,
    Fire,
    Repair,
}

fn burst(
    commands: &mut Commands,
    assets: &EffectAssets,
    center: Vec3,
    seed: u32,
    count: usize,
    kind: ParticleKind,
) {
    for index in 0..count {
        let direction = direction(seed, u32::try_from(index).expect("bounded particle count"));
        let (material, velocity, lifetime, growth, scale) = match kind {
            ParticleKind::Spark => (assets.spark.clone(), direction * 4.5, 0.45, -0.7, 0.65),
            ParticleKind::Dust => (
                assets.dust.clone(),
                direction * 0.35 + Vec3::Y * 0.35,
                0.9,
                1.5,
                1.8,
            ),
            ParticleKind::Smoke => (
                assets.smoke.clone(),
                direction * 0.15 + Vec3::Y * 0.7,
                1.6,
                1.8,
                2.5,
            ),
            ParticleKind::Fire => (
                assets.fire.clone(),
                direction * 0.25 + Vec3::Y * 0.9,
                0.55,
                -0.2,
                1.2,
            ),
            ParticleKind::Repair => (assets.repair.clone(), direction * 2.5, 0.8, -0.3, 1.0),
        };
        commands.spawn((
            RaceParticle {
                velocity,
                age: 0.0,
                lifetime,
                growth,
            },
            Mesh3d(assets.mesh.clone()),
            MeshMaterial3d(material),
            Transform::from_translation(center).with_scale(Vec3::splat(scale)),
        ));
    }
}

fn direction(seed: u32, index: u32) -> Vec3 {
    let value = seed.wrapping_add(index.wrapping_mul(0x85eb_ca6b));
    let angle = (value & 0xffff) as f32 / 65_535.0 * std::f32::consts::TAU;
    let rise = 0.25 + ((value >> 16) as f32 / 65_535.0) * 0.75;
    Vec3::new(angle.cos(), rise, angle.sin()).normalize()
}

pub(super) fn animate(
    mut commands: Commands,
    time: Res<Time>,
    mut particles: Query<(Entity, &mut RaceParticle, &mut Transform)>,
) {
    let dt = time.delta_secs().min(0.05);
    for (entity, mut particle, mut transform) in &mut particles {
        particle.age += dt;
        if particle.age >= particle.lifetime {
            commands.entity(entity).despawn();
            continue;
        }
        particle.velocity.y -= 1.8 * dt;
        transform.translation += particle.velocity * dt;
        let scale = (1.0 + particle.growth * dt).max(0.05);
        transform.scale *= scale;
    }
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
