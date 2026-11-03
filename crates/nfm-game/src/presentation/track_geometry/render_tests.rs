//! Verify actual road-reflector meshes through the production display transform.
use super::*;
use bevy::camera::{Exposure, Hdr, RenderTarget, ScalingMode};
use bevy::core_pipeline::tonemapping::Tonemapping;

#[test]
#[ignore = "requires Vulkan or software Vulkan"]
fn tall_ramp_paint_renders_above_but_not_below_the_surface() {
    let mut app = crate::presentation::render_test_support::app(|app| {
        app.add_plugins(bevy::pbr::MaterialPlugin::<StageMaterial>::default());
    });
    app.insert_resource(ClearColor(Color::BLACK));
    let target = app
        .world_mut()
        .resource_mut::<Assets<Image>>()
        .add(Image::new_target_texture(
            256,
            256,
            bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
            None,
        ));
    let center = Vec3::new(0.0, 5.83, -5.6);
    let camera = app
        .world_mut()
        .spawn((
            Camera3d::default(),
            RenderTarget::Image(target.clone().into()),
            Projection::Orthographic(OrthographicProjection {
                scaling_mode: ScalingMode::FixedVertical {
                    viewport_height: 3.0,
                },
                ..OrthographicProjection::default_3d()
            }),
            Exposure::OVERCAST,
            Tonemapping::TonyMcMapface,
            Transform::from_translation(center + Vec3::Y * 10.0).looking_at(center, Vec3::Z),
        ))
        .id();
    let model = nfm_sim::model::Model::parse_object(include_str!(
        "../../../../../assets/models/uprise.rad"
    ))
    .unwrap();
    let layers = super::super::model_mesh::coplanar_layers(model.polygons());
    let mut meshes = Vec::new();
    let mut add = |mesh| {
        let i = meshes.len();
        meshes.push(mesh);
        i
    };
    let surfaces = prepare_layers(
        model.polygons(),
        &layers,
        [0; 3],
        is_top_road_art,
        &mut add,
        false,
        |_| false,
    );
    let mut materials = TrackMaterials::new(
        &mut app.world_mut().resource_mut::<Assets<StageMaterial>>(),
        false,
    );
    for surface in surfaces {
        let mesh = app
            .world_mut()
            .resource_mut::<Assets<Mesh>>()
            .add(meshes[surface.mesh].clone());
        let material = {
            let mut assets = app.world_mut().resource_mut::<Assets<StageMaterial>>();
            let slot = materials.layer_slot(
                surface.surface,
                surface.layer,
                surface.top_art,
                surface.early,
                &mut assets,
            );
            materials.handles[slot].clone()
        };
        app.world_mut()
            .spawn((Mesh3d(mesh), MeshMaterial3d(material)));
    }
    for above in [true, false] {
        *app.world_mut().get_mut::<Transform>(camera).unwrap() =
            Transform::from_translation(center + Vec3::Y * if above { 10.0 } else { -10.0 })
                .looking_at(center, Vec3::Z);
        let image = crate::presentation::render_test_support::capture(&mut app, target.clone())
            .try_into_dynamic()
            .unwrap()
            .to_rgb8();
        let pixel = image.get_pixel(128, 128).0;
        if above {
            assert!(pixel[0] > 100, "top-side paint missing: {pixel:?}");
        } else {
            assert!(
                pixel.into_iter().all(|channel| channel < 4),
                "paint visible underneath: {pixel:?}"
            );
        }
    }
}

#[test]
#[ignore = "requires a Vulkan-capable GPU or software Vulkan"]
fn night_road_reflectors_stay_bright_amber_in_hdr_and_sdr() {
    for hdr in [false, true] {
        let mut app = crate::presentation::render_test_support::app(|app| {
            app.add_plugins(bevy::pbr::MaterialPlugin::<StageMaterial>::default());
        });
        app.insert_resource(ClearColor(Color::BLACK));
        let target =
            app.world_mut()
                .resource_mut::<Assets<Image>>()
                .add(Image::new_target_texture(
                    256,
                    256,
                    bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
                    None,
                ));
        let mut camera = app.world_mut().spawn((
            Camera3d::default(),
            RenderTarget::Image(target.clone().into()),
            Projection::Orthographic(OrthographicProjection {
                scaling_mode: ScalingMode::FixedVertical {
                    viewport_height: 0.6,
                },
                ..OrthographicProjection::default_3d()
            }),
            Tonemapping::TonyMcMapface,
            Exposure::OVERCAST,
            Transform::from_xyz(-6.5, 3.0, 0.0).looking_at(Vec3::new(-6.5, 0.0, 0.0), Vec3::Z),
        ));
        if hdr {
            camera.insert(Hdr);
        }
        let mut track = Track::default();
        track.atmosphere.lights_on = true;
        track.objects.push(nfm_sim::stage::PlacedObject {
            model: std::sync::Arc::new(
                nfm_sim::model::Model::parse_object(include_str!(
                    "../../../../../assets/models/road.rad"
                ))
                .unwrap(),
            ),
            position: [0, 250, 0],
            yaw: 0,
            boundary: false,
        });
        let geometry = TrackGeometry::prepare(&track);
        let surface = geometry.objects[0]
            .ground
            .iter()
            .find(|surface| surface.surface == ModelSurface::FrontLight as usize)
            .unwrap();
        let mesh = app
            .world_mut()
            .resource_mut::<Assets<Mesh>>()
            .add(geometry.meshes[surface.mesh].clone());
        let material = app
            .world_mut()
            .resource_mut::<Assets<StageMaterial>>()
            .add(StageMaterial {
                base: track_light_material(true),
                ..default()
            });
        app.world_mut()
            .spawn((Mesh3d(mesh), MeshMaterial3d(material)));
        let image = crate::presentation::render_test_support::capture(&mut app, target)
            .try_into_dynamic()
            .unwrap()
            .to_rgb8();
        let [red, green, blue] = image.get_pixel(128, 128).0;
        println!("hdr={hdr} reflector=[{red},{green},{blue}]; Java authored=[206,140,19]");
        // Java writes the authored amber directly. Tone mapping need not match
        // every channel exactly, but must retain its brightness and amber hue.
        assert!(
            (195..=225).contains(&red),
            "dim or overexposed reflector: {red}"
        );
        assert!(
            (130..=165).contains(&green),
            "incorrect amber brightness: {green}"
        );
        assert!(
            blue < 75 && u16::from(red) > u16::from(green) + 35,
            "reflector washed out: {red},{green},{blue}"
        );
    }
}
