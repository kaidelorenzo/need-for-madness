//! Real GPU material compilation and color/depth visibility readback.
use super::*;
use bevy::{
    asset::RenderAssetUsages,
    camera::{Hdr, RenderTarget, ScalingMode},
    core_pipeline::tonemapping::Tonemapping,
    mesh::PrimitiveTopology,
};

fn triangle(positions: [[f32; 3]; 3], color: [f32; 4]) -> Mesh {
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions.to_vec())
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; 3])
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![color; 3])
}
#[derive(Clone, Copy, Debug)]
struct View {
    hdr: bool,
    msaa: Msaa,
    orthographic: bool,
    eye: Vec3,
}
#[expect(
    clippy::too_many_lines,
    reason = "One renderer fixture shares camera, background, relief and actor construction"
)]
fn fixture(view: View, reference: bool, actors: bool) -> Image {
    let mut app = crate::presentation::render_test_support::app(|app| {
        app.add_plugins(MaterialPlugin::<super::super::StageMaterial>::default());
        install(app);
    });
    app.insert_resource(ClearColor(Color::BLACK));
    app.add_systems(Update, |mut materials: ResMut<Assets<ReliefMaterial>>| {
        for (_, material) in materials.iter_mut() {
            material.base.unlit = true;
        }
    });
    let target = app
        .world_mut()
        .resource_mut::<Assets<Image>>()
        .add(Image::new_target_texture(
            128,
            128,
            bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
            None,
        ));
    let mut camera = app.world_mut().spawn((
        Camera3d::default(),
        view.msaa,
        RenderTarget::Image(target.clone().into()),
        Tonemapping::None,
        Transform::from_translation(view.eye).looking_at(Vec3::new(0.0, 1.0, 0.0), Vec3::Y),
    ));
    if view.hdr {
        camera.insert(Hdr);
    }
    if view.orthographic {
        camera.insert(Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::FixedVertical {
                viewport_height: 6.0,
            },
            ..OrthographicProjection::default_3d()
        }));
    }
    let camera = camera.id();
    let overview = app.world_mut().spawn(Visibility::Inherited).id();
    let surfaces = [
        triangle(
            [[-4.0, 0.0, 1.0], [4.0, 0.0, 3.0], [0.0, 4.0, 2.0]],
            [0.0, 1.0, 0.0, 1.0],
        ),
        triangle(
            [[-4.0, 0.0, 3.0], [4.0, 0.0, 1.0], [0.0, 4.0, 2.0]],
            [1.0, 0.5, 0.0, 1.0],
        ),
    ];
    let mut builder = Builder::default();
    for mesh in surfaces {
        if reference {
            let handle = app.world_mut().resource_mut::<Assets<Mesh>>().add(mesh);
            let material = app
                .world_mut()
                .resource_mut::<Assets<StandardMaterial>>()
                .add(StandardMaterial {
                    unlit: true,
                    cull_mode: None,
                    ..default()
                });
            app.world_mut().spawn((
                Mesh3d(handle),
                MeshMaterial3d(material),
                Transform::default(),
            ));
        } else {
            builder.push(&mesh, Transform::default(), 1, false);
        }
    }
    let mut relief_entity = None;
    if !reference {
        relief_entity = Some(
            app.world_mut()
                .spawn((
                    Pending {
                        prepared: builder.finish(),
                        overview_root: overview,
                    },
                    Transform::default(),
                    Visibility::default(),
                ))
                .id(),
        );
    }
    let ground = app
        .world_mut()
        .resource_mut::<Assets<Mesh>>()
        .add(Plane3d::default().mesh().size(40.0, 40.0));
    let gray = app
        .world_mut()
        .resource_mut::<Assets<super::super::StageMaterial>>()
        .add(super::super::StageMaterial {
            base: StandardMaterial {
                base_color: Color::srgb(0.12, 0.12, 0.12),
                unlit: true,
                alpha_mode: AlphaMode::Blend,
                ..default()
            },
            extension: super::super::road_material::RoadDepth { early: true },
        });
    app.world_mut().spawn((
        Mesh3d(ground),
        MeshMaterial3d(gray),
        Transform::default(),
        StageOrder::Ground(0),
    ));
    // Early background geometry must remain behind raised silhouettes, including
    // pixels above the ground horizon (where a support-plane depth is undefined).
    let backdrop = app
        .world_mut()
        .resource_mut::<Assets<Mesh>>()
        .add(Cuboid::new(30.0, 30.0, 0.1));
    let backdrop_material = app
        .world_mut()
        .resource_mut::<Assets<super::super::StageMaterial>>()
        .add(super::super::StageMaterial {
            base: StandardMaterial {
                base_color: Color::srgb(0.2, 0.0, 0.2),
                unlit: true,
                alpha_mode: AlphaMode::Blend,
                ..default()
            },
            extension: super::super::road_material::RoadDepth { early: true },
        });
    app.world_mut().spawn((
        Mesh3d(backdrop),
        MeshMaterial3d(backdrop_material),
        Transform::from_xyz(0.0, 5.0, -6.0),
        StageOrder::Ground(0),
    ));
    if actors {
        // An original car mesh lies behind both high decorative surfaces.
        let model = nfm_sim::car::CarDefinition::tornado();
        let mesh = crate::presentation::car_mesh(
            model.model().polygons(),
            None,
            crate::presentation::ModelSurface::Opaque,
            &[],
        );
        let handle = app.world_mut().resource_mut::<Assets<Mesh>>().add(mesh);
        let red = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial {
                base_color: Color::srgb(1.0, 0.0, 0.0),
                unlit: true,
                ..default()
            });
        app.world_mut().spawn((
            Mesh3d(handle),
            MeshMaterial3d(red),
            Transform::from_xyz(-0.6, 0.44, 0.0),
        ));
        let cube = app
            .world_mut()
            .resource_mut::<Assets<Mesh>>()
            .add(Cuboid::new(0.65, 2.5, 0.5));
        let blue = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial {
                base_color: Color::srgb(0.0, 0.0, 1.0),
                unlit: true,
                ..default()
            });
        app.world_mut().spawn((
            Mesh3d(cube),
            MeshMaterial3d(blue),
            Transform::from_xyz(0.0, 1.0, 4.0),
        ));
    }
    let first = crate::presentation::render_test_support::capture(&mut app, target.clone());
    if actors && matches!(view.msaa, Msaa::Off) {
        // Exercise cached queues and mesh updates across motion and hide/reshow,
        // rather than capturing only a stationary freshly spawned scene.
        let pose = *app.world().get::<Transform>(camera).unwrap();
        *app.world_mut().get_mut::<Transform>(camera).unwrap() =
            Transform::from_xyz(4.0, 2.0, -8.0).looking_at(Vec3::Y, Vec3::Y);
        let moved = crate::presentation::render_test_support::capture(&mut app, target.clone());
        assert!(
            first.data != moved.data,
            "camera movement changes the rendered view"
        );
        *app.world_mut().get_mut::<Transform>(camera).unwrap() = pose;
        let entity = relief_entity.unwrap();
        *app.world_mut().get_mut::<Visibility>(entity).unwrap() = Visibility::Hidden;
        let hidden = crate::presentation::render_test_support::capture(&mut app, target.clone())
            .try_into_dynamic()
            .unwrap()
            .into_rgba8();
        assert!(
            !hidden.pixels().any(|p| p[1] > 150 && p[0] < 50),
            "hidden relief leaves no cached draw"
        );
        *app.world_mut().get_mut::<Visibility>(entity).unwrap() = Visibility::Inherited;
        let restored = crate::presentation::render_test_support::capture(&mut app, target);
        assert!(
            first.data == restored.data,
            "camera return and visible cached queues restore the same picture"
        );
        return restored;
    }
    first
}
fn views() -> [View; 4] {
    [
        View {
            hdr: false,
            msaa: Msaa::Off,
            orthographic: false,
            eye: Vec3::new(0.0, 2.0, 8.0),
        },
        View {
            hdr: true,
            msaa: Msaa::Sample4,
            orthographic: false,
            eye: Vec3::new(0.0, 2.0, 8.0),
        },
        View {
            hdr: false,
            msaa: Msaa::Sample4,
            orthographic: false,
            eye: Vec3::new(0.0, 0.15, 8.0),
        },
        View {
            hdr: true,
            msaa: Msaa::Sample4,
            orthographic: true,
            eye: Vec3::new(0.0, 3.0, 8.0),
        },
    ]
}
#[test]
#[ignore = "requires a graphics adapter; software Vulkan is supported"]
fn full_height_relief_keeps_a_real_car_visible_and_a_solid_wall_in_front() {
    for view in views() {
        let image = fixture(view, false, true)
            .try_into_dynamic()
            .unwrap()
            .into_rgba8();
        if let Ok(directory) = std::env::var("NFM_RELIEF_CAPTURE_DIR") {
            let path = std::path::Path::new(&directory);
            std::fs::create_dir_all(path).unwrap();
            image
                .save(path.join(format!(
                    "relief-{}-{}-{}.png",
                    view.hdr, view.orthographic, view.eye.y
                )))
                .unwrap();
        }
        let mut red = 0;
        let mut green = 0;
        let mut blue = 0;
        for p in image.pixels() {
            red += usize::from(p[0] > 100 && p[1] < 45 && p[2] < 45);
            green += usize::from(p[1] > 150 && p[0] < 50);
            blue += usize::from(p[2] > 150 && p[0] < 50 && p[1] < 50);
        }
        assert!(
            red > 20,
            "car behind relief remains visible: {view:?} red={red}"
        );
        assert!(
            green > 50,
            "source-height relief is present: {view:?} green={green}"
        );
        assert!(
            blue > 20,
            "solid wall remains visible: {view:?} blue={blue}"
        );
        let center = image.get_pixel(64, 64).0;
        assert!(
            center[2] > 150 && center[0] < 50 && center[1] < 50,
            "wall occludes the car and art at screen center: {view:?} color={center:?}"
        );
    }
}
#[test]
#[ignore = "requires a graphics adapter; software Vulkan is supported"]
fn intersecting_relief_matches_ordinary_depth_visibility_without_flicker_holes() {
    for view in views() {
        let reference = fixture(view, true, false)
            .try_into_dynamic()
            .unwrap()
            .into_rgba8();
        let relief = fixture(view, false, false)
            .try_into_dynamic()
            .unwrap()
            .into_rgba8();
        let mut checked = 0;
        let mut differences = 0;
        for (a, b) in reference.pixels().zip(relief.pixels()) {
            // Skip AA boundaries; compare opaque interiors of both differently
            // colored crossing faces, including their intersection and silhouette.
            let green = a[1] > 220 && a[0] < 15 && a[2] < 15;
            let orange = a[0] > 220 && a[1] > 150 && a[2] < 15;
            if !green && !orange {
                continue;
            }
            checked += 1;
            differences += usize::from((0..3).any(|c| a[c].abs_diff(b[c]) > 12));
        }
        assert!(
            checked > 500,
            "reference covers real relief pixels: {view:?} checked={checked}"
        );
        assert!(
            differences * 100 <= checked,
            "relief matches true geometry away from coverage edges: {view:?} differences={differences}/{checked}"
        );
    }
}

#[test]
#[ignore = "requires a graphics adapter; software Vulkan is supported"]
fn multisampled_transparency_keeps_blend_order_and_opaque_depth() {
    use crate::presentation::render_test_support::{app, capture};

    let mut app = app(install);
    app.insert_resource(ClearColor(Color::BLACK));
    let world = app.world_mut();
    let target = world
        .resource_mut::<Assets<Image>>()
        .add(Image::new_target_texture(
            32,
            32,
            bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
            None,
        ));
    let camera = world
        .spawn((
            Camera3d::default(),
            RenderTarget::Image(target.clone().into()),
            Hdr,
            Msaa::Off,
            Tonemapping::None,
            Transform::from_xyz(0.0, 0.0, 5.0),
        ))
        .id();
    for (width, x, z, color, alpha_mode) in [
        (
            2.0,
            -1.0,
            2.0,
            Color::srgb(1.0, 0.0, 0.0),
            AlphaMode::Opaque,
        ),
        (
            8.0,
            0.0,
            1.0,
            Color::srgba(0.0, 0.0, 1.0, 0.5),
            AlphaMode::Blend,
        ),
        (
            8.0,
            0.0,
            0.0,
            Color::srgba(0.0, 1.0, 0.0, 0.5),
            AlphaMode::Blend,
        ),
    ] {
        let mesh = world
            .resource_mut::<Assets<Mesh>>()
            .add(Rectangle::new(width, 8.0));
        let material = world
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial {
                base_color: color,
                alpha_mode,
                unlit: true,
                ..default()
            });
        world.spawn((
            Mesh3d(mesh),
            MeshMaterial3d(material),
            Transform::from_xyz(x, 0.0, z),
        ));
    }
    let reference = capture(&mut app, target.clone())
        .try_into_dynamic()
        .unwrap()
        .into_rgba8();
    app.world_mut().entity_mut(camera).insert(Msaa::Sample4);
    let fused = capture(&mut app, target)
        .try_into_dynamic()
        .unwrap()
        .into_rgba8();
    let opaque = fused.get_pixel(8, 16).0;
    let blended = fused.get_pixel(23, 16).0;
    assert_eq!(
        opaque,
        [255, 0, 0, 255],
        "opaque depth occludes both layers"
    );
    assert!(
        blended[1] > 100 && blended[2].saturating_sub(blended[1]) > 20,
        "both layers blend in back-to-front order: {blended:?}"
    );
    for (x, actual) in [(8, opaque), (23, blended)] {
        let expected = reference.get_pixel(x, 16).0;
        assert!((0..3).all(|channel| expected[channel].abs_diff(actual[channel]) <= 1));
    }
}

#[test]
#[ignore = "requires a graphics adapter; software Vulkan is supported"]
fn integer_scene_scaling_preserves_native_ui_and_full_frame() {
    use crate::menu::settings::{Panel, Values};
    let mut app = crate::presentation::render_test_support::app(|app| {
        app.init_resource::<Panel>()
            .insert_resource(Values::new(default()));
        crate::display::resolution::install(app);
        crate::display::resolution::check_attachments(app);
        app.add_plugins(MaterialPlugin::<super::super::StageMaterial>::default());
        install(app);
    });
    app.insert_resource(ClearColor(Color::BLACK));
    let target = app
        .world_mut()
        .resource_mut::<Assets<Image>>()
        .add(Image::new_target_texture(
            120,
            96,
            bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
            None,
        ));
    let camera = app
        .world_mut()
        .spawn((
            Camera3d::default(),
            IsDefaultUiCamera,
            RenderTarget::Image(target.clone().into()),
            Transform::from_xyz(0., 0., 5.),
            crate::presentation::RaceCamera::default(),
            Tonemapping::None,
            bevy::core_pipeline::tonemapping::DebandDither::Disabled,
        ))
        .id();
    let mesh = app
        .world_mut()
        .resource_mut::<Assets<Mesh>>()
        .add(Rectangle::new(2.8, 2.2));
    let material = app
        .world_mut()
        .resource_mut::<Assets<StandardMaterial>>()
        .add(StandardMaterial {
            base_color: Color::srgb(1., 0., 0.),
            unlit: true,
            ..default()
        });
    app.world_mut().spawn((
        Mesh3d(mesh),
        MeshMaterial3d(material),
        Transform::from_rotation(Quat::from_rotation_z(0.42)),
    ));
    app.world_mut().spawn((
        Node {
            position_type: PositionType::Absolute,
            left: px(1),
            top: px(1),
            width: px(1),
            height: px(1),
            ..default()
        },
        BackgroundColor(Color::srgb(0., 1., 0.)),
        UiTargetCamera(camera),
    ));
    for (divisor, hdr, samples) in [
        (2, false, Msaa::Off),
        (3, true, Msaa::Sample4),
        (4, false, Msaa::Sample4),
        (1, true, Msaa::Off),
    ] {
        app.world_mut()
            .resource_mut::<Values>()
            .display
            .render_divisor = divisor;
        let mut view = app.world_mut().entity_mut(camera);
        view.insert(samples);
        if hdr {
            view.insert(Hdr);
        } else {
            view.remove::<Hdr>();
        }
        let image = crate::presentation::render_test_support::capture(&mut app, target.clone());
        check_scene_pixels(&image, divisor);
    }
}

fn check_scene_pixels(image: &Image, divisor: u32) {
    let pixel = |x, y| image.get_color_at(x, y).unwrap().to_srgba();
    assert!(
        pixel(1, 1).green > 0.9 && pixel(2, 1).green < 0.1,
        "native UI at divisor {divisor}"
    );
    assert!(
        pixel(60, 48).red > 0.9 && pixel(119, 95).red < 0.1,
        "framing at divisor {divisor}"
    );
    let mut fine_edges = 0;
    for y in 0..96 {
        for x in 0..120 {
            let red = pixel(x, y).red;
            assert!(
                (red - pixel(x - x % divisor, y - y % divisor).red).abs() < 0.01,
                "divisor {divisor} at {x},{y}"
            );
            if x % 2 == 1 && (red - pixel(x - 1, y).red).abs() > 0.1 {
                fine_edges += 1;
            }
        }
    }
    if divisor == 1 {
        assert!(fine_edges > 0, "native resolution restored");
    }
}
