//! Modern repair-station presentation driven by immutable stage metadata.
//!
//! The original ring advanced its orientation by 11 degrees per reference update
//! in [`ContO.electrify`](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/ContO.java#L1764).
//! at the racing loop's nominal cadence. The lightning pulses with the
//! transform of a fixed mesh.
use bevy::{asset::RenderAssetUsages, mesh::PrimitiveTopology, prelude::*};
use nfm_sim::race::Track;

const ROTATION_SPEED: f32 =
    11.0 * nfm_sim::race::LEGACY_UPDATES_PER_SECOND * std::f32::consts::PI / 180.0;
const PULSE_HZ: f32 = 4.0;
const PULSE_AMPLITUDE: f32 = 0.15;
const ARC_COUNT: usize = 4;
const ARC_SEGMENTS: usize = 8;

#[derive(Component)]
pub(super) struct RepairBeacon;

#[derive(Component)]
pub(super) struct RepairArc;

pub(super) fn spawn(
    commands: &mut ChildSpawnerCommands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    track: &Track,
) {
    if track.repairs.is_empty() {
        return;
    }
    let ring_mesh = meshes.add(Torus::new(5.85, 6.15));
    let node_mesh = meshes.add(Sphere::new(0.14));
    let material = materials.add(StandardMaterial {
        base_color: Color::srgb(0.55, 0.95, 1.0),
        emissive: bevy::color::LinearRgba::rgb(0.2, 5.0, 7.0),
        unlit: true,
        cull_mode: None,
        ..default()
    });
    for (index, station) in track.repairs.iter().enumerate() {
        let seed = u32::try_from(index).expect("bounded repair count") ^ 0x7f4a_7c15;
        let arc_mesh = meshes.add(lightning_mesh(seed));
        let base_rotation = if station.rotated {
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)
        } else {
            Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)
        };
        commands
            .spawn((
                RepairBeacon,
                Transform::from_translation(super::world_position(station.position))
                    .with_rotation(base_rotation),
                Visibility::default(),
            ))
            .with_children(|beacon| {
                beacon.spawn((
                    Mesh3d(ring_mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    bevy::light::NotShadowCaster,
                ));
                beacon.spawn((
                    RepairArc,
                    Mesh3d(arc_mesh),
                    MeshMaterial3d(material.clone()),
                    bevy::light::NotShadowCaster,
                ));
                for quarter in 0..4 {
                    let angle = quarter as f32 * std::f32::consts::FRAC_PI_2;
                    beacon.spawn((
                        Mesh3d(node_mesh.clone()),
                        MeshMaterial3d(material.clone()),
                        bevy::light::NotShadowCaster,
                        Transform::from_xyz(angle.cos() * 6.0, 0.0, angle.sin() * 6.0),
                    ));
                }
            });
    }
}

pub(super) fn animate(
    time: Res<Time>,
    mut beacons: Query<&mut Transform, With<RepairBeacon>>,
    mut arcs: Query<&mut Transform, (With<RepairArc>, Without<RepairBeacon>)>,
) {
    for mut transform in &mut beacons {
        transform.rotate_local_y(ROTATION_SPEED * time.delta_secs());
    }
    let phase = time.elapsed_secs_wrapped() * std::f32::consts::TAU * PULSE_HZ;
    let width = 1.0 + PULSE_AMPLITUDE * phase.sin();
    for mut transform in &mut arcs {
        transform.scale.z = width;
    }
}

fn visual_noise(seed: u32, arc: u32, point: u32) -> f32 {
    let mut value = seed ^ arc.wrapping_mul(0x85eb_ca6b) ^ point.wrapping_mul(0xc2b2_ae35);
    value ^= value >> 16;
    value = value.wrapping_mul(0x7feb_352d);
    value ^= value >> 15;
    (value & 0xffff) as f32 / 32_767.5 - 1.0
}

fn lightning_mesh(seed: u32) -> Mesh {
    let mut positions = Vec::with_capacity(ARC_COUNT * ARC_SEGMENTS * 6);
    for arc in 0..ARC_COUNT {
        let arc = u32::try_from(arc).expect("small arc count");
        let band = (arc as f32 - 1.5) * 0.55;
        for segment in 0..ARC_SEGMENTS {
            let segment = u32::try_from(segment).expect("small arc segment count");
            let point = |index: u32| {
                let fraction = (segment + index) as f32 / ARC_SEGMENTS as f32;
                let x = -5.1 + fraction * 10.2;
                let taper = (fraction * std::f32::consts::PI).sin();
                let z = band + visual_noise(seed, arc, segment + index) * 0.65 * taper;
                Vec3::new(x, 0.0, z)
            };
            let start = point(0);
            let end = point(1);
            let half_width = Vec3::Z * 0.055;
            positions.extend([
                (start - half_width).to_array(),
                (end + half_width).to_array(),
                (end - half_width).to_array(),
                (start - half_width).to_array(),
                (start + half_width).to_array(),
                (end + half_width).to_array(),
            ]);
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_computed_normals()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::VertexAttributeValues;

    fn positions(mesh: &Mesh) -> &[[f32; 3]] {
        match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(values)) => values,
            other => panic!("unexpected repair arc positions: {other:?}"),
        }
    }

    #[test]
    fn lightning_shape_is_deterministic_and_varies_by_station() {
        let first = lightning_mesh(7);
        let replay = lightning_mesh(7);
        let next = lightning_mesh(8);
        assert_eq!(positions(&first), positions(&replay));
        assert_ne!(positions(&first), positions(&next));
        assert_eq!(positions(&first).len(), ARC_COUNT * ARC_SEGMENTS * 6);
    }

    #[test]
    fn animation_rotates_the_beacon_and_pulses_the_arc_with_transforms() {
        let mut app = App::new();
        let mut time = Time::<()>::default();
        let delta = 0.25 / PULSE_HZ;
        time.advance_by(std::time::Duration::from_secs_f32(delta));
        app.insert_resource(time).add_systems(Update, animate);
        let beacon = app
            .world_mut()
            .spawn((RepairBeacon, Transform::IDENTITY))
            .id();
        let arc = app
            .world_mut()
            .spawn((RepairArc, Transform::IDENTITY, ChildOf(beacon)))
            .id();

        app.update();

        let beacon = app.world().get::<Transform>(beacon).unwrap();
        let arc = app.world().get::<Transform>(arc).unwrap();
        assert!(
            beacon
                .rotation
                .abs_diff_eq(Quat::from_rotation_y(ROTATION_SPEED * delta), 1e-6)
        );
        assert_eq!(beacon.scale, Vec3::ONE);
        assert!(
            arc.scale
                .abs_diff_eq(Vec3::new(1.0, 1.0, 1.0 + PULSE_AMPLITUDE), 1e-6)
        );
    }

    #[test]
    fn original_reference_rotation_is_time_based() {
        let expected = 11.0 * nfm_sim::race::LEGACY_UPDATES_PER_SECOND;
        assert!((ROTATION_SPEED.to_degrees() - expected).abs() < 0.001);
    }
}
