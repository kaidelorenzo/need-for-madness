//! CPU-only stage geometry preparation, separate from main-world asset registration.
use super::road_material::{StageMaterial, layer_depth_bias};
use super::{
    FinishOverlay, ModelSurface, OverviewScenery, checkpoint_art_material, checkpoint_art_mesh,
    finish_surface_mesh, glass_material, ground_material, has_renderable_polygon,
    is_checkpoint_art, is_finish_overlay, is_stage_ground_polygon, is_track_surface_polygon,
    placed_checkpoint_index, scenery_ground_mesh, stage_ground_art_layers,
    stage_ground_shadow_color, stage_polygon_mesh_selected, track_bounds, track_material,
    track_surface_mesh, world_position,
};
use bevy::prelude::*;
use nfm_sim::race::Track;

pub(crate) struct TrackGeometry {
    meshes: Vec<Mesh>,
    objects: Vec<ObjectGeometry>,
    ground: [Mesh; 3],
}

struct ObjectGeometry {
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
    handles: Vec<Handle<StageMaterial>>,
    layers: std::collections::BTreeMap<(usize, u16, bool), usize>,
}
impl TrackMaterials {
    fn new(materials: &mut Assets<StageMaterial>, night: bool) -> Self {
        Self {
            handles: vec![
                materials.add(StageMaterial {
                    base: track_material(),
                    ..default()
                }),
                materials.add(StageMaterial {
                    base: glass_material(),
                    ..default()
                }),
                materials.add(StageMaterial {
                    base: track_light_material(night),
                    ..default()
                }),
                materials.add(StageMaterial {
                    base: track_light_material(night),
                    ..default()
                }),
            ],
            layers: std::collections::BTreeMap::new(),
        }
    }
    fn layer_slot(
        &mut self,
        surface: usize,
        layer: u16,
        top_art: bool,
        materials: &mut Assets<StageMaterial>,
    ) -> usize {
        *self
            .layers
            .entry((surface, layer, top_art))
            .or_insert_with(|| {
                if layer == 0 && !top_art {
                    return surface;
                }
                let mut material = materials
                    .get(&self.handles[surface])
                    .expect("surface material exists")
                    .clone();
                material.base.depth_bias = layer_depth_bias(layer);
                if top_art {
                    material.base.cull_mode = Some(bevy::render::render_resource::Face::Back);
                    material.base.double_sided = false;
                    // Plane.java fixes gr(-14) paint brightness to 1.0; its
                    // authored color is not darkened by the face's slope.
                    material.base.unlit = true;
                }
                let index = self.handles.len();
                self.handles.push(materials.add(material));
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

fn prepare_layers(
    polygons: &[nfm_sim::model::Polygon],
    layers: &[u16],
    shadow_color: [u8; 3],
    include: impl Fn(&nfm_sim::model::Polygon) -> bool,
    add: &mut impl FnMut(Mesh) -> usize,
    ground_plane: Option<(i32, f32)>,
    night: bool,
) -> Vec<SurfaceGeometry> {
    let mut groups = std::collections::BTreeMap::<(usize, u16, bool), Vec<_>>::new();
    for (index, polygon) in polygons.iter().enumerate() {
        if !include(polygon) {
            continue;
        }
        let surface = ModelSurface::ALL
            .into_iter()
            .position(|surface| surface.includes(polygon))
            .expect("polygon has one surface material");
        groups
            .entry((surface, layers[index], is_top_road_art(polygon)))
            .or_default()
            .push(polygon.clone());
    }
    groups
        .into_iter()
        .filter_map(|((surface, layer, top_art), polygons)| {
            let mut mesh = stage_polygon_mesh_selected(
                &polygons,
                None,
                shadow_color,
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
            // Compute lighting from the original relief before compressing its
            // decorative height. Collision geometry remains untouched.
            if let Some((plane, scale)) = ground_plane {
                super::ground_art::compress_mesh(&mut mesh, plane, scale);
            }
            (mesh.count_vertices() > 0).then(|| SurfaceGeometry {
                mesh: add(mesh),
                surface,
                layer,
                top_art,
            })
        })
        .collect()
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
    materials: &[Handle<StageMaterial>],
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
    materials: &mut Assets<StageMaterial>,
    ground: [Mesh; 3],
) {
    for (layer, mesh) in ground.into_iter().enumerate() {
        let mut base = ground_material([255; 3]);
        // All decorative layers stay behind the road's first (zero) layer.
        base.depth_bias = [-12.0, -8.0, -4.0][layer];
        commands.spawn((
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(materials.add(StageMaterial { base, ..default() })),
            bevy::light::NotShadowCaster,
        ));
    }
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
        let night = track.atmosphere.lights_on;
        let artwork = track
            .objects
            .iter()
            .map(|object| super::ground_art::GroundArt::new(&object.model))
            .collect::<Vec<_>>();
        let ground_layers = stage_ground_art_layers(track, &artwork);
        for (object_index, object) in track.objects.iter().enumerate() {
            // Pointer identity is only a disposable render-cache key, never a simulation input.
            let checkpoint_index = placed_checkpoint_index(track, object);
            let plane = artwork[object_index].plane;
            let key = std::sync::Arc::as_ptr(&object.model) as usize;
            let surface_meshes = cache
                .entry(key)
                .or_insert_with(|| {
                    let polygons = object.model.polygons();
                    let local_layers = super::coplanar_layers(polygons);
                    let mut surfaces = prepare_layers(
                        polygons,
                        &local_layers,
                        ground_shadow_color,
                        |polygon| {
                            plane.is_none()
                                && polygon.material != nfm_sim::model::PolygonMaterial::Glass
                                && !is_stage_ground_polygon(polygon)
                                && !is_checkpoint_art(polygon)
                                && !is_finish_overlay(polygon)
                        },
                        &mut add,
                        None,
                        night,
                    );
                    if has_renderable_polygon(polygons, |polygon| {
                        is_track_surface_polygon(polygon, ModelSurface::Glass)
                    }) {
                        surfaces.push(SurfaceGeometry {
                            mesh: add(track_surface_mesh(
                                polygons,
                                ModelSurface::Glass,
                                ground_shadow_color,
                            )),
                            surface: ModelSurface::Glass as usize,
                            layer: 0,
                            top_art: false,
                        });
                    }
                    surfaces
                })
                .clone();
            // All static opaque/emissive artwork uses render depth, including
            // sloped markings where roads transition onto ramps.
            let ground_mesh = prepare_layers(
                object.model.polygons(),
                &ground_layers[object_index],
                ground_shadow_color,
                |polygon| plane.is_some() || is_stage_ground_polygon(polygon),
                &mut add,
                plane.map(|height| (height, artwork[object_index].height_scale)),
                night,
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
        stage_materials: &mut Assets<StageMaterial>,
        track: &Track,
    ) {
        let TrackGeometry {
            meshes: prepared_meshes,
            objects,
            ground,
        } = self;
        let mut surface_materials =
            TrackMaterials::new(stage_materials, track.atmosphere.lights_on);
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
            for surface in geometry.surfaces.into_iter().chain(geometry.ground) {
                if surface.surface == ModelSurface::Glass as usize {
                    let handle = loose_handles
                        .entry(surface.mesh)
                        .or_insert_with(|| meshes.add(prepared_meshes[surface.mesh].clone()))
                        .clone();
                    let mut entity = commands.spawn((
                        Mesh3d(handle),
                        MeshMaterial3d(surface_materials.handles[surface.surface].clone()),
                        transform,
                        bevy::light::NotShadowCaster,
                    ));
                    if overview_scenery {
                        entity.insert(ChildOf(overview_root));
                    }
                } else {
                    let material = surface_materials.layer_slot(
                        surface.surface,
                        surface.layer,
                        surface.top_art,
                        stage_materials,
                    );
                    add_to_batch(
                        &mut batches,
                        BatchKey::new(position, material, overview_scenery),
                        &prepared_meshes[surface.mesh],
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
        spawn_batches(
            commands,
            meshes,
            &surface_materials.handles,
            batches,
            overview_root,
        );
        spawn_ground(commands, meshes, stage_materials, ground);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tall_ramp_paint_faces_up_consistently_and_culls_its_underside() {
        use bevy::mesh::VertexAttributeValues;
        for source in [
            include_str!("../../../../assets/models/takeoff.rad"),
            include_str!("../../../../assets/models/uprise.rad"),
            include_str!("../../../../assets/models/riseroad.rad"),
        ] {
            let model = nfm_sim::model::Model::parse_object(source).unwrap();
            let layers = super::super::coplanar_layers(model.polygons());
            let mut meshes = Vec::new();
            let mut add = |mesh| {
                let id = meshes.len();
                meshes.push(mesh);
                id
            };
            let surfaces = prepare_layers(
                model.polygons(),
                &layers,
                [0; 3],
                is_top_road_art,
                &mut add,
                None,
                false,
            );
            assert!(!surfaces.is_empty());
            let mut assets = Assets::<StageMaterial>::default();
            let mut materials = TrackMaterials::new(&mut assets, false);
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
                    &mut assets,
                );
                let material = &assets.get(&materials.handles[index]).unwrap().base;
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
    use crate::presentation::stage_ground_layers;
    use bevy::{color::ColorToComponents, mesh::VertexAttributeValues};
    use nfm_sim::model::LightChannel;

    #[test]
    fn rough_road_prepares_shallow_relief_above_supporting_road_artwork() {
        let models = [
            include_str!("../../../../assets/models/road.rad"),
            include_str!("../../../../assets/models/bumproad.rad"),
            include_str!("../../../../assets/models/sideoff.rad"),
            include_str!("../../../../assets/models/bsideoff.rad"),
        ];
        let track = Track {
            objects: models
                .into_iter()
                .map(|source| nfm_sim::stage::PlacedObject {
                    model: std::sync::Arc::new(
                        nfm_sim::model::Model::parse_object(source).unwrap(),
                    ),
                    position: [0, 250, 0],
                    yaw: 0,
                    boundary: false,
                })
                .collect(),
            ..Default::default()
        };
        let geometry = TrackGeometry::prepare(&track);
        for rough in geometry.objects.iter().skip(1) {
            assert!(rough.surfaces.is_empty());
            assert!(!rough.ground.is_empty());
            assert!(rough.ground.iter().any(|surface| surface.layer > 0));
            for surface in &rough.ground {
                let mesh = &geometry.meshes[surface.mesh];
                assert!(mesh.count_vertices() > 0);
                let Some(VertexAttributeValues::Float32x3(positions)) =
                    mesh.attribute(Mesh::ATTRIBUTE_POSITION)
                else {
                    panic!("positions");
                };
                assert!(positions.iter().all(|v| v[1] >= 0.0 && v[1] <= 0.050_001));
            }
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
                            super::super::stage_polygon_footprint(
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
                            && super::super::ground_footprints_overlap(road, paint)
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
        world.init_resource::<Assets<StandardMaterial>>();
        world.init_resource::<Assets<StageMaterial>>();
        world
            .run_system_once(
                move |mut commands: Commands,
                      mut meshes: ResMut<Assets<Mesh>>,
                      mut materials: ResMut<Assets<StandardMaterial>>,
                      mut stage_materials: ResMut<Assets<StageMaterial>>| {
                    commands.spawn_empty().with_children(|parent| {
                        geometry.take().unwrap().spawn(
                            parent,
                            &mut meshes,
                            &mut materials,
                            &mut stage_materials,
                            &track,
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
