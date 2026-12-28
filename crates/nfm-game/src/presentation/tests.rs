use super::model_mesh::{
    CAR_LIGHT_SURFACE_OFFSET, COPLANAR_LAYER_HEIGHT, ModelSurface, car_mesh, car_surface_offsets,
    checkpoint_art_mesh, coplanar_layers, coplanar_offsets, coplanar_overlaps,
    ground_footprints_overlap, has_surface, is_checkpoint_model, is_finish_overlay,
    is_stage_ground_polygon, model_center, painted_color, placed_checkpoint_index, polygon_center,
    stage_ground_layers, stage_polygon_footprint, track_mesh, weathered_color,
};
use super::{
    CarPaint, car_material, checkpoint_art_material, glass_material, ground_material,
    light_material, pose_rotation, rim_material, scenery_ground, stage_ground_shadow_color,
    wheel_rotation, world_position,
};

#[test]
fn presentation_schedule_initializes_without_a_renderer() {
    let mut app = bevy::prelude::App::new();
    app.add_plugins((bevy::prelude::MinimalPlugins, super::PresentationPlugin));
    app.update();
    let mut cameras = app.world_mut().query_filtered::<(
        &bevy::prelude::Msaa,
        bevy::prelude::Has<bevy::prelude::IsDefaultUiCamera>,
    ), bevy::prelude::With<bevy::prelude::Camera3d>>();
    let (msaa, default_ui) = cameras.single(app.world()).unwrap();
    assert_eq!(*msaa, bevy::prelude::Msaa::Sample2);
    assert!(default_ui);
}

#[test]
fn sdr_without_msaa_starts_with_hardware_shadow_filtering() {
    use bevy::light::ShadowFilteringMethod;
    let mut app = bevy::prelude::App::new();
    app.insert_resource(super::RenderingSettings::new(
        false,
        nfm_config::MsaaSamples::Off,
    ));
    app.add_plugins((bevy::prelude::MinimalPlugins, super::PresentationPlugin));
    app.update();
    let mut cameras = app
        .world_mut()
        .query_filtered::<&ShadowFilteringMethod, bevy::prelude::With<super::RaceCamera>>();
    assert_eq!(
        *cameras.single(app.world()).unwrap(),
        ShadowFilteringMethod::Hardware2x2
    );
    assert_eq!(
        super::shadow_filter(false, bevy::prelude::Msaa::Sample2),
        ShadowFilteringMethod::default()
    );
}

#[test]
fn ldr_camera_keeps_pbr_exposure_without_hdr_postprocessing() {
    let mut app = bevy::prelude::App::new();
    app.insert_resource(super::RenderingSettings::new(
        false,
        nfm_config::MsaaSamples::Two,
    ));
    app.add_plugins((bevy::prelude::MinimalPlugins, super::PresentationPlugin));
    app.update();
    let mut cameras = app.world_mut().query_filtered::<(
        bevy::prelude::Has<bevy::camera::Hdr>,
        bevy::prelude::Has<bevy::camera::Exposure>,
        bevy::prelude::Has<bevy::core_pipeline::tonemapping::Tonemapping>,
    ), bevy::prelude::With<bevy::prelude::Camera3d>>();
    let (hdr, exposure, tonemapping) = cameras.single(app.world()).unwrap();
    assert!(!hdr);
    assert!(exposure);
    assert!(tonemapping);
}

#[test]
fn absent_surface_channels_are_not_renderable_meshes() {
    use nfm_sim::model::{LightChannel, PaintChannel, Polygon, SurfaceSemantics};
    let polygons = [Polygon {
        vertices: vec![[0, 0, 0], [10, 0, 0], [0, 10, 0]],
        color: [255; 3],
        material: nfm_sim::model::PolygonMaterial::Opaque,
        paint: PaintChannel::Fixed,
        light: LightChannel::None,
        surface: SurfaceSemantics::default(),
    }];
    assert!(has_surface(&polygons, ModelSurface::Opaque));
    assert!(!has_surface(&polygons, ModelSurface::Glass));
    assert!(!has_surface(&polygons, ModelSurface::FrontLight));
    assert!(!has_surface(&polygons, ModelSurface::RearLight));
}

#[test]
fn nonplanar_pile_face_with_a_horizontal_rim_remains_structural() {
    use nfm_sim::model::{LightChannel, PaintChannel, Polygon, SurfaceSemantics};
    let polygon = Polygon {
        vertices: vec![
            [-154, 0, 158],
            [9, 0, 195],
            [161, 0, 143],
            [78, -21, 66],
            [13, -18, 67],
            [-45, -25, 65],
        ],
        color: [120; 3],
        material: nfm_sim::model::PolygonMaterial::Opaque,
        paint: PaintChannel::Fixed,
        light: LightChannel::None,
        surface: SurfaceSemantics::default(),
    };

    assert!(!super::model_mesh::is_stage_ground_polygon(&polygon));
    assert_ne!(super::triangulate_polygon(&polygon), [] as [[usize; 3]; 0]);
}

#[test]
fn degenerate_surface_does_not_request_an_empty_render_mesh() {
    use nfm_sim::model::{LightChannel, PaintChannel, Polygon, SurfaceSemantics};
    let polygon = Polygon {
        vertices: vec![[0, 0, 0], [10, 0, 0], [20, 0, 0]],
        color: [120; 3],
        material: nfm_sim::model::PolygonMaterial::Opaque,
        paint: PaintChannel::Fixed,
        light: LightChannel::None,
        surface: SurfaceSemantics::default(),
    };

    assert!(!has_surface(&[polygon], ModelSurface::Opaque));
}

#[test]
fn canonical_left_heading_projects_to_chase_camera_left() {
    use bevy::prelude::*;
    use nfm_sim::world::WorldPose;
    let camera = Transform::from_xyz(0.0, 5.0, 10.0).looking_at(Vec3::Y, Vec3::Y);
    let screen_right = camera.rotation * Vec3::X;
    let left_forward = pose_rotation(WorldPose {
        position: [0.0; 3],
        yaw: 10.0,
        pitch: 0.0,
        roll: 0.0,
    }) * -Vec3::Z;
    assert!(left_forward.dot(screen_right) < 0.0);
}

#[test]
fn damaged_polygon_vertices_are_written_to_the_render_mesh() {
    use bevy::mesh::VertexAttributeValues;
    use bevy::prelude::Mesh;
    use nfm_sim::model::Polygon;
    let mut polygon = Polygon {
        vertices: vec![[-100, -50, 200], [100, -50, 200], [0, -100, -200]],
        color: [255, 0, 0],
        material: nfm_sim::model::PolygonMaterial::Opaque,
        paint: nfm_sim::model::PaintChannel::Fixed,
        light: nfm_sim::model::LightChannel::None,
        surface: nfm_sim::model::SurfaceSemantics::default(),
    };

    let before = car_mesh(
        std::slice::from_ref(&polygon),
        None,
        ModelSurface::Opaque,
        &[],
    );
    polygon.vertices[0][0] = -40;
    let after = car_mesh(&[polygon], None, ModelSurface::Opaque, &[]);
    let positions = |mesh: &Mesh| match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
        Some(VertexAttributeValues::Float32x3(values)) => values.clone(),
        other => panic!("unexpected position attribute: {other:?}"),
    };

    // Tessellators may reorder triangle corners. Inspect the uniquely
    // leftmost authored vertex rather than a particular buffer slot.
    let leftmost = |vertices: Vec<[f32; 3]>| {
        vertices
            .into_iter()
            .min_by(|a, b| a[0].total_cmp(&b[0]))
            .unwrap()
    };
    let before = leftmost(positions(&before));
    let after = leftmost(positions(&after));
    for (actual, expected) in before.into_iter().zip([-1.0, 0.5, -2.0]) {
        assert!((actual - expected).abs() < f32::EPSILON);
    }
    for (actual, expected) in after.into_iter().zip([-0.4, 0.5, -2.0]) {
        assert!((actual - expected).abs() < 1e-6);
    }
    assert!((before[0] - after[0]).abs() > 0.5);
}

fn wait_damage_geometry(world: &mut bevy::prelude::World) {
    use bevy::ecs::system::RunSystemOnce;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        world.run_system_once(super::present).unwrap();
        if world
            .query::<&super::VisualModel>()
            .iter(world)
            .all(|model| model.pending.is_none())
        {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "damage geometry timed out"
        );
        std::thread::yield_now();
    }
}

#[test]
fn collapsed_damage_surfaces_hide_without_uploading_empty_meshes_and_repair_restores_them() {
    use crate::race::{Mode, Race, StartSequence};
    use bevy::{ecs::system::RunSystemOnce, prelude::*};
    use nfm_sim::{definition::RaceDefinition, race::Simulation, roster::PlayerCount};
    bevy::tasks::AsyncComputeTaskPool::get_or_init(bevy::tasks::TaskPool::new);
    let definition = RaceDefinition::practice(PlayerCount::default());
    let simulation = Simulation::from_definition(&definition);
    let snapshot = simulation.snapshot();
    let pristine = snapshot.cars[0].body.polygons.clone();
    let mut world = World::new();
    world.init_resource::<Time>();
    world.init_resource::<Time<Fixed>>();
    world.init_resource::<Assets<Mesh>>();
    world.init_resource::<Assets<StandardMaterial>>();
    world.init_resource::<Assets<super::CarMaterial>>();
    world.init_resource::<super::CarRenderAssets>();
    let car = snapshot.cars[0].clone();
    let model = definition.cars()[0].clone();
    world
        .run_system_once(
            move |mut commands: Commands,
                  mut meshes: ResMut<Assets<Mesh>>,
                  mut materials: ResMut<Assets<StandardMaterial>>,
                  mut car_materials: ResMut<Assets<super::CarMaterial>>,
                  mut car_assets: ResMut<super::CarRenderAssets>| {
                super::spawn_car(
                    &mut commands,
                    &mut meshes,
                    (&mut materials, &mut car_materials),
                    &car,
                    &model,
                    CarPaint::default(),
                    &mut car_assets,
                );
            },
        )
        .unwrap();
    world.insert_resource(Race {
        mode: Mode::offline(simulation),
        previous: snapshot.clone(),
        current: snapshot,
        definition: definition.into(),
        error: None,
        start: StartSequence::Running,
    });
    for polygon in
        std::sync::Arc::make_mut(&mut world.resource_mut::<Race>().current.cars[0].body.polygons)
    {
        polygon.vertices.fill([0; 3]);
    }
    wait_damage_geometry(&mut world);
    let mut surfaces = world.query_filtered::<(&Mesh3d, &Visibility), With<super::CarSurface>>();
    assert!(surfaces.iter(&world).count() > 0);
    for (mesh, visibility) in surfaces.iter(&world) {
        assert_eq!(*visibility, Visibility::Hidden);
        assert!(
            world
                .resource::<Assets<Mesh>>()
                .get(&mesh.0)
                .unwrap()
                .count_vertices()
                > 0
        );
    }
    world.resource_mut::<Race>().current.cars[0].body.polygons = pristine;
    wait_damage_geometry(&mut world);
    for (mesh, visibility) in surfaces.iter(&world) {
        assert_eq!(*visibility, Visibility::Inherited);
        assert!(
            world
                .resource::<Assets<Mesh>>()
                .get(&mesh.0)
                .unwrap()
                .count_vertices()
                > 0
        );
    }
}

#[test]
fn authored_car_colors_are_not_multiplied_by_player_tints() {
    assert_eq!(car_material().base_color, bevy::prelude::Color::WHITE);
}

#[test]
fn damage_palette_uses_java_thresholds_without_recoloring_pristine_paint() {
    let color = [255, 0, 0];
    assert_eq!(weathered_color(color, 0), color);
    assert_eq!(weathered_color(color, 20), color);
    assert_eq!(weathered_color(color, 26), [179, 134, 134]);
    assert_eq!(weathered_color(color, 31), [179, 152, 152]);
    assert_eq!(weathered_color(color, 61), [128, 114, 108]);
}

#[test]
fn glass_and_lights_use_dedicated_modern_materials() {
    use bevy::prelude::{AlphaMode, Color};
    let glass = glass_material();
    assert_eq!(glass.base_color, Color::WHITE);
    assert_eq!(glass.alpha_mode, AlphaMode::Blend);
    assert!(glass.reflectance > 0.5);
    let front = light_material(nfm_sim::model::LightChannel::Front, false);
    let rear = light_material(nfm_sim::model::LightChannel::Rear, false);
    assert_eq!(front.emissive, bevy::color::LinearRgba::BLACK);
    assert_eq!(front.emissive, rear.emissive);
    assert!(
        !front.unlit && !rear.unlit,
        "unlit shaders bypass emissive lighting"
    );
    assert!(front.depth_bias.abs() < f32::EPSILON);
    assert!(rear.depth_bias.abs() < f32::EPSILON);
}

#[test]
fn tornado_lights_are_separated_outward_from_the_body_shell() {
    let model = nfm_sim::model::Model::parse_car(include_str!(
        "../../../../assets/models/2000tornados.rad"
    ))
    .unwrap();
    let center = model_center(model.polygons());
    let offsets = car_surface_offsets(model.polygons());
    let lights = model
        .polygons()
        .iter()
        .zip(offsets)
        .filter(|(polygon, _)| polygon.light != nfm_sim::model::LightChannel::None)
        .collect::<Vec<_>>();
    assert_ne!(lights, []);
    for (polygon, offset) in lights {
        assert!((offset.length() - CAR_LIGHT_SURFACE_OFFSET).abs() < f32::EPSILON);
        assert!(offset.dot(polygon_center(polygon) - center) > 0.0);
    }
}

#[test]
fn ground_shadow_material_uses_the_stage_ground_palette() {
    use bevy::{color::ColorToComponents, mesh::VertexAttributeValues, prelude::Color};
    let track = nfm_sim::race::Track {
        ground: [100, 200, 80],
        scenery: nfm_sim::race::StageScenery {
            color_snap: [0; 3],
            ..Default::default()
        },
        ..Default::default()
    };
    let shadow_color = stage_ground_shadow_color(&track);
    assert_eq!(shadow_color, [92, 185, 74]);

    let model =
        nfm_sim::model::Model::parse_object(include_str!("../../../../assets/models/tree6.rad"))
            .unwrap();
    let mesh = super::model_mesh::stage_polygon_mesh_selected(
        model.polygons(),
        None,
        shadow_color,
        None,
        is_stage_ground_polygon,
    );
    let Some(VertexAttributeValues::Float32x4(colors)) =
        mesh.attribute(bevy::prelude::Mesh::ATTRIBUTE_COLOR)
    else {
        panic!("tree mesh needs vertex colors");
    };
    assert_eq!(
        colors.last().copied(),
        Some(Color::srgb_u8(92, 185, 74).to_linear().to_f32_array())
    );
}

#[test]
fn every_authored_car_polygon_belongs_to_exactly_one_surface() {
    let model = nfm_sim::model::Model::parse_car(include_str!(
        "../../../../assets/models/2000tornados.rad"
    ))
    .unwrap();
    for polygon in model.polygons().iter() {
        assert_eq!(
            ModelSurface::ALL
                .into_iter()
                .filter(|surface| surface.includes(polygon))
                .count(),
            1
        );
    }
    for surface in ModelSurface::ALL {
        assert!(
            model
                .polygons()
                .iter()
                .any(|polygon| surface.includes(polygon))
        );
    }
}

#[test]
fn authored_rim_color_uses_a_metallic_presentation_material() {
    use bevy::prelude::Color;
    let material = rim_material([140, 120, 100]);
    assert_eq!(material.base_color, Color::srgb_u8(140, 120, 100));
    assert!(material.metallic > 0.5);
    assert!(material.perceptual_roughness < 0.5);
}

#[test]
fn wheel_rotation_steers_only_declared_wheels_and_rolls_around_the_axle() {
    use bevy::prelude::*;
    let axle = Vec3::Y;
    let tread_marker = Vec3::Z;
    let straight = wheel_rotation(0.0, 0.0, true);
    let steered = wheel_rotation(30.0, 0.0, true);
    let fixed = wheel_rotation(30.0, 0.0, false);
    let rolled = wheel_rotation(0.0, 1.0, true);
    assert!((steered * axle).distance(straight * axle) > 0.1);
    assert!((fixed * axle).distance(straight * axle) < f32::EPSILON);
    assert!((rolled * tread_marker).distance(straight * tread_marker) > 0.1);
}

#[test]
fn player_paint_changes_only_semantic_paint_channels() {
    use nfm_sim::model::{PaintChannel, Polygon};
    let paint = Some(CarPaint {
        primary: Some([1, 2, 3]),
        secondary: Some([4, 5, 6]),
    });
    let polygon = |channel| Polygon {
        vertices: vec![[0; 3]; 3],
        color: [10, 20, 30],
        material: nfm_sim::model::PolygonMaterial::Opaque,
        paint: channel,
        light: nfm_sim::model::LightChannel::None,
        surface: nfm_sim::model::SurfaceSemantics::default(),
    };
    assert_eq!(
        painted_color(&polygon(PaintChannel::Primary), paint),
        [1, 2, 3]
    );
    assert_eq!(
        painted_color(&polygon(PaintChannel::Secondary), paint),
        [4, 5, 6]
    );
    assert_eq!(
        painted_color(&polygon(PaintChannel::Fixed), paint),
        [10, 20, 30]
    );
    let partial = Some(CarPaint {
        primary: Some([90, 80, 70]),
        secondary: None,
    });
    assert_eq!(
        painted_color(&polygon(PaintChannel::Primary), partial),
        [90, 80, 70]
    );
    assert_eq!(
        painted_color(&polygon(PaintChannel::Secondary), partial),
        [10, 20, 30]
    );
    for channel in [
        PaintChannel::Primary,
        PaintChannel::Secondary,
        PaintChannel::Fixed,
    ] {
        assert_eq!(
            painted_color(&polygon(channel), Some(CarPaint::default())),
            [10, 20, 30]
        );
    }
}

#[test]
fn later_overlapping_road_polygons_are_lifted_without_lifting_neighbors() {
    use bevy::mesh::VertexAttributeValues;
    use bevy::prelude::Mesh;
    use nfm_sim::model::{PaintChannel, Polygon};
    let polygon = |vertices| Polygon {
        vertices,
        color: [100; 3],
        material: nfm_sim::model::PolygonMaterial::Opaque,
        paint: PaintChannel::Fixed,
        light: nfm_sim::model::LightChannel::None,
        surface: nfm_sim::model::SurfaceSemantics::default(),
    };
    let road = polygon(vec![[0, 0, 0], [10, 0, 0], [10, 0, 10], [0, 0, 10]]);
    let neighbor = polygon(vec![[10, 0, 0], [20, 0, 0], [20, 0, 10], [10, 0, 10]]);
    let marking = polygon(vec![[2, 0, 2], [8, 0, 2], [8, 0, 8], [2, 0, 8]]);
    assert!(!coplanar_overlaps(&road, &neighbor));
    assert!(coplanar_overlaps(&road, &marking));

    let mesh = track_mesh(&[road, neighbor, marking]);
    let Some(VertexAttributeValues::Float32x3(positions)) =
        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
    else {
        panic!("track mesh needs positions");
    };
    assert!(
        positions[..12]
            .iter()
            .all(|position| position[1].abs() < f32::EPSILON)
    );
    assert!(
        positions[12..]
            .iter()
            .all(|position| (position[1] - COPLANAR_LAYER_HEIGHT).abs() < f32::EPSILON)
    );
}

#[test]
fn original_start_road_contains_bounded_coplanar_overlay_layers() {
    let model =
        nfm_sim::model::Model::parse_object(include_str!("../../../../assets/models/sroad.rad"))
            .unwrap();
    let highest = coplanar_layers(model.polygons())
        .into_iter()
        .max()
        .unwrap_or(0);
    assert!(highest > 0, "start-grid markings need an overlay layer");
    assert!(highest <= 4, "unexpected coplanar layer count: {highest}");
}

#[test]
fn road_artwork_does_not_share_depth_across_materials() {
    use bevy::prelude::Quat;
    for stage in ["1", "2", "3", "16", "26"] {
        let track = nfm_content::Catalog::embedded().stage(stage).unwrap();
        let layers = stage_ground_layers(&track);
        let mut footprints = Vec::new();
        for (object_index, object) in track.objects.iter().enumerate() {
            for (polygon_index, polygon) in object.model.polygons().iter().enumerate() {
                let horizontal_light = polygon.light != nfm_sim::model::LightChannel::None
                    && polygon
                        .vertices
                        .iter()
                        .all(|v| v[1] == polygon.vertices[0][1]);
                if !is_stage_ground_polygon(polygon) && !horizontal_light {
                    continue;
                }
                let footprint = stage_polygon_footprint(
                    polygon,
                    world_position(object.position),
                    Quat::from_rotation_y((object.yaw as f32).to_radians()),
                    0,
                );
                let layer = layers[object_index][polygon_index];
                footprints.push((object_index, polygon_index, footprint, layer));
            }
        }
        let mut conflicts = 0;
        for (index, (object_a, polygon_a, a, rendered_a)) in footprints.iter().enumerate() {
            for (object_b, polygon_b, b, rendered_b) in &footprints[..index] {
                if rendered_a == rendered_b && ground_footprints_overlap(a, b) {
                    conflicts += 1;
                    if conflicts <= 5 {
                        println!(
                            "GROUND_CONFLICT stage={stage} a={object_a}/{polygon_a} b={object_b}/{polygon_b} source_heights={}/{} rendered={rendered_a}/{rendered_b}",
                            a.elevation, b.elevation
                        );
                    }
                }
            }
        }
        println!(
            "GROUND_SUMMARY stage={stage} polygons={} conflicts={conflicts}",
            footprints.len()
        );
        assert_eq!(
            conflicts, 0,
            "stage {stage} has road artwork sharing its support's depth"
        );
    }
}

#[test]
fn checkpoint_finish_is_separate_while_its_ground_uses_the_shared_path() {
    let model = nfm_sim::model::Model::parse_object(include_str!(
        "../../../../assets/models/checkpoint.rad"
    ))
    .unwrap();
    assert!(model.polygons().iter().any(is_finish_overlay));
    assert!(model.polygons().iter().any(is_stage_ground_polygon));
    assert!(
        model
            .polygons()
            .iter()
            .any(|polygon| !is_finish_overlay(polygon))
    );
}

#[test]
fn paved_and_dirt_checkpoint_ground_polygons_use_the_shared_ground_path() {
    let paved = nfm_sim::model::Model::parse_object(include_str!(
        "../../../../assets/models/checkpoint.rad"
    ))
    .unwrap();
    let dirt = nfm_sim::model::Model::parse_object(include_str!(
        "../../../../assets/models/offcheckpoint.rad"
    ))
    .unwrap();
    let air = nfm_sim::model::Model::parse_object(include_str!(
        "../../../../assets/models/aircheckpoint.rad"
    ))
    .unwrap();

    assert!(paved.polygons().iter().any(is_stage_ground_polygon));
    assert!(dirt.polygons().iter().any(is_stage_ground_polygon));
    assert!(!air.polygons().iter().any(is_stage_ground_polygon));
}

#[test]
fn stage_26_colocated_road_does_not_gain_checkpoint_semantics() {
    let track = nfm_content::Catalog::embedded().stage("26").unwrap();
    let checkpoint_position = [-46_550, 250, 54_950];
    let colocated = track
        .objects
        .iter()
        .enumerate()
        .filter(|(_, object)| object.position == checkpoint_position)
        .collect::<Vec<_>>();
    assert_eq!(colocated.len(), 2, "stage fixture changed");
    assert_eq!(
        colocated
            .iter()
            .filter(|(_, object)| placed_checkpoint_index(&track, object).is_some())
            .count(),
        1,
        "only the actual checkpoint model may own checkpoint overlays"
    );
    let &(_, road) = colocated
        .iter()
        .find(|(_, object)| !is_checkpoint_model(object.model.polygons()))
        .expect("stage 26 colocated road");
    assert!(
        road.model.polygons().iter().any(|polygon| {
            polygon.surface.legacy_shading == 150
                && polygon.vertices.iter().all(|vertex| vertex[1] == 0)
        }),
        "the road shares the decal's legacy shading and geometry metadata"
    );
    assert_eq!(placed_checkpoint_index(&track, road), None);
    let layers = stage_ground_layers(&track);
    let mut checked = 0;
    for (checkpoint_index, checkpoint) in track.objects.iter().enumerate() {
        if placed_checkpoint_index(&track, checkpoint).is_none() {
            continue;
        }
        for (checkpoint_polygon_index, checkpoint_ground) in
            checkpoint.model.polygons().iter().enumerate()
        {
            if !is_stage_ground_polygon(checkpoint_ground) {
                continue;
            }
            checked += 1;
            let checkpoint_footprint = stage_polygon_footprint(
                checkpoint_ground,
                world_position(checkpoint.position),
                bevy::prelude::Quat::from_rotation_y((checkpoint.yaw as f32).to_radians()),
                0,
            );
            let mut highest_overlapping_ground = None::<u16>;
            for (object_index, object) in track.objects.iter().enumerate() {
                if object_index == checkpoint_index {
                    continue;
                }
                for (polygon_index, polygon) in object.model.polygons().iter().enumerate() {
                    if !is_stage_ground_polygon(polygon) {
                        continue;
                    }
                    let footprint = stage_polygon_footprint(
                        polygon,
                        world_position(object.position),
                        bevy::prelude::Quat::from_rotation_y((object.yaw as f32).to_radians()),
                        0,
                    );
                    if ground_footprints_overlap(&checkpoint_footprint, &footprint) {
                        let layer = layers[object_index][polygon_index];
                        highest_overlapping_ground = Some(
                            highest_overlapping_ground
                                .map_or(layer, |previous| previous.max(layer)),
                        );
                    }
                }
            }
            let checkpoint_offset = layers[checkpoint_index][checkpoint_polygon_index];
            assert!(
                highest_overlapping_ground.is_none_or(|layer| checkpoint_offset > layer),
                "checkpoint {checkpoint_index} ground layer ({checkpoint_offset}) must sort above overlapping stage layers ({highest_overlapping_ground:?})"
            );
        }
    }
    assert!(
        checked > 1,
        "multiple stage 26 checkpoint bars must be checked"
    );
}

#[test]
fn checkpoint_pillar_art_is_separated_toward_its_authored_exterior() {
    use bevy::mesh::VertexAttributeValues;
    let model = nfm_sim::model::Model::parse_object(include_str!(
        "../../../../assets/models/checkpoint.rad"
    ))
    .unwrap();
    let offsets = coplanar_offsets(model.polygons());
    for (index, polygon) in model.polygons().iter().enumerate() {
        if super::model_mesh::is_checkpoint_art(polygon) {
            assert!(
                !super::triangulate_polygon(polygon).is_empty(),
                "checkpoint art polygon {index} was not triangulated"
            );
        }
    }
    let stripe_offsets = model
        .polygons()
        .iter()
        .zip(offsets)
        .filter(|(polygon, _)| polygon.surface.legacy_shading == -12)
        .map(|(_, offset)| offset)
        .collect::<Vec<_>>();
    assert_ne!(stripe_offsets, []);
    assert!(stripe_offsets.iter().all(|offset| offset.z >= 0.0));
    assert!(stripe_offsets.iter().any(|offset| offset.z > 0.0));

    let material = checkpoint_art_material();
    assert_eq!(
        material.cull_mode,
        Some(bevy::render::render_resource::Face::Back)
    );
    assert!(!material.double_sided);
    let mesh = checkpoint_art_mesh(model.polygons(), [0; 3]);
    let Some(VertexAttributeValues::Float32x3(normals)) =
        mesh.attribute(bevy::prelude::Mesh::ATTRIBUTE_NORMAL)
    else {
        panic!("checkpoint art needs normals");
    };
    let expected_vertices = model
        .polygons()
        .iter()
        .filter(|polygon| super::model_mesh::is_checkpoint_art(polygon))
        .map(|polygon| super::triangulate_polygon(polygon).len() * 3)
        .sum::<usize>();
    assert_eq!(normals.len(), expected_vertices);
    assert!(normals.iter().all(|normal| normal[2] > 0.0));
}

#[test]
fn synthetic_ground_sorts_behind_coplanar_road_markings() {
    assert!(ground_material([185, 210, 205]).depth_bias < 0.0);
}

#[test]
fn stage_texture_builds_deterministic_ground_bake() {
    use bevy::mesh::VertexAttributeValues;
    use bevy::prelude::Mesh;
    let track = nfm_sim::race::Track {
        ground: [185, 210, 205],
        scenery: nfm_sim::race::StageScenery {
            texture: [41, 119, 204],
            texture_blend: 20,
            color_snap: [-5, -5, 20],
            mountain_seed: 99_406,
            ..Default::default()
        },
        ..nfm_sim::race::Track::default()
    };
    let first = scenery_ground(&track, false);
    let second = scenery_ground(&track, false);
    assert_eq!(first.image.data, second.image.data);
    let data = first.image.data.as_ref().expect("ground texture bytes");
    assert!(
        data.as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[..3] == [176, 200, 246])
    );
    assert!(
        data.as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[..3] != [176, 200, 246])
    );
    let Some(VertexAttributeValues::Float32x3(positions)) =
        first.mesh.attribute(Mesh::ATTRIBUTE_POSITION)
    else {
        panic!("ground needs positions");
    };
    for triangle in positions.as_chunks::<3>().0 {
        let [a, b, c] = triangle.map(bevy::prelude::Vec3::from_array);
        assert!((a.y + 0.05).abs() < 1e-6);
        assert!((b - a).cross(c - a).y > 0.0, "ground triangles face upward");
    }
}

#[test]
fn viewport_resolution_and_aspect_preserve_vertical_gameplay_framing() {
    use bevy::{camera::CameraProjection, prelude::*};
    let mut projection = PerspectiveProjection {
        fov: super::camera::vertical_fov(1.0),
        ..default()
    };
    let point = Vec3::new(1.0, 1.0, -10.0);
    projection.update(1280.0, 720.0);
    let reference = projection.get_clip_from_view().project_point3(point);
    for (width, height) in [(2560.0, 1440.0), (960.0, 720.0), (1680.0, 720.0)] {
        projection.update(width, height);
        let actual = projection.get_clip_from_view().project_point3(point);
        assert!((actual.y - reference.y).abs() < 1e-6);
        let expected_x = reference.x * (1280.0 / 720.0) / (width / height);
        assert!((actual.x - expected_x).abs() < 1e-6);
    }
}
#[test]
fn system_scaling_preserves_default_framing_and_scales_projected_size() {
    let base = super::camera::vertical_fov(1.0);
    assert!((base.to_degrees() - 75.0).abs() < 1e-5);
    for scale in [1.0_f32, 1.25, 1.5, 2.0, 3.0] {
        let fov = super::camera::vertical_fov(scale);
        assert!(((base / 2.0).tan() / (fov / 2.0).tan() - scale.sqrt()).abs() < 1e-6);
    }
}

#[test]
fn damage_colors_are_local_and_repairs_restore_the_authored_palette() {
    use bevy::{
        mesh::VertexAttributeValues,
        prelude::{Mesh, default},
    };
    use nfm_sim::model::{Polygon, PolygonMaterial};
    let face = |x, color| Polygon {
        vertices: vec![[x, 0, 0], [x + 20, 0, 0], [x, 20, 0]],
        color,
        material: PolygonMaterial::Opaque,
        paint: default(),
        light: default(),
        surface: default(),
    };
    let original = vec![
        face(0, [255, 0, 0]),
        face(30, [0, 0, 255]),
        face(60, [100; 3]),
    ];
    let mut deformed = original.clone();
    deformed[0].vertices[0][2] += 100;
    deformed[2].vertices[0][2] += 100;
    let colors = |mesh: Mesh| match mesh.attribute(Mesh::ATTRIBUTE_COLOR).unwrap() {
        VertexAttributeValues::Float32x4(values) => values.clone(),
        _ => panic!("expected vertex colors"),
    };
    let pristine = colors(car_mesh(&original, None, ModelSurface::Opaque, &[]));
    let wear = [nfm_sim::legacy_physics::FaceWear {
        accumulated: 100,
        displayed: 80,
    }];
    let damaged = colors(car_mesh(&deformed, None, ModelSurface::Opaque, &wear));
    assert_ne!(
        damaged[..3],
        pristine[..3],
        "only the hit colored face should weather"
    );
    assert_eq!(
        damaged[3..],
        pristine[3..],
        "unhit paint and uncolored metal keep their palette"
    );
    assert_eq!(
        colors(car_mesh(&original, None, ModelSurface::Opaque, &[])),
        pristine
    );
}

#[test]
#[ignore = "measure CPU car-mesh construction done while installing a race scene"]
fn report_race_car_mesh_construction_cost() {
    use std::time::Instant;
    let sources = [
        include_str!("../../../../assets/models/2000tornados.rad"),
        include_str!("../../../../assets/models/formula7.rad"),
        include_str!("../../../../assets/models/lescrab.rad"),
        include_str!("../../../../assets/models/nimi.rad"),
        include_str!("../../../../assets/models/leadoxide.rad"),
        include_str!("../../../../assets/models/audir8.rad"),
        include_str!("../../../../assets/models/king.rad"),
    ];
    let models: Vec<_> = sources
        .into_iter()
        .map(|source| nfm_sim::model::Model::parse_car(source).unwrap())
        .collect();
    let start = Instant::now();
    let mut meshes = 0;
    for model in &models {
        for surface in ModelSurface::ALL {
            if has_surface(model.polygons(), surface) {
                std::hint::black_box(car_mesh(model.polygons(), None, surface, &[]));
                meshes += 1;
            }
        }
    }
    println!(
        "RACE_CAR_MESHES cars={} meshes={meshes} elapsed_ms={:.3}",
        models.len(),
        start.elapsed().as_secs_f64() * 1000.0
    );
}
