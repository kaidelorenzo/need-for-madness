//! CPU-only stage geometry preparation, separate from main-world asset registration.
use super::model_mesh::{
    ModelSurface, checkpoint_art_mesh, finish_surface_mesh, has_renderable_polygon,
    is_checkpoint_art, is_finish_overlay, is_stage_ground_polygon, is_track_surface_polygon,
    placed_checkpoint_index, stage_ground_art_layers, stage_polygon_mesh_selected,
    track_surface_mesh,
};
use super::road_material::{RoadDepth, StageMaterial, layer_depth_bias};
use super::{
    FinishOverlay, OverviewScenery, PreviewGround, checkpoint_art_material, glass_material,
    ground_material, scenery_ground, stage_ground_shadow_color, track_material, world_position,
};
use bevy::prelude::*;
use nfm_sim::race::Track;

pub(crate) struct TrackGeometry {
    pub(super) backdrop: Option<super::backdrop::Prepared>,
    meshes: Vec<Mesh>,
    objects: Vec<ObjectGeometry>,
    batches: std::collections::BTreeMap<BatchKey, Mesh>,
    surface_materials: Vec<StageMaterial>,
    ground: super::ground::Ground,
    relief: Option<super::ground_relief::Prepared>,
}

struct ObjectGeometry {
    transform: Transform,
    overview_scenery: bool,
    surfaces: Vec<SurfaceGeometry>,
    ground: Vec<SurfaceGeometry>,
    checkpoint_art: Option<usize>,
    finish: Option<usize>,
    checkpoint_index: Option<usize>,
}

#[derive(Clone, Copy)]
struct SurfaceGeometry {
    mesh: usize,
    surface: usize,
    layer: u16,
    top_art: bool,
    early: bool,
}

// Plane.java restores `oc` for authored light faces at night, rather than
// adding a headlight-colored glow. Vertex colors retain that authored color;
// native unlit rendering bypasses scene shading and still receives stage fog.
// A small mesh-color radiance boost compensates the display tonemapper.
fn track_light_material(night: bool) -> StandardMaterial {
    StandardMaterial {
        unlit: night,
        ..track_material()
    }
}

struct TrackMaterials {
    values: Vec<StageMaterial>,
    layers: std::collections::BTreeMap<(usize, u16, bool, bool), usize>,
}
impl TrackMaterials {
    fn new(night: bool) -> Self {
        Self {
            values: vec![
                StageMaterial {
                    base: track_material(),
                    extension: RoadDepth::SOLID,
                },
                StageMaterial {
                    base: glass_material(),
                    ..default()
                },
                StageMaterial {
                    base: track_light_material(night),
                    ..default()
                },
                StageMaterial {
                    base: track_light_material(night),
                    ..default()
                },
            ],
            layers: std::collections::BTreeMap::new(),
        }
    }
    fn layer_slot(&mut self, surface: usize, layer: u16, top_art: bool, early: bool) -> usize {
        *self
            .layers
            .entry((surface, layer, top_art, early))
            .or_insert_with(|| {
                if layer == 0 && !top_art && !early {
                    return surface;
                }
                let mut material = self.values[surface].clone();
                material.base.depth_bias = layer_depth_bias(layer);
                if early {
                    material.base.alpha_mode = AlphaMode::Blend;
                    material.extension = RoadDepth::GROUND;
                }
                if top_art {
                    material.base.cull_mode = Some(bevy::render::render_resource::Face::Back);
                    material.base.double_sided = false;
                    // Plane.java fixes gr(-14) paint brightness to 1.0; its
                    // authored color is not darkened by the face's slope.
                    material.base.unlit = true;
                }
                let index = self.values.len();
                self.values.push(material);
                index
            })
    }
}

// Authored road paint belongs to the driving side. Its source winding varies
// even within one model; normalize it before native back-face culling/lighting.
fn is_top_road_art(polygon: &nfm_sim::model::Polygon) -> bool {
    polygon.surface.road
        && polygon.surface.legacy_shading == -14
        && super::polygon_normal(polygon).is_some_and(|normal| normal.y.abs() > 0.01)
}

/// Plane's constructor applies stage snap in sRGB byte space, then truncates.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "Java truncates after clamping each byte channel"
)]
fn stage_color(color: [u8; 3], snap: [i16; 3]) -> [u8; 3] {
    std::array::from_fn(|i| {
        let value = f32::from(color[i]);
        (value + value * (f32::from(snap[i]) / 100.0)).clamp(0.0, 255.0) as u8
    })
}

#[derive(Clone, Copy, Default)]
struct StageColors {
    shadow: [u8; 3],
    snap: [i16; 3],
}

fn prepare_layers(
    polygons: &[nfm_sim::model::Polygon],
    layers: &[u16],
    colors: StageColors,
    include: impl Fn(&nfm_sim::model::Polygon) -> bool,
    add: &mut impl FnMut(Mesh) -> usize,
    night: bool,
    early: impl Fn(&nfm_sim::model::Polygon) -> bool,
) -> Vec<SurfaceGeometry> {
    let mut groups = std::collections::BTreeMap::<(usize, u16, bool, bool), Vec<_>>::new();
    for (index, polygon) in polygons.iter().enumerate() {
        if !include(polygon) {
            continue;
        }
        let surface = ModelSurface::ALL
            .into_iter()
            .position(|surface| surface.includes(polygon))
            .expect("polygon has one surface material");
        let top_art = is_top_road_art(polygon);
        // A warped source quad can contain both a raised triangle and a
        // triangle exactly on its support plane. Classify the rendered
        // primitives: routing that flat triangle through relief loses its
        // coplanar depth ordering against ordinary road faces.
        for indices in super::triangulate_polygon(polygon) {
            let triangle = nfm_sim::model::Polygon {
                vertices: indices.into_iter().map(|i| polygon.vertices[i]).collect(),
                color: if polygon.material == nfm_sim::model::PolygonMaterial::Opaque {
                    stage_color(polygon.color, colors.snap)
                } else {
                    polygon.color
                },
                ..polygon.clone()
            };
            groups
                .entry((surface, layers[index], top_art, early(&triangle)))
                .or_default()
                .push(triangle);
        }
    }
    groups
        .into_iter()
        .filter_map(|((surface, layer, top_art, early), polygons)| {
            let mut mesh = stage_polygon_mesh_selected(
                &polygons,
                None,
                colors.shadow,
                top_art.then_some(Vec3::Y),
                |_| true,
            );
            if night
                && matches!(
                    ModelSurface::ALL[surface],
                    ModelSurface::FrontLight | ModelSurface::RearLight
                )
            {
                // Self-lit colors still pass through the display tonemapper.
                // Give them radiance headroom rather than a fixed white glow.
                if let Some(bevy::mesh::VertexAttributeValues::Float32x4(colors)) =
                    mesh.attribute_mut(Mesh::ATTRIBUTE_COLOR)
                {
                    for color in colors {
                        for channel in &mut color[..3] {
                            *channel *= 1.5;
                        }
                    }
                }
            }
            (mesh.count_vertices() > 0).then(|| SurfaceGeometry {
                mesh: add(mesh),
                surface,
                layer,
                top_art,
                early,
            })
        })
        .collect()
}

/// Keep static draw preparation bounded without turning the entire stage into
/// one mesh that remains visible whenever any small part enters the frustum.
const CHUNK_SIZE: f32 = 64.0;
// The menu first draws the whole track. Use fewer uploads for its static
// opaque artwork while retaining spatial culling through the grid handoff.
const PREVIEW_CHUNK_SIZE: f32 = 256.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct BatchKey {
    cell: [i32; 2],
    material: usize,
    overview_scenery: bool,
    early: bool,
    ground_order: i32,
}

impl BatchKey {
    #[allow(clippy::cast_possible_truncation)] // Authored stages are far inside i32 world cells.
    fn new(
        position: Vec3,
        material: usize,
        overview_scenery: bool,
        early: bool,
        layer: u16,
        chunk_size: f32,
    ) -> Self {
        Self {
            cell: [
                (position.x / chunk_size).floor() as i32,
                (position.z / chunk_size).floor() as i32,
            ],
            material,
            overview_scenery,
            early,
            ground_order: -(i32::from(layer) * 4),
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

fn prepare_batches(
    objects: &[ObjectGeometry],
    meshes: &[Mesh],
    materials: &mut TrackMaterials,
    chunk_size: f32,
) -> std::collections::BTreeMap<BatchKey, Mesh> {
    let mut batches = std::collections::BTreeMap::new();
    for object in objects {
        for surface in object.surfaces.iter().chain(&object.ground) {
            if surface.surface == ModelSurface::Glass as usize {
                continue;
            }
            let material = materials.layer_slot(
                surface.surface,
                surface.layer,
                surface.top_art,
                surface.early,
            );
            add_to_batch(
                &mut batches,
                BatchKey::new(
                    object.transform.translation,
                    material,
                    object.overview_scenery,
                    surface.early,
                    surface.layer,
                    chunk_size,
                ),
                &meshes[surface.mesh],
                object.transform,
            );
        }
    }
    batches
}

fn spawn_batches(
    commands: &mut ChildSpawnerCommands,
    meshes: &mut Assets<Mesh>,
    materials: &[Handle<StageMaterial>],
    batches: std::collections::BTreeMap<BatchKey, Mesh>,
    overview_root: Entity,
) {
    for (key, mesh) in batches {
        let mut entity = commands.spawn((
            super::lighting::Surface::default(),
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(materials[key.material].clone()),
            bevy::light::NotShadowCaster,
        ));
        if key.early {
            entity.insert(super::ground_relief::StageOrder::Ground(key.ground_order));
        }
        if key.overview_scenery {
            entity.insert(ChildOf(overview_root));
        }
    }
}

fn spawn_ground(
    commands: &mut ChildSpawnerCommands,
    meshes: &mut Assets<Mesh>,
    images: &mut Assets<Image>,
    materials: &mut Assets<StageMaterial>,
    ground: super::ground::Ground,
) {
    let mut base = ground_material([255; 3]);
    base.base_color_texture = Some(images.add(ground.image));
    // The precomposed Java painter surface stays behind authored road layer zero.
    base.depth_bias = -12.0;
    base.alpha_mode = AlphaMode::Blend;
    let race_mesh = meshes.add(ground.mesh);
    let preview = ground.preview.map(|preview| {
        // Only the transition band blends. The textured field stays in the opaque ground phase.
        let fade = commands
            .spawn((
                Name::new("Preview ground fade"),
                super::lighting::Fade,
                Mesh3d(meshes.add(preview.fade)),
                MeshMaterial3d(materials.add(StageMaterial {
                    base: base.clone(),
                    extension: RoadDepth::default(),
                })),
                Visibility::Inherited,
                bevy::light::NotShadowCaster,
            ))
            .id();
        (meshes.add(preview.field), fade)
    });
    let field_mesh = preview.as_ref().map_or(&race_mesh, |(mesh, _)| mesh);
    let field = commands
        .spawn((
            Name::new("Ground field"),
            super::lighting::Surface::default(),
            Mesh3d(field_mesh.clone()),
            MeshMaterial3d(materials.add(StageMaterial {
                base,
                extension: RoadDepth::GROUND,
            })),
            super::ground_relief::StageOrder::Ground(12),
            bevy::light::NotShadowCaster,
        ))
        .id();
    if let Some((preview_mesh, fade)) = preview {
        let stage = commands.target_entity();
        commands.commands().entity(stage).insert(PreviewGround {
            field,
            fade,
            preview_mesh,
            race_mesh,
        });
    }
}

fn prepare_surfaces(
    model: &nfm_sim::model::Model,
    relief: bool,
    colors: StageColors,
    night: bool,
    add: &mut impl FnMut(Mesh) -> usize,
) -> Vec<SurfaceGeometry> {
    let polygons = model.polygons();
    let local_layers = super::model_mesh::coplanar_layers(polygons);
    let mut surfaces = prepare_layers(
        polygons,
        &local_layers,
        colors,
        |polygon| {
            !relief
                && polygon.material != nfm_sim::model::PolygonMaterial::Glass
                && !is_stage_ground_polygon(polygon)
                && !is_checkpoint_art(polygon)
                && !is_finish_overlay(polygon)
        },
        add,
        night,
        |_| false,
    );
    if has_renderable_polygon(polygons, |polygon| {
        is_track_surface_polygon(polygon, ModelSurface::Glass)
    }) {
        surfaces.push(SurfaceGeometry {
            mesh: add(track_surface_mesh(
                polygons,
                ModelSurface::Glass,
                colors.shadow,
            )),
            surface: ModelSurface::Glass as usize,
            layer: 0,
            top_art: false,
            early: false,
        });
    }
    surfaces
}

impl TrackGeometry {
    pub fn prepare(track: &Track) -> Self {
        Self::prepare_stage(track, false)
    }

    pub fn prepare_preview(track: &Track) -> Self {
        let mut geometry = Self::prepare_stage(track, true);
        for mesh in geometry.batches.values_mut() {
            // All attributes participate in the comparison, so authored
            // normals and colors at hard edges keep their separate vertices.
            mesh.merge_duplicate_vertices()
                .expect("unindexed static track triangles");
        }
        geometry
    }

    #[allow(
        clippy::too_many_lines,
        reason = "Stage assembly shares the source cache and relief builder through one object pass"
    )]
    fn prepare_stage(track: &Track, preview: bool) -> Self {
        let chunk_size = if preview {
            PREVIEW_CHUNK_SIZE
        } else {
            CHUNK_SIZE
        };
        let mut mesh_data = Vec::new();
        let mut objects = Vec::with_capacity(track.objects.len());
        let mut add = |mesh| {
            let index = mesh_data.len();
            mesh_data.push(mesh);
            index
        };
        let mut cache = std::collections::HashMap::new();
        let ground_shadow_color = stage_ground_shadow_color(track);
        let colors = StageColors {
            shadow: ground_shadow_color,
            snap: track.scenery.color_snap,
        };
        let night = track.atmosphere.lights_on;
        let artwork = track
            .objects
            .iter()
            .map(|object| super::ground_art::GroundArt::new(&object.model))
            .collect::<Vec<_>>();
        let ground_layers = stage_ground_art_layers(track, &artwork);
        let mut relief = super::ground_relief::Builder::default();
        for (object_index, object) in track.objects.iter().enumerate() {
            // Pointer identity is only a disposable render-cache key, never a simulation input.
            let checkpoint_index = placed_checkpoint_index(track, object);
            let plane = artwork[object_index].plane;
            let key = std::sync::Arc::as_ptr(&object.model) as usize;
            let surface_meshes = cache
                .entry(key)
                .or_insert_with(|| {
                    prepare_surfaces(&object.model, plane.is_some(), colors, night, &mut add)
                })
                .clone();
            // All static opaque/emissive artwork uses render depth, including
            // sloped markings where roads transition onto ramps.
            let mut relief_meshes = Vec::new();
            let mut ground_add = |mesh: Mesh| {
                let index = relief_meshes.len();
                relief_meshes.push(mesh);
                index
            };
            let mut ground_mesh = prepare_layers(
                object.model.polygons(),
                &ground_layers[object_index],
                colors,
                |polygon| plane.is_some() || is_stage_ground_polygon(polygon),
                &mut ground_add,
                night,
                |polygon| {
                    object.model.trackers().iter().any(|tracker| {
                        tracker.xy == 0
                            && tracker.zy == 0
                            && polygon.vertices.iter().all(|v| v[1] == tracker.y)
                    })
                },
            );
            let mut ordinary_ground = Vec::new();
            let transform = Transform::from_translation(world_position(object.position))
                .with_rotation(Quat::from_rotation_y((object.yaw as f32).to_radians()));
            let overview_scenery = object.boundary || object.model.semantics().decorative;
            for (mut surface, mesh) in ground_mesh.drain(..).zip(relief_meshes) {
                if plane.is_some() && !surface.early {
                    relief.push(&mesh, transform, surface.layer, overview_scenery);
                } else {
                    surface.mesh = add(mesh);
                    ordinary_ground.push(surface);
                }
            }
            ground_mesh = ordinary_ground;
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
                transform,
                overview_scenery,
                surfaces: surface_meshes,
                ground: ground_mesh,
                checkpoint_art: checkpoint_art_mesh,
                finish: finish_mesh,
                checkpoint_index,
            });
        }
        let mut surface_materials = TrackMaterials::new(night);
        let batches = prepare_batches(&objects, &mesh_data, &mut surface_materials, chunk_size);
        Self {
            backdrop: Some(super::backdrop::prepare(track)),
            meshes: mesh_data,
            objects,
            batches,
            surface_materials: surface_materials.values,
            ground: scenery_ground(track, preview),
            relief: relief.finish(),
        }
    }
    pub fn spawn(
        self,
        commands: &mut ChildSpawnerCommands,
        meshes: &mut Assets<Mesh>,
        images: &mut Assets<Image>,
        materials: &mut Assets<StandardMaterial>,
        stage_materials: &mut Assets<StageMaterial>,
    ) {
        let TrackGeometry {
            backdrop: _,
            meshes: prepared_meshes,
            objects,
            batches,
            surface_materials,
            ground,
            relief,
        } = self;
        let surface_materials: Vec<_> = surface_materials
            .into_iter()
            .map(|material| stage_materials.add(material))
            .collect();
        let checkpoint_art_material = materials.add(checkpoint_art_material());
        // Stage boundary and decorative geometry share a scene parent.
        let overview_root = commands
            .spawn((OverviewScenery, Transform::default(), Visibility::default()))
            .id();
        if let Some(prepared) = relief {
            prepared.spawn(commands, overview_root);
        }
        let mut loose_handles = std::collections::HashMap::new();
        for geometry in objects {
            let transform = geometry.transform;
            let overview_scenery = geometry.overview_scenery;
            for surface in geometry.surfaces.into_iter().chain(geometry.ground) {
                if surface.surface == ModelSurface::Glass as usize {
                    let handle = loose_handles
                        .entry(surface.mesh)
                        .or_insert_with(|| meshes.add(prepared_meshes[surface.mesh].clone()))
                        .clone();
                    let mut entity = commands.spawn((
                        Mesh3d(handle),
                        MeshMaterial3d(surface_materials[surface.surface].clone()),
                        transform,
                        bevy::light::NotShadowCaster,
                    ));
                    if overview_scenery {
                        entity.insert(ChildOf(overview_root));
                    }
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
        spawn_ground(commands, meshes, images, stage_materials, ground);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stage_snap_tints_authored_ramp_faces_before_lighting() {
        use bevy::mesh::VertexAttributeValues;
        assert_eq!(stage_color([117, 117, 117], [20, -20, -40]), [140, 93, 70]);
        let model = nfm_sim::model::Model::parse_object(include_str!(
            "../../../../assets/models/ramp30.rad"
        ))
        .unwrap();
        let face = model
            .polygons()
            .iter()
            .find(|p| p.color == [210, 210, 210])
            .unwrap();
        let mut meshes = Vec::new();
        let surfaces = prepare_layers(
            std::slice::from_ref(face),
            &[0],
            StageColors {
                shadow: [0; 3],
                snap: [20, -20, -40],
            },
            |_| true,
            &mut |mesh| {
                let index = meshes.len();
                meshes.push(mesh);
                index
            },
            false,
            |_| false,
        );
        let Some(VertexAttributeValues::Float32x4(colors)) =
            meshes[surfaces[0].mesh].attribute(Mesh::ATTRIBUTE_COLOR)
        else {
            panic!("vertex colors")
        };
        let expected = Color::srgb_u8(252, 168, 126).to_linear().to_f32_array();
        assert!(colors.iter().all(|color| {
            color
                .iter()
                .zip(expected)
                .all(|(a, b)| (a - b).abs() < f32::EPSILON)
        }));
    }

    #[test]
    fn warped_rough_road_faces_route_their_flat_triangles_as_ground() {
        let model = nfm_sim::model::Model::parse_object(include_str!(
            "../../../../assets/models/bumproad.rad"
        ))
        .unwrap();
        let face = &model.polygons()[41];
        assert!(face.vertices.iter().any(|v| v[1] < 0));
        let mut meshes = Vec::new();
        let surfaces = prepare_layers(
            std::slice::from_ref(face),
            &[2],
            StageColors::default(),
            |_| true,
            &mut |mesh| {
                let index = meshes.len();
                meshes.push(mesh);
                index
            },
            false,
            |polygon| polygon.vertices.iter().all(|v| v[1] == 0),
        );
        assert_eq!(surfaces.len(), 2);
        for surface in &surfaces {
            assert_eq!(surface.layer, 2);
            assert_eq!(meshes[surface.mesh].count_vertices(), 3);
        }
        assert!(surfaces.iter().any(|surface| surface.early));
        assert!(surfaces.iter().any(|surface| !surface.early));
    }

    #[test]
    fn tall_ramp_paint_faces_up_consistently_and_culls_its_underside() {
        use bevy::mesh::VertexAttributeValues;
        for source in [
            include_str!("../../../../assets/models/takeoff.rad"),
            include_str!("../../../../assets/models/uprise.rad"),
            include_str!("../../../../assets/models/riseroad.rad"),
        ] {
            let model = nfm_sim::model::Model::parse_object(source).unwrap();
            let layers = super::super::model_mesh::coplanar_layers(model.polygons());
            let mut meshes = Vec::new();
            let mut add = |mesh| {
                let id = meshes.len();
                meshes.push(mesh);
                id
            };
            let surfaces = prepare_layers(
                model.polygons(),
                &layers,
                StageColors::default(),
                is_top_road_art,
                &mut add,
                false,
                |_| false,
            );
            assert!(!surfaces.is_empty());
            let mut materials = TrackMaterials::new(false);
            for surface in surfaces {
                assert!(surface.top_art);
                let mesh = &meshes[surface.mesh];
                let Some(VertexAttributeValues::Float32x3(normals)) =
                    mesh.attribute(Mesh::ATTRIBUTE_NORMAL)
                else {
                    panic!("normals")
                };
                assert!(
                    normals.iter().all(|n| n[1] > 0.0),
                    "reversed dash winding must not produce a dim face"
                );
                let index = materials.layer_slot(
                    surface.surface,
                    surface.layer,
                    surface.top_art,
                    surface.early,
                );
                let material = &materials.values[index].base;
                assert_eq!(
                    material.cull_mode,
                    Some(bevy::render::render_resource::Face::Back)
                );
                assert!(!material.double_sided);
                assert!(
                    material.unlit,
                    "Java road paint bypasses directional shading"
                );
            }
        }
    }
    use crate::presentation::model_mesh::stage_ground_layers;
    use bevy::{color::ColorToComponents, mesh::VertexAttributeValues};
    use nfm_sim::model::LightChannel;

    #[test]
    fn preview_batches_reduce_uploads_and_preserve_material_and_layer_counts() {
        let track = nfm_content::Catalog::embedded().stage("1").unwrap();
        let driving = TrackGeometry::prepare(&track);
        let preview = TrackGeometry::prepare_preview(&track);
        let counts = |geometry: &TrackGeometry| {
            let mut counts = std::collections::BTreeMap::new();
            for (key, mesh) in &geometry.batches {
                *counts
                    .entry((
                        key.material,
                        key.overview_scenery,
                        key.early,
                        key.ground_order,
                    ))
                    .or_insert(0) += mesh
                    .indices()
                    .map_or_else(|| mesh.count_vertices(), bevy::mesh::Indices::len);
            }
            counts
        };
        assert_eq!(counts(&preview), counts(&driving));
        assert!(preview.batches.len() * 2 < driving.batches.len());
        let vertex_bytes = |geometry: &TrackGeometry| {
            geometry
                .batches
                .values()
                .map(Mesh::get_vertex_buffer_size)
                .sum::<usize>()
        };
        assert!(vertex_bytes(&preview) < vertex_bytes(&driving));
    }

    #[test]
    fn rough_road_prepares_full_height_relief_separate_from_solid_ground() {
        for source in [
            include_str!("../../../../assets/models/bumproad.rad"),
            include_str!("../../../../assets/models/sideoff.rad"),
            include_str!("../../../../assets/models/bsideoff.rad"),
        ] {
            let model = std::sync::Arc::new(nfm_sim::model::Model::parse_object(source).unwrap());
            let expected_height = model
                .polygons()
                .iter()
                .flat_map(|p| &p.vertices)
                .map(|v| -v[1])
                .max()
                .unwrap() as f32
                * super::super::LEGACY_SCALE;
            let track = Track {
                objects: vec![nfm_sim::stage::PlacedObject {
                    model,
                    position: [0, 250, 0],
                    yaw: 0,
                    boundary: false,
                }],
                ..Default::default()
            };
            let geometry = TrackGeometry::prepare(&track);
            assert!(geometry.objects[0].surfaces.is_empty());
            assert!(!geometry.objects[0].ground.is_empty());
            assert!(
                geometry.objects[0]
                    .ground
                    .iter()
                    .all(|surface| surface.early)
            );
            let relief = geometry
                .relief
                .expect("classified rough road uses its dedicated material");
            let Some(VertexAttributeValues::Float32x3(positions)) =
                relief.mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!("positions")
            };
            let height = positions.iter().map(|p| p[1]).fold(0.0_f32, f32::max);
            assert!(
                (height - expected_height).abs() < 0.0001,
                "source height is retained, not flattened or capped"
            );
        }
    }

    #[test]
    #[ignore = "descriptive asset-overlap report for the Majestic Duty playtest"]
    fn report_majestic_duty_rough_road_overlaps() {
        use super::super::model_mesh::{ground_footprints_overlap, stage_polygon_footprint};
        let track = nfm_content::Catalog::embedded().stage("19").unwrap();
        let artwork = track
            .objects
            .iter()
            .map(|object| super::super::ground_art::GroundArt::new(&object.model))
            .collect::<Vec<_>>();
        let layers = stage_ground_art_layers(&track, &artwork);
        let mut ordinary = Vec::new();
        for (index, object) in track.objects.iter().enumerate() {
            if artwork[index].plane.is_some() {
                continue;
            }
            for (polygon, face) in object.model.polygons().iter().enumerate() {
                if is_stage_ground_polygon(face) {
                    let footprint = stage_polygon_footprint(
                        face,
                        world_position(object.position),
                        Quat::from_rotation_y((object.yaw as f32).to_radians()),
                        layers[index][polygon],
                    );
                    ordinary.push((index, polygon, footprint));
                }
            }
        }
        let mut pairs = std::collections::BTreeMap::new();
        for (index, object) in track.objects.iter().enumerate() {
            if artwork[index].plane.is_none() {
                continue;
            }
            for (polygon, face) in artwork[index].polygons.iter().enumerate() {
                {
                    let footprint = stage_polygon_footprint(
                        face,
                        world_position(object.position),
                        Quat::from_rotation_y((object.yaw as f32).to_radians()),
                        layers[index][polygon],
                    );
                    for (other, other_polygon, other_footprint) in &ordinary {
                        if ground_footprints_overlap(&footprint, other_footprint) {
                            pairs
                                .entry((index, *other))
                                .or_insert((polygon, *other_polygon));
                        }
                    }
                }
            }
        }
        assert!(
            !pairs.is_empty(),
            "the original stage must exercise actual rough/ordinary road overlap"
        );
        for ((rough, road), (rough_polygon, road_polygon)) in pairs.into_iter().take(24) {
            println!(
                "MAJESTIC rough={rough}/{rough_polygon} at={:?} layer={} road={road}/{road_polygon} at={:?} layer={}",
                track.objects[rough].position,
                layers[rough][rough_polygon],
                track.objects[road].position,
                layers[road][road_polygon]
            );
        }
    }

    #[test]
    fn night_track_lights_keep_authored_colors_without_headlight_emission() {
        let night = track_light_material(true);
        assert!(night.unlit);
        assert_eq!(night.base_color, Color::WHITE);
        assert_eq!(night.emissive, bevy::color::LinearRgba::BLACK);
        assert!(night.fog_enabled);
        let day = track_light_material(false);
        assert!(!day.unlit);
        assert_eq!(day.emissive, bevy::color::LinearRgba::BLACK);
    }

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
        let reflectors = road
            .ground
            .iter()
            .filter(|ground| ground.surface == ModelSurface::FrontLight as usize)
            .collect::<Vec<_>>();
        assert!(
            !reflectors.is_empty(),
            "reflectors keep their light material"
        );
        assert_eq!(
            reflectors
                .iter()
                .map(|ground| geometry.meshes[ground.mesh].count_vertices())
                .sum::<usize>(),
            lamps.len() * 6
        );
        for ground in reflectors {
            let mesh = &geometry.meshes[ground.mesh];
            let Some(VertexAttributeValues::Float32x4(colors)) =
                mesh.attribute(Mesh::ATTRIBUTE_COLOR)
            else {
                panic!("reflector mesh needs colors");
            };
            for color in colors {
                for (actual, expected) in color.iter().zip(expected_color) {
                    assert!((actual - expected).abs() < f32::EPSILON);
                }
            }
        }
        assert!(
            !road
                .surfaces
                .iter()
                .any(|surface| surface.surface == ModelSurface::FrontLight as usize),
            "reflectors must not be duplicated by the model-local surface cache"
        );
    }

    fn stretch_junction() -> Track {
        let mut track = nfm_content::Catalog::embedded().stage("16").unwrap();
        track
            .objects
            .retain(|object| (160_000..180_000).contains(&object.position[2]) && !object.boundary);
        track
    }

    #[test]
    fn stretch_junction_ground_meshes_keep_authored_elevations() {
        let track = stretch_junction();
        let geometry = TrackGeometry::prepare(&track);
        let mut checked = 0;
        let mut top_layer = 0;
        for (object, prepared) in track.objects.iter().zip(&geometry.objects) {
            let heights = object
                .model
                .polygons()
                .iter()
                .filter(|p| is_stage_ground_polygon(p))
                .map(|p| super::super::model_position(p.vertices[0]).y)
                .collect::<Vec<_>>();
            for ground in &prepared.ground {
                let Some(VertexAttributeValues::Float32x3(positions)) =
                    geometry.meshes[ground.mesh].attribute(Mesh::ATTRIBUTE_POSITION)
                else {
                    panic!("ground mesh needs positions");
                };
                for position in positions {
                    assert!(
                        heights
                            .iter()
                            .any(|height| (position[1] - height).abs() < 1e-6),
                        "render layering lifted a junction vertex away from its authored surface: {position:?}"
                    );
                    checked += 1;
                }
                top_layer = top_layer.max(ground.layer);
            }
        }
        assert!(checked > 100, "must inspect the authored junction meshes");
        assert!(
            top_layer > 1,
            "junction must still resolve overlapping artwork"
        );
    }

    #[test]
    fn joining_roads_can_cover_the_underlying_roads_markings() {
        let track = stretch_junction();
        let layers = stage_ground_layers(&track);
        let footprints = track
            .objects
            .iter()
            .map(|object| {
                object
                    .model
                    .polygons()
                    .iter()
                    .enumerate()
                    .filter(|(_, polygon)| is_stage_ground_polygon(polygon))
                    .map(|(index, polygon)| {
                        (
                            index,
                            super::super::model_mesh::stage_polygon_footprint(
                                polygon,
                                super::super::world_position(object.position),
                                Quat::from_rotation_y((object.yaw as f32).to_radians()),
                                0,
                            ),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let mut covered = 0;
        for (top, top_polygons) in footprints.iter().enumerate() {
            if track.objects[top].position[2] != 170_000 {
                continue;
            }
            for (surface, road) in top_polygons {
                let color = track.objects[top].model.polygons()[*surface].color;
                if !matches!(color, [145, 145, 145] | [150, 150, 150]) {
                    continue;
                }
                for (bottom, bottom_polygons) in footprints[..top].iter().enumerate() {
                    if track.objects[bottom].position[2] != 170_000 {
                        continue;
                    }
                    for (marking, paint) in bottom_polygons {
                        if track.objects[bottom].model.polygons()[*marking].color == [180, 180, 180]
                            && super::super::model_mesh::ground_footprints_overlap(road, paint)
                        {
                            assert!(
                                layers[top][*surface] > layers[bottom][*marking],
                                "road {top}/{surface} must cover underlying marking {bottom}/{marking}"
                            );
                            covered += 1;
                        }
                    }
                }
            }
        }
        assert!(covered > 0, "exercise actual overlapping junction markings");
    }

    #[test]
    fn junction_batches_use_material_depth_ordering_without_lifting_meshes() {
        use bevy::ecs::system::RunSystemOnce;
        let track = stretch_junction();
        let geometry = TrackGeometry::prepare(&track);
        let top_layer = geometry
            .objects
            .iter()
            .flat_map(|object| &object.ground)
            .map(|ground| ground.layer)
            .max()
            .unwrap();
        let mut geometry = Some(geometry);
        let mut world = World::new();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<Image>>();
        world.init_resource::<Assets<StandardMaterial>>();
        world.init_resource::<Assets<StageMaterial>>();
        world
            .run_system_once(
                move |mut commands: Commands,
                      mut meshes: ResMut<Assets<Mesh>>,
                      mut images: ResMut<Assets<Image>>,
                      mut materials: ResMut<Assets<StandardMaterial>>,
                      mut stage_materials: ResMut<Assets<StageMaterial>>| {
                    commands.spawn_empty().with_children(|parent| {
                        geometry.take().unwrap().spawn(
                            parent,
                            &mut meshes,
                            &mut images,
                            &mut materials,
                            &mut stage_materials,
                        );
                    });
                },
            )
            .unwrap();
        let handles = world
            .query::<&MeshMaterial3d<StageMaterial>>()
            .iter(&world)
            .map(|handle| handle.0.clone())
            .collect::<Vec<_>>();
        let materials = world.resource::<Assets<StageMaterial>>();
        assert!(
            handles
                .iter()
                .any(|handle| (materials.get(handle).unwrap().base.depth_bias
                    - layer_depth_bias(top_layer))
                .abs()
                    < f32::EPSILON),
            "highest authored overlap layer must survive mesh batching"
        );
        assert!(layer_depth_bias(top_layer) > layer_depth_bias(0));
    }

    #[test]
    fn static_ramp_markings_keep_authored_geometry_and_depth_ordering() {
        let model = std::sync::Arc::new(
            nfm_sim::model::Model::parse_object(include_str!(
                "../../../../assets/models/takeoff.rad"
            ))
            .unwrap(),
        );
        let expected = model
            .polygons()
            .iter()
            .flat_map(|p| &p.vertices)
            .map(|vertex| super::super::model_position(*vertex))
            .collect::<Vec<_>>();
        let track = Track {
            objects: vec![nfm_sim::stage::PlacedObject {
                model,
                position: [0, 250, 0],
                yaw: 0,
                boundary: false,
            }],
            ..Default::default()
        };
        let geometry = TrackGeometry::prepare(&track);
        let object = &geometry.objects[0];
        assert!(
            object.surfaces.iter().any(|surface| surface.layer > 0),
            "sloped artwork needs ordered depth"
        );
        for surface in object.surfaces.iter().chain(&object.ground) {
            let Some(VertexAttributeValues::Float32x3(positions)) =
                geometry.meshes[surface.mesh].attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!("ramp needs positions");
            };
            assert!(
                positions
                    .iter()
                    .all(|position| expected.contains(&Vec3::from_array(*position))),
                "ramp artwork must not open seams by lifting vertices"
            );
        }
    }
}

#[cfg(test)]
mod render_tests;

#[cfg(test)]
#[test]
#[ignore = "all-stage geometry preparation and traversal report"]
fn built_in_relief_preparation_report() {
    let mut catalog = nfm_content::Catalog::embedded();
    for stage in 1..=32 {
        let track = catalog.stage(&stage.to_string()).unwrap();
        let source_triangles: usize = track
            .objects
            .iter()
            .filter_map(|object| {
                let plane = super::ground_art::GroundArt::new(&object.model).plane?;
                Some(
                    stage_polygon_mesh_selected(object.model.polygons(), None, [0; 3], None, |p| {
                        p.vertices.iter().any(|v| v[1] != plane)
                    })
                    .count_vertices()
                        / 3,
                )
            })
            .sum();
        let start = std::time::Instant::now();
        let geometry = TrackGeometry::prepare(&track);
        let preparation = start.elapsed();
        let prepared_triangles = geometry
            .meshes
            .iter()
            .map(|mesh| mesh.count_vertices() / 3)
            .sum::<usize>();
        let ground_triangles = geometry.ground.mesh.count_vertices() / 3;
        let ground_texture = geometry.ground.image.texture_descriptor.size;
        let ground_mebibytes = geometry
            .ground
            .image
            .data
            .as_ref()
            .map_or(0.0, |data| data.len() as f64 / 1_048_576.0);
        let Some(relief) = geometry.relief else {
            continue;
        };
        let mut order = Vec::new();
        let mut traversal = std::time::Duration::ZERO;
        let vertices = relief.mesh.count_vertices();
        for frame in 0..200 {
            let angle = f64::from(frame) * std::f64::consts::TAU / 200.0;
            let start = std::time::Instant::now();
            relief.tree.order(
                bevy::math::DVec4::new(angle.cos() * 500.0, 2.0, angle.sin() * 500.0, 1.0),
                true,
                &mut order,
            );
            traversal += start.elapsed();
            assert_eq!(order.len(), vertices);
            assert!(order.iter().all(|i| (*i as usize) < vertices));
            order.clear();
        }
        eprintln!(
            "stage={stage} prepare_ms={:.2} source_triangles={source_triangles} prepared_triangles={prepared_triangles} ground_triangles={ground_triangles} ground_texture={}x{} ground_mib={ground_mebibytes:.2} relief_triangles={} traversal_us={:.2}",
            preparation.as_secs_f64() * 1000.0,
            ground_texture.width,
            ground_texture.height,
            relief.mesh.count_vertices() / 3,
            traversal.as_secs_f64() * 1_000_000.0 / 200.0
        );
    }
}
