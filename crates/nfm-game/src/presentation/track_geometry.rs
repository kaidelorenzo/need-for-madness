//! CPU-only stage geometry preparation, separate from main-world asset registration.
use super::{
    FinishOverlay, ModelSurface, OverviewScenery, checkpoint_art_material, checkpoint_art_mesh,
    finish_surface_mesh, glass_material, ground_material, has_renderable_polygon,
    is_checkpoint_art, is_finish_overlay, is_stage_ground_polygon, is_track_surface_polygon,
    light_material, placed_checkpoint_index, scenery_ground_mesh, stage_ground_offsets,
    stage_ground_shadow_color, track_bounds, track_ground_mesh, track_material, track_surface_mesh,
    world_position,
};
use bevy::prelude::*;
use nfm_sim::{model::LightChannel, race::Track};

pub(crate) struct TrackGeometry {
    meshes: Vec<Mesh>,
    objects: Vec<ObjectGeometry>,
    ground: Mesh,
}

struct ObjectGeometry {
    surfaces: [Option<usize>; ModelSurface::COUNT],
    ground: [Option<usize>; ModelSurface::COUNT],
    checkpoint_art: Option<usize>,
    finish: Option<usize>,
    checkpoint_index: Option<usize>,
}

/// Keep static draw preparation bounded without turning the entire stage into
/// one mesh that remains visible whenever any small part enters the frustum.
const CHUNK_SIZE: f32 = 64.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct BatchKey {
    cell: [i32; 2],
    material: usize,
    overview_scenery: bool,
}

impl BatchKey {
    #[allow(clippy::cast_possible_truncation)] // Authored stages are far inside i32 world cells.
    fn new(position: Vec3, material: usize, overview_scenery: bool) -> Self {
        Self {
            cell: [
                (position.x / CHUNK_SIZE).floor() as i32,
                (position.z / CHUNK_SIZE).floor() as i32,
            ],
            material,
            overview_scenery,
        }
    }
}

fn add_to_batch(
    batches: &mut std::collections::BTreeMap<BatchKey, Mesh>,
    key: BatchKey,
    mesh: &Mesh,
    transform: Transform,
) {
    let mesh = mesh.clone().transformed_by(transform);
    if let Some(batch) = batches.get_mut(&key) {
        batch
            .merge(&mesh)
            .expect("track batch meshes use one compatible vertex layout");
    } else {
        batches.insert(key, mesh);
    }
}

fn spawn_batches(
    commands: &mut ChildSpawnerCommands,
    meshes: &mut Assets<Mesh>,
    materials: &[Handle<StandardMaterial>; ModelSurface::COUNT],
    batches: std::collections::BTreeMap<BatchKey, Mesh>,
    overview_root: Entity,
) {
    for (key, mesh) in batches {
        let mut entity = commands.spawn((
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(materials[key.material].clone()),
            bevy::light::NotShadowCaster,
        ));
        if key.overview_scenery {
            entity.insert(ChildOf(overview_root));
        }
    }
}

fn spawn_ground(
    commands: &mut ChildSpawnerCommands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    ground: Mesh,
) {
    commands.spawn((
        Mesh3d(meshes.add(ground)),
        MeshMaterial3d(materials.add(ground_material([255; 3]))),
        // The terrain surrounds the course and is only viewed from above.
        bevy::light::NotShadowCaster,
    ));
}

impl TrackGeometry {
    pub fn prepare(track: &Track) -> Self {
        let mut mesh_data = Vec::new();
        let mut objects = Vec::with_capacity(track.objects.len());
        let mut add = |mesh| {
            let index = mesh_data.len();
            mesh_data.push(mesh);
            index
        };
        let mut cache = std::collections::HashMap::new();
        let ground_shadow_color = stage_ground_shadow_color(track);
        let ground_offsets = stage_ground_offsets(track);
        for (object_index, object) in track.objects.iter().enumerate() {
            // Pointer identity is only a disposable render-cache key, never a simulation input.
            let checkpoint_index = placed_checkpoint_index(track, object);
            let key = std::sync::Arc::as_ptr(&object.model) as usize;
            let surface_meshes = *cache.entry(key).or_insert_with(|| {
                ModelSurface::ALL.map(|surface| {
                    has_renderable_polygon(object.model.polygons(), |polygon| {
                        is_track_surface_polygon(polygon, surface)
                    })
                    .then(|| {
                        add(track_surface_mesh(
                            object.model.polygons(),
                            surface,
                            ground_shadow_color,
                        ))
                    })
                })
            });
            // Horizontal light/reflector artwork shares world-space layering
            // with road bases, but retains its own lighting material.
            let ground_mesh = ModelSurface::ALL.map(|surface| {
                has_renderable_polygon(object.model.polygons(), |polygon| {
                    is_stage_ground_polygon(polygon) && surface.includes(polygon)
                })
                .then(|| {
                    add(track_ground_mesh(
                        object.model.polygons(),
                        &ground_offsets[object_index],
                        ground_shadow_color,
                        surface,
                    ))
                })
            });
            let checkpoint_art_mesh = checkpoint_index
                .filter(|_| has_renderable_polygon(object.model.polygons(), is_checkpoint_art))
                .map(|_| {
                    add(checkpoint_art_mesh(
                        object.model.polygons(),
                        ground_shadow_color,
                    ))
                });
            let finish_mesh = checkpoint_index
                .filter(|_| has_renderable_polygon(object.model.polygons(), is_finish_overlay))
                .map(|_| {
                    add(finish_surface_mesh(
                        object.model.polygons(),
                        ground_shadow_color,
                    ))
                });
            objects.push(ObjectGeometry {
                surfaces: surface_meshes,
                ground: ground_mesh,
                checkpoint_art: checkpoint_art_mesh,
                finish: finish_mesh,
                checkpoint_index,
            });
        }
        let (min, max) = track_bounds(track);
        let center = (min + max) / 2.0;
        let size = max - min + Vec2::splat(200.0);
        Self {
            meshes: mesh_data,
            objects,
            ground: scenery_ground_mesh(center, size, track),
        }
    }
    pub fn spawn(
        self,
        commands: &mut ChildSpawnerCommands,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
        track: &Track,
    ) {
        let TrackGeometry {
            meshes: prepared_meshes,
            objects,
            ground,
        } = self;
        let night = track.atmosphere.lights_on;
        let surface_materials = [
            materials.add(track_material()),
            materials.add(glass_material()),
            materials.add(light_material(LightChannel::Front, night)),
            materials.add(light_material(LightChannel::Rear, night)),
        ];
        let checkpoint_art_material = materials.add(checkpoint_art_material());
        // One visibility owner keeps the menu's overview transition cheap and
        // makes every decorative chunk inherit the same state.
        let overview_root = commands
            .spawn((OverviewScenery, Transform::default(), Visibility::default()))
            .id();
        let mut batches = std::collections::BTreeMap::new();
        let mut loose_handles = std::collections::HashMap::new();
        for (object, geometry) in track.objects.iter().zip(objects) {
            let position = world_position(object.position);
            let yaw = (object.yaw as f32).to_radians();
            let transform =
                Transform::from_translation(position).with_rotation(Quat::from_rotation_y(yaw));
            let overview_scenery = object.boundary || object.model.semantics().decorative;
            for (surface_index, mesh) in geometry.surfaces.into_iter().enumerate() {
                let Some(mesh) = mesh else { continue };
                if surface_index == ModelSurface::Glass as usize {
                    let handle = loose_handles
                        .entry(mesh)
                        .or_insert_with(|| meshes.add(prepared_meshes[mesh].clone()))
                        .clone();
                    let mut entity = commands.spawn((
                        Mesh3d(handle),
                        MeshMaterial3d(surface_materials[surface_index].clone()),
                        transform,
                        bevy::light::NotShadowCaster,
                    ));
                    if overview_scenery {
                        entity.insert(ChildOf(overview_root));
                    }
                } else {
                    add_to_batch(
                        &mut batches,
                        BatchKey::new(position, surface_index, overview_scenery),
                        &prepared_meshes[mesh],
                        transform,
                    );
                }
            }
            for (surface_index, mesh) in geometry.ground.into_iter().enumerate() {
                if let Some(mesh) = mesh {
                    add_to_batch(
                        &mut batches,
                        BatchKey::new(position, surface_index, overview_scenery),
                        &prepared_meshes[mesh],
                        transform,
                    );
                }
            }
            if let Some(mesh) = geometry.checkpoint_art {
                let handle = loose_handles
                    .entry(mesh)
                    .or_insert_with(|| meshes.add(prepared_meshes[mesh].clone()))
                    .clone();
                for rotation in [Quat::IDENTITY, Quat::from_rotation_y(std::f32::consts::PI)] {
                    let mut entity = commands.spawn((
                        Mesh3d(handle.clone()),
                        MeshMaterial3d(checkpoint_art_material.clone()),
                        transform.mul_transform(Transform::from_rotation(rotation)),
                        bevy::light::NotShadowCaster,
                    ));
                    if overview_scenery {
                        entity.insert(ChildOf(overview_root));
                    }
                }
            }
            if let Some(mesh) = geometry.finish {
                let handle = loose_handles
                    .entry(mesh)
                    .or_insert_with(|| meshes.add(prepared_meshes[mesh].clone()))
                    .clone();
                for rotation in [Quat::IDENTITY, Quat::from_rotation_y(std::f32::consts::PI)] {
                    let mut entity = commands.spawn((
                        FinishOverlay {
                            checkpoint: geometry.checkpoint_index.expect("checkpoint finish mesh"),
                        },
                        Mesh3d(handle.clone()),
                        MeshMaterial3d(checkpoint_art_material.clone()),
                        transform.mul_transform(Transform::from_rotation(rotation)),
                        bevy::light::NotShadowCaster,
                        Visibility::Hidden,
                    ));
                    if overview_scenery {
                        entity.insert(ChildOf(overview_root));
                    }
                }
            }
        }
        spawn_batches(commands, meshes, &surface_materials, batches, overview_root);
        spawn_ground(commands, meshes, materials, ground);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{color::ColorToComponents, mesh::VertexAttributeValues};

    #[test]
    fn road_reflectors_keep_their_color_and_light_material_in_the_ground_layers() {
        let model = std::sync::Arc::new(
            nfm_sim::model::Model::parse_object(include_str!("../../../../assets/models/road.rad"))
                .unwrap(),
        );
        let lamps = model
            .polygons()
            .iter()
            .filter(|polygon| polygon.light == LightChannel::Front)
            .collect::<Vec<_>>();
        assert!(lamps.iter().all(|polygon| polygon.vertices.len() == 4));
        let color = lamps
            .first()
            .expect("original road fixture contains reflectors")
            .color;
        assert!(lamps.iter().all(|polygon| polygon.color == color));
        let expected_color = Color::srgb_u8(color[0], color[1], color[2])
            .to_linear()
            .to_f32_array();
        let track = Track {
            objects: vec![nfm_sim::stage::PlacedObject {
                model: model.clone(),
                position: [0, 250, 0],
                yaw: 0,
                boundary: false,
            }],
            ..Default::default()
        };
        let geometry = TrackGeometry::prepare(&track);
        let road = &geometry.objects[0];
        let mesh = &geometry.meshes[road.ground[ModelSurface::FrontLight as usize]
            .expect("horizontal reflectors must keep their light-material slot")];
        assert_eq!(mesh.count_vertices(), lamps.len() * 6);
        let Some(VertexAttributeValues::Float32x4(colors)) = mesh.attribute(Mesh::ATTRIBUTE_COLOR)
        else {
            panic!("reflector mesh needs vertex colors");
        };
        for color in colors {
            for (actual, expected) in color.iter().zip(expected_color) {
                assert!((actual - expected).abs() < f32::EPSILON);
            }
        }
        assert!(
            road.surfaces[ModelSurface::FrontLight as usize].is_none(),
            "reflectors must not be duplicated by the model-local surface cache"
        );
    }
}
