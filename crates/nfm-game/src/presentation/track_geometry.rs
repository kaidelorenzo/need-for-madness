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
use nfm_sim::race::Track;

pub(crate) struct TrackGeometry {
    meshes: Vec<Mesh>,
    objects: Vec<ObjectGeometry>,
    ground: Mesh,
}
struct ObjectGeometry {
    surfaces: [Option<usize>; ModelSurface::COUNT],
    ground: Option<usize>,
    checkpoint_art: Option<usize>,
    finish: Option<usize>,
    checkpoint_index: Option<usize>,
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
            let ground_mesh =
                has_renderable_polygon(object.model.polygons(), is_stage_ground_polygon).then(
                    || {
                        add(track_ground_mesh(
                            object.model.polygons(),
                            &ground_offsets[object_index],
                            ground_shadow_color,
                        ))
                    },
                );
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
        let handles: Vec<_> = self
            .meshes
            .into_iter()
            .map(|mesh| meshes.add(mesh))
            .collect();
        let surface_materials = [
            materials.add(track_material()),
            materials.add(glass_material()),
            materials.add(light_material(nfm_sim::model::LightChannel::Front)),
            materials.add(light_material(nfm_sim::model::LightChannel::Rear)),
        ];
        let track_ground_material = materials.add(track_material());
        let checkpoint_art_material = materials.add(checkpoint_art_material());
        for (object, geometry) in track.objects.iter().zip(self.objects) {
            let position = world_position(object.position);
            let yaw = (object.yaw as f32).to_radians();
            let object_model_semantics = object.model.semantics();
            let mut object_entity = commands.spawn((
                Transform::from_translation(position).with_rotation(Quat::from_rotation_y(yaw)),
                Visibility::default(),
            ));
            if object.boundary || object_model_semantics.decorative {
                object_entity.insert(OverviewScenery);
            }
            object_entity.with_children(|object| {
                for (surface, (mesh, material)) in ModelSurface::ALL.into_iter().zip(
                    geometry
                        .surfaces
                        .map(|id| id.map(|id| handles[id].clone()))
                        .into_iter()
                        .zip(surface_materials.clone()),
                ) {
                    let Some(mesh) = mesh else { continue };
                    let mut surface_entity = object.spawn((Mesh3d(mesh), MeshMaterial3d(material)));
                    if !object_model_semantics.casts_shadow
                        || matches!(surface, ModelSurface::FrontLight | ModelSurface::RearLight)
                    {
                        surface_entity.insert(bevy::light::NotShadowCaster);
                    }
                }
                if let Some(id) = geometry.ground {
                    let mesh = handles[id].clone();
                    let mut ground_entity =
                        object.spawn((Mesh3d(mesh), MeshMaterial3d(track_ground_material.clone())));
                    if !object_model_semantics.casts_shadow {
                        ground_entity.insert(bevy::light::NotShadowCaster);
                    }
                }
                if let Some(id) = geometry.checkpoint_art {
                    let mesh = handles[id].clone();
                    for rotation in [Quat::IDENTITY, Quat::from_rotation_y(std::f32::consts::PI)] {
                        object.spawn((
                            Mesh3d(mesh.clone()),
                            MeshMaterial3d(checkpoint_art_material.clone()),
                            Transform::from_rotation(rotation),
                            bevy::light::NotShadowCaster,
                        ));
                    }
                }
                if let Some(id) = geometry.finish {
                    let mesh = handles[id].clone();
                    for rotation in [Quat::IDENTITY, Quat::from_rotation_y(std::f32::consts::PI)] {
                        object.spawn((
                            FinishOverlay {
                                checkpoint: geometry
                                    .checkpoint_index
                                    .expect("checkpoint finish mesh"),
                            },
                            Mesh3d(mesh.clone()),
                            MeshMaterial3d(checkpoint_art_material.clone()),
                            Transform::from_rotation(rotation),
                            bevy::light::NotShadowCaster,
                            Visibility::Hidden,
                        ));
                    }
                }
            });
        }
        commands.spawn((
            Mesh3d(meshes.add(self.ground)),
            MeshMaterial3d(materials.add(ground_material([255; 3]))),
        ));
    }
}
