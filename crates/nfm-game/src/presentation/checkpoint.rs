//! Local guidance for the next authoritative checkpoint.
use crate::race::Race;
use bevy::prelude::*;
use nfm_sim::race::{Axis, Checkpoint, Track};

#[derive(Component)]
pub(super) struct CheckpointGuide;

pub(super) fn spawn(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    track: &Track,
) {
    if track.checkpoints.is_empty() {
        return;
    }
    let beam = meshes.add(Cuboid::new(1.0, 1.0, 1.0));
    let material = materials.add(StandardMaterial {
        base_color: Color::srgba(1.0, 0.75, 0.12, 0.55),
        emissive: bevy::color::LinearRgba::rgb(3.0, 1.2, 0.02),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        cull_mode: None,
        ..default()
    });
    commands
        .spawn((
            CheckpointGuide,
            checkpoint_transform(&track.checkpoints[0], 1.0),
            Visibility::default(),
        ))
        .with_children(|guide| {
            for x in [-7.0, 7.0] {
                guide.spawn((
                    Mesh3d(beam.clone()),
                    MeshMaterial3d(material.clone()),
                    bevy::light::NotShadowCaster,
                    Transform::from_xyz(x, 3.0, 0.0).with_scale(Vec3::new(0.12, 6.0, 0.12)),
                ));
            }
            guide.spawn((
                Mesh3d(beam),
                MeshMaterial3d(material),
                bevy::light::NotShadowCaster,
                Transform::from_xyz(0.0, 6.0, 0.0).with_scale(Vec3::new(14.0, 0.12, 0.12)),
            ));
        });
}

pub(super) fn animate(
    race: Res<Race>,
    time: Res<Time>,
    mut guides: Query<(&mut Transform, &mut Visibility), With<CheckpointGuide>>,
) {
    let Some(player) = race.current.cars.first() else {
        return;
    };
    let Some(checkpoint) = race
        .definition
        .track()
        .checkpoints
        .get(player.progress.next_checkpoint)
    else {
        return;
    };
    let pulse = 1.0 + (time.elapsed_secs() * 4.0).sin() * 0.035;
    let visible = player.progress.finished_at.is_none() && !player.physics.is_destroyed();
    for (mut transform, mut visibility) in &mut guides {
        *transform = checkpoint_transform(checkpoint, pulse);
        *visibility = if visible {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
}

fn checkpoint_transform(checkpoint: &Checkpoint, pulse: f32) -> Transform {
    let center = super::world_position([checkpoint.x, checkpoint.y, checkpoint.z]);
    Transform::from_translation(center)
        .with_rotation(if matches!(checkpoint.axis, Axis::X) {
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)
        } else {
            Quat::IDENTITY
        })
        .with_scale(Vec3::splat(pulse))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gate_axis_maps_to_the_same_canonical_orientation_as_stage_geometry() {
        let z = checkpoint_transform(
            &Checkpoint {
                x: 0,
                y: 250,
                z: 0,
                axis: Axis::Z,
            },
            1.0,
        );
        let x = checkpoint_transform(
            &Checkpoint {
                x: 0,
                y: 250,
                z: 0,
                axis: Axis::X,
            },
            1.0,
        );
        assert!((z.rotation * Vec3::X).distance(Vec3::X) < f32::EPSILON);
        assert!((x.rotation * Vec3::X).abs_diff_eq(-Vec3::Z, 1e-6));
    }
}
