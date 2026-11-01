//! Real rasterization regression: decorative relief must not bury a supported car.
use super::*;
use bevy::{camera::RenderTarget, core_pipeline::tonemapping::Tonemapping};

#[derive(Clone, Copy, Debug)]
enum Artwork {
    Absent,
    GeometricDepth,
    SupportDepth,
}

fn render(artwork: Artwork, wall: bool, hdr: bool, orthographic: bool) -> Image {
    let mut app = crate::presentation::render_test_support::app(install);
    app.insert_resource(ClearColor(Color::BLACK));
    let target = app
        .world_mut()
        .resource_mut::<Assets<Image>>()
        .add(Image::new_target_texture(
            192,
            192,
            bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
            None,
        ));
    let center = Vec3::new(-8.4, 0.0, 11.2);
    let projection = if orthographic {
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: bevy::camera::ScalingMode::FixedVertical {
                viewport_height: 4.5,
            },
            ..OrthographicProjection::default_3d()
        })
    } else {
        Projection::default()
    };
    let mut camera = app.world_mut().spawn((
        Camera3d::default(),
        Camera::default(),
        RenderTarget::Image(target.clone().into()),
        Tonemapping::None,
        Msaa::Off,
        projection,
        Transform::from_translation(center + Vec3::new(0.0, 4.0, 5.0)).looking_at(center, Vec3::Y),
    ));
    if hdr {
        camera.insert(bevy::camera::Hdr);
    }
    let solid = |app: &mut App, size: Vec3, at: Vec3, color: Color| {
        let mesh = app
            .world_mut()
            .resource_mut::<Assets<Mesh>>()
            .add(Cuboid::from_size(size));
        let material = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial {
                base_color: color,
                unlit: true,
                ..default()
            });
        app.world_mut().spawn((
            Mesh3d(mesh),
            MeshMaterial3d(material),
            Transform::from_translation(at),
        ));
    };
    // A low red body is physically clear of the flat support, but below the
    // original 70 cm artwork. Its color gives an exact, lighting-free mask.
    solid(
        &mut app,
        Vec3::new(1.2, 0.2, 1.2),
        center + Vec3::Y * 0.2,
        Color::srgb(1.0, 0.0, 0.0),
    );
    if wall {
        solid(
            &mut app,
            Vec3::new(0.3, 1.5, 0.2),
            center + Vec3::new(0.0, 0.75, 0.9),
            Color::srgb(0.0, 0.0, 1.0),
        );
    }
    spawn_artwork(&mut app, artwork);
    crate::presentation::render_test_support::capture(&mut app, target)
}

fn spawn_artwork(app: &mut App, artwork: Artwork) {
    if !matches!(artwork, Artwork::Absent) {
        let model =
            Model::parse_object(include_str!("../../../../../assets/models/bumproad.rad")).unwrap();
        let mesh = crate::presentation::stage_polygon_mesh_selected(
            model.polygons(),
            None,
            [0; 3],
            None,
            |_| true,
        );
        let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(mesh);
        let base = StandardMaterial {
            unlit: true,
            cull_mode: None,
            ..default()
        };
        match artwork {
            Artwork::GeometricDepth => {
                let material = app
                    .world_mut()
                    .resource_mut::<Assets<StandardMaterial>>()
                    .add(base);
                app.world_mut()
                    .spawn((Mesh3d(mesh), MeshMaterial3d(material)));
            }
            Artwork::SupportDepth => {
                let material = app
                    .world_mut()
                    .resource_mut::<Assets<GroundReliefMaterial>>()
                    .add(GroundReliefMaterial {
                        base,
                        extension: GroundRelief { plane: Vec4::Y },
                    });
                app.world_mut()
                    .spawn((Mesh3d(mesh), MeshMaterial3d(material)));
            }
            Artwork::Absent => unreachable!(),
        }
    }
}

fn car_mask(image: Image) -> Vec<bool> {
    image
        .try_into_dynamic()
        .unwrap()
        .to_rgb8()
        .pixels()
        .map(|pixel| pixel.0[0] > 200 && pixel.0[1] < 20 && pixel.0[2] < 20)
        .collect()
}

#[test]
#[ignore = "requires a graphics adapter; can use software Vulkan via VK_ICD_FILENAMES"]
fn relief_keeps_supported_bodies_visible_and_solid_walls_occluding_in_hdr_and_sdr() {
    for (hdr, orthographic) in [(false, false), (true, false), (false, true)] {
        let count = |mask: &[bool]| mask.iter().filter(|&&pixel| pixel).count();
        let unobstructed = car_mask(render(Artwork::Absent, false, hdr, orthographic));
        let reference = car_mask(render(Artwork::Absent, true, hdr, orthographic));
        let geometric = car_mask(render(Artwork::GeometricDepth, true, hdr, orthographic));
        let corrected = car_mask(render(Artwork::SupportDepth, true, hdr, orthographic));
        assert!(count(&reference) > 0);
        assert!(
            count(&reference) < count(&unobstructed),
            "the solid wall must obscure part of the body"
        );
        assert!(
            count(&geometric) < count(&reference),
            "the original raised artwork must reproduce the burial"
        );
        assert_eq!(
            corrected, reference,
            "support depth must restore exactly the body pixels permitted by solid geometry; hdr={hdr} ortho={orthographic}"
        );
    }
}
