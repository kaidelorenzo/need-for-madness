use super::*;
use bevy::{
    camera::{Hdr, RenderTarget},
    core_pipeline::tonemapping::Tonemapping,
};

fn pixel(mountain: bool, camera: Vec3, sample: Vec3, hdr: bool) -> [u8; 3] {
    let mut app = crate::presentation::render_test_support::app(install);
    let track = Track {
        sky: [207, 232, 255],
        ground: [185, 210, 205],
        atmosphere: nfm_sim::race::StageAtmosphere {
            fog: [198, 219, 224],
            fade_from: 5000,
            density: 3,
            ..default()
        },
        ..default()
    };
    app.insert_resource(ClearColor(Color::srgb_u8(207, 232, 255)));
    let image = app
        .world_mut()
        .resource_mut::<Assets<Image>>()
        .add(Image::new_target_texture(
            32,
            32,
            bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
            None,
        ));
    let mut view = app.world_mut().spawn((
        Camera3d::default(),
        Camera::default(),
        RenderTarget::Image(image.clone().into()),
        Tonemapping::None,
        bevy::core_pipeline::prepass::DepthPrepass,
        Transform::from_translation(camera),
    ));
    if hdr {
        view.insert(Hdr);
    }
    let mesh: Mesh = Rectangle::new(4.0, 4.0).into();
    let color = if mountain {
        Color::srgb_u8(90, 50, 0)
    } else {
        Color::srgb_u8(200, 100, 50)
    }
    .to_linear()
    .to_f32_array();
    let mesh = mesh
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![color; 4])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[sample.x, sample.z]; 4])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, vec![[sample.y, 0.0]; 4]);
    let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(mesh);
    let material = app
        .world_mut()
        .resource_mut::<Assets<BackdropMaterial>>()
        .add(BackdropMaterial {
            base: StandardMaterial {
                unlit: true,
                fog_enabled: false,
                cull_mode: None,
                ..default()
            },
            extension: if mountain {
                BackdropTint::mountains(&track)
            } else {
                BackdropTint::clouds(&track)
            },
        });
    app.world_mut().spawn((
        Mesh3d(mesh),
        MeshMaterial3d(material),
        Transform::from_translation(camera - Vec3::Z * 8.0),
    ));
    // A discarded foreground face must reveal this mesh, including when the
    // camera has a depth prepass. ClearColor alone would hide a depth bug.
    let background = app
        .world_mut()
        .resource_mut::<Assets<Mesh>>()
        .add(Rectangle::new(4.0, 4.0));
    let background_material = app
        .world_mut()
        .resource_mut::<Assets<StandardMaterial>>()
        .add(StandardMaterial {
            base_color: Color::srgb_u8(20, 40, 60),
            unlit: true,
            fog_enabled: false,
            ..default()
        });
    app.world_mut().spawn((
        Mesh3d(background),
        MeshMaterial3d(background_material),
        Transform::from_translation(camera - Vec3::Z * 10.0),
    ));
    crate::presentation::render_test_support::capture(&mut app, image)
        .try_into_dynamic()
        .unwrap()
        .to_rgb8()
        .get_pixel(16, 16)
        .0
}

#[test]
#[ignore = "requires a graphics adapter; can use software Vulkan via VK_ICD_FILENAMES"]
fn backdrop_shader_matches_java_color_fixtures_and_camera_visibility_in_hdr_and_sdr() {
    // Independently evaluated Medium.drawclouds/drawmountains color expressions.
    // These distances are in each source layer, not expanded world metres.
    for hdr in [false, true] {
        for (mountain, camera, sample, expected) in [
            (
                false,
                Vec3::new(0.0, 0.0, 8.0),
                Vec3::new(0.0, 0.0, -1992.0),
                [198, 127, 90],
            ),
            (
                false,
                Vec3::new(0.0, 0.0, 1008.0),
                Vec3::new(0.0, 0.0, -1992.0),
                [198, 148, 120],
            ),
            (
                false,
                Vec3::new(0.0, 0.0, 3008.0),
                Vec3::new(0.0, 0.0, -1992.0),
                [20, 40, 60],
            ),
            (
                true,
                Vec3::new(0.0, 0.0, 8.0),
                Vec3::new(5308.5, 0.0, 8.0),
                [195, 214, 224],
            ),
            (
                true,
                Vec3::new(0.0, 100.0, 8.0),
                Vec3::new(5308.5, 0.0, 8.0),
                [193, 212, 220],
            ),
            (
                true,
                Vec3::new(0.0, 500.0, 8.0),
                Vec3::new(5308.5, 0.0, 8.0),
                [20, 40, 60],
            ),
        ] {
            let actual = pixel(mountain, camera, sample, hdr);
            for c in 0..3 {
                assert!(
                    actual[c].abs_diff(expected[c]) <= 2,
                    "hdr={hdr} mountain={mountain} camera={camera:?}: {actual:?} != {expected:?}"
                );
            }
        }
    }
}

#[test]
fn sky_tint_tracks_presentation_sky_changes_without_mesh_edits() {
    let mut app = App::new();
    install(&mut app);
    let material = app
        .world_mut()
        .resource_mut::<Assets<BackdropMaterial>>()
        .add(BackdropMaterial {
            base: StandardMaterial::default(),
            extension: BackdropTint::mountains(&Track::default()),
        });
    for [r, g, b] in [[10, 20, 30], [80, 90, 100]] {
        app.insert_resource(ClearColor(Color::srgb_u8(r, g, b)));
        app.update();
        let sky = app
            .world()
            .resource::<Assets<BackdropMaterial>>()
            .get(&material)
            .unwrap()
            .extension
            .sky;
        assert!(
            (sky - Vec4::new(f32::from(r), f32::from(g), f32::from(b), 0.0))
                .abs()
                .max_element()
                < 0.001
        );
    }
}
