//! CPU-only stage geometry preparation, separate from main-world asset registration.
use super::ground_relief::{self, GroundRelief, GroundReliefMaterial};
use super::road_material::{StageMaterial, StageMaterialAssets, layer_depth_bias};
use super::{
    FinishOverlay, ModelSurface, OverviewScenery, checkpoint_art_material, checkpoint_art_mesh,
    finish_surface_mesh, glass_material, ground_material, has_renderable_polygon,
    is_checkpoint_art, is_finish_overlay, is_stage_ground_polygon, is_track_surface_polygon,
    light_material, placed_checkpoint_index, scenery_ground_mesh, stage_ground_layers,
    stage_ground_shadow_color, stage_polygon_mesh_selected, track_bounds, track_material,
    track_surface_mesh, world_position,
};
use bevy::prelude::*;
use nfm_sim::{model::LightChannel, race::Track};

pub(crate) struct TrackGeometry {
    meshes: Vec<Mesh>,
    objects: Vec<ObjectGeometry>,
    ground: [Mesh; 3],
}

struct ObjectGeometry {
    relief_plane: Option<i32>,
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
}

struct TrackMaterials {
    handles: Vec<Handle<StageMaterial>>,
    layers: std::collections::BTreeMap<(usize, u16), usize>,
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
                    base: light_material(LightChannel::Front, night),
                    ..default()
                }),
                materials.add(StageMaterial {
                    base: light_material(LightChannel::Rear, night),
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
        materials: &mut Assets<StageMaterial>,
    ) -> usize {
        *self.layers.entry((surface, layer)).or_insert_with(|| {
            if layer == 0 {
                return surface;
            }
            let mut material = materials
                .get(&self.handles[surface])
                .expect("surface material exists")
                .clone();
            material.base.depth_bias = layer_depth_bias(layer);
            let index = self.handles.len();
            self.handles.push(materials.add(material));
            index
        })
    }
}

#[derive(Default)]
struct ReliefMaterials {
    handles: Vec<Handle<GroundReliefMaterial>>,
    slots: std::collections::BTreeMap<(usize, i32), usize>,
}
impl ReliefMaterials {
    fn slot(
        &mut self,
        material: usize,
        height: i32,
        surfaces: &TrackMaterials,
        assets: &mut StageMaterialAssets,
    ) -> usize {
        *self.slots.entry((material, height)).or_insert_with(|| {
            let mut base = assets
                .surfaces
                .get(&surfaces.handles[material])
                .expect("stage material exists")
                .base
                .clone();
            base.opaque_render_method = bevy::material::OpaqueRendererMethod::Forward;
            let index = self.handles.len();
            self.handles.push(assets.relief.add(GroundReliefMaterial {
                base,
                extension: GroundRelief {
                    plane: Vec4::new(0.0, 1.0, 0.0, -world_position([0, height, 0]).y),
                },
            }));
            index
        })
    }
}

fn prepare_layers(
    polygons: &[nfm_sim::model::Polygon],
    layers: &[u16],
    shadow_color: [u8; 3],
    include: impl Fn(&nfm_sim::model::Polygon) -> bool,
    add: &mut impl FnMut(Mesh) -> usize,
) -> Vec<SurfaceGeometry> {
    let mut groups = std::collections::BTreeMap::<(usize, u16), Vec<_>>::new();
    for (index, polygon) in polygons.iter().enumerate() {
        if !include(polygon) {
            continue;
        }
        let surface = ModelSurface::ALL
            .into_iter()
            .position(|surface| surface.includes(polygon))
            .expect("polygon has one surface material");
        groups
            .entry((surface, layers[index]))
            .or_default()
            .push(polygon.clone());
    }
    groups
        .into_iter()
        .filter_map(|((surface, layer), polygons)| {
            let mesh = stage_polygon_mesh_selected(&polygons, None, shadow_color, None, |_| true);
            (mesh.count_vertices() > 0).then(|| SurfaceGeometry {
                mesh: add(mesh),
                surface,
                layer,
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

fn spawn_batches<M: bevy::pbr::Material>(
    commands: &mut ChildSpawnerCommands,
    meshes: &mut Assets<Mesh>,
    materials: &[Handle<M>],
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

fn spawn_checkpoint_art(
    commands: &mut ChildSpawnerCommands,
    mesh: Handle<Mesh>,
    material: Handle<StandardMaterial>,
    transform: Transform,
    overview: Option<Entity>,
    finish: Option<usize>,
) {
    for rotation in [Quat::IDENTITY, Quat::from_rotation_y(std::f32::consts::PI)] {
        let mut entity = commands.spawn((
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            transform.mul_transform(Transform::from_rotation(rotation)),
            bevy::light::NotShadowCaster,
        ));
        if let Some(checkpoint) = finish {
            entity.insert((FinishOverlay { checkpoint }, Visibility::Hidden));
        }
        if let Some(parent) = overview {
            entity.insert(ChildOf(parent));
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
        let ground_layers = stage_ground_layers(track);
        for (object_index, object) in track.objects.iter().enumerate() {
            // Pointer identity is only a disposable render-cache key, never a simulation input.
            let checkpoint_index = placed_checkpoint_index(track, object);
            let relief_plane = ground_relief::support_plane(&object.model);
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
                            relief_plane.is_none()
                                && polygon.material != nfm_sim::model::PolygonMaterial::Glass
                                && !is_stage_ground_polygon(polygon)
                                && !is_checkpoint_art(polygon)
                                && !is_finish_overlay(polygon)
                        },
                        &mut add,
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
                |polygon| relief_plane.is_some() || is_stage_ground_polygon(polygon),
                &mut add,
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
                relief_plane,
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
        stage_materials: &mut StageMaterialAssets,
        track: &Track,
    ) {
        let TrackGeometry {
            meshes: prepared_meshes,
            objects,
            ground,
        } = self;
        let mut surface_materials =
            TrackMaterials::new(&mut stage_materials.surfaces, track.atmosphere.lights_on);
        let checkpoint_art_material = materials.add(checkpoint_art_material());
        // One visibility owner keeps the menu's overview transition cheap and
        // makes every decorative chunk inherit the same state.
        let overview_root = commands
            .spawn((OverviewScenery, Transform::default(), Visibility::default()))
            .id();
        let mut batches = std::collections::BTreeMap::new();
        let mut relief_batches = std::collections::BTreeMap::new();
        let mut relief_materials = ReliefMaterials::default();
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
                        &mut stage_materials.surfaces,
                    );
                    let (batches, material) = if let Some(plane) = geometry.relief_plane {
                        // Yaw leaves a horizontal plane unchanged. Use the world
                        // plane so identical material batches can span objects.
                        let height = object.position[1] + plane;
                        let slot = relief_materials.slot(
                            material,
                            height,
                            &surface_materials,
                            stage_materials,
                        );
                        (&mut relief_batches, slot)
                    } else {
                        (&mut batches, material)
                    };
                    add_to_batch(
                        batches,
                        BatchKey::new(position, material, overview_scenery),
                        &prepared_meshes[surface.mesh],
                        transform,
                    );
                }
            }
            for (mesh, finish) in [(geometry.checkpoint_art, false), (geometry.finish, true)] {
                let Some(mesh) = mesh else {
                    continue;
                };
                let handle = loose_handles
                    .entry(mesh)
                    .or_insert_with(|| meshes.add(prepared_meshes[mesh].clone()))
                    .clone();
                let finish =
                    finish.then(|| geometry.checkpoint_index.expect("checkpoint finish mesh"));
                spawn_checkpoint_art(
                    commands,
                    handle,
                    checkpoint_art_material.clone(),
                    transform,
                    overview_scenery.then_some(overview_root),
                    finish,
                );
            }
        }
        spawn_batches(
            commands,
            meshes,
            &surface_materials.handles,
            batches,
            overview_root,
        );
        spawn_batches(
            commands,
            meshes,
            &relief_materials.handles,
            relief_batches,
            overview_root,
        );
        spawn_ground(commands, meshes, &mut stage_materials.surfaces, ground);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{color::ColorToComponents, mesh::VertexAttributeValues};

    #[test]
    fn raised_ground_keeps_authored_meshes_and_uses_the_placed_support_plane() {
        use bevy::ecs::system::RunSystemOnce;
        let model = std::sync::Arc::new(
            nfm_sim::model::Model::parse_object(include_str!(
                "../../../../assets/models/bumproad.rad"
            ))
            .unwrap(),
        );
        let expected = model
            .polygons()
            .iter()
            .flat_map(|p| &p.vertices)
            .map(|v| super::super::model_position(*v))
            .collect::<Vec<_>>();
        let track = Track {
            objects: vec![nfm_sim::stage::PlacedObject {
                model,
                position: [1000, 950, 3000],
                yaw: 90,
                boundary: false,
            }],
            ..Default::default()
        };
        let geometry = TrackGeometry::prepare(&track);
        assert_eq!(geometry.objects[0].relief_plane, Some(0));
        let mut raised = false;
        for surface in geometry.objects[0]
            .surfaces
            .iter()
            .chain(&geometry.objects[0].ground)
        {
            let mesh = &geometry.meshes[surface.mesh];
            let Some(VertexAttributeValues::Float32x3(positions)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                panic!("artwork requires positions");
            };
            assert!(
                positions
                    .iter()
                    .all(|p| expected.contains(&Vec3::from_array(*p)))
            );
            raised |= positions.iter().any(|p| p[1] > 0.0);
            assert!(mesh.attribute(Mesh::ATTRIBUTE_NORMAL).is_some());
        }
        assert!(
            raised,
            "keep raised geometry rather than flattening the artwork"
        );
        let mut world = World::new();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<StandardMaterial>>();
        world.init_resource::<Assets<StageMaterial>>();
        world.init_resource::<Assets<GroundReliefMaterial>>();
        let mut geometry = Some(geometry);
        world
            .run_system_once(
                move |mut commands: Commands,
                      mut meshes: ResMut<Assets<Mesh>>,
                      mut materials: ResMut<Assets<StandardMaterial>>,
                      mut stage: StageMaterialAssets| {
                    commands.spawn_empty().with_children(|parent| {
                        geometry.take().unwrap().spawn(
                            parent,
                            &mut meshes,
                            &mut materials,
                            &mut stage,
                            &track,
                        );
                    });
                },
            )
            .unwrap();
        let handles = world
            .query::<&MeshMaterial3d<GroundReliefMaterial>>()
            .iter(&world)
            .map(|h| h.0.clone())
            .collect::<Vec<_>>();
        assert_ne!(handles.len(), 0);
        let materials = world.resource::<Assets<GroundReliefMaterial>>();
        for handle in handles {
            // World zero is Java Y=250: the placed Y=950 plane is at -7 m.
            assert_eq!(
                materials.get(&handle).unwrap().extension.plane,
                Vec4::new(0.0, 1.0, 0.0, 7.0)
            );
        }
    }

    #[test]
    fn flat_overlays_cover_relief_at_its_support_plane() {
        let relief = nfm_sim::model::Model::parse_object(
            "road()\ntracks(1)\n<track>\nradx(100)\nradz(100)\n</track>\n<p>\np(0,-10,0)\np(100,-20,0)\np(0,-10,100)\n</p>",
        ).unwrap();
        let flat =
            nfm_sim::model::Model::parse_object("<p>\np(0,0,0)\np(100,0,0)\np(0,0,100)\n</p>")
                .unwrap();
        let track = Track {
            objects: [relief, flat]
                .into_iter()
                .map(|model| nfm_sim::stage::PlacedObject {
                    model: std::sync::Arc::new(model),
                    position: [0, 250, 0],
                    yaw: 0,
                    boundary: false,
                })
                .collect(),
            ..Default::default()
        };
        let layers = super::super::stage_ground_layers(&track);
        assert!(
            layers[1][0] > layers[0][0],
            "flat artwork must cover relief on the same depth plane"
        );
        let geometry = TrackGeometry::prepare(&track);
        assert!(geometry.objects[0].surfaces.is_empty());
        assert_eq!(geometry.objects[0].ground[0].layer, layers[0][0]);
        assert_eq!(geometry.objects[1].ground[0].layer, layers[1][0]);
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
        world.init_resource::<Assets<GroundReliefMaterial>>();
        world
            .run_system_once(
                move |mut commands: Commands,
                      mut meshes: ResMut<Assets<Mesh>>,
                      mut materials: ResMut<Assets<StandardMaterial>>,
                      mut stage_materials: StageMaterialAssets| {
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
