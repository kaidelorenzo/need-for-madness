//! Real UI pipeline coverage: shader embedding, antialiasing and front/back shape.
use super::*;
use bevy::{camera::RenderTarget, render::render_resource::TextureFormat};

#[test]
#[ignore = "requires Vulkan or software Vulkan"]
fn perspective_arrow_distinguishes_front_back_and_side_without_an_extra_camera() {
    let mut app = crate::presentation::render_test_support::app(install);
    app.insert_resource(ClearColor(Color::srgb(0.15, 0.15, 0.15)));
    let target = app
        .world_mut()
        .resource_mut::<Assets<Image>>()
        .add(Image::new_target_texture(
            448,
            128,
            TextureFormat::Rgba8UnormSrgb,
            None,
        ));
    let camera = app
        .world_mut()
        .spawn((Camera2d, RenderTarget::Image(target.clone().into())))
        .id();
    for (column, angle) in [
        0.0_f32,
        std::f32::consts::PI,
        std::f32::consts::FRAC_PI_2,
        -std::f32::consts::FRAC_PI_2,
    ]
    .into_iter()
    .enumerate()
    {
        let color = if column == 1 {
            super::super::CAR_COLOR
        } else {
            super::super::ROUTE_COLOR
        };
        let material = app
            .world_mut()
            .resource_mut::<Assets<Material>>()
            .add(Material::new(color, angle));
        app.world_mut().spawn((
            UiTargetCamera(camera),
            Node {
                position_type: PositionType::Absolute,
                left: px(column as f32 * 112.0),
                top: px(32),
                width: px(112),
                height: px(64),
                ..default()
            },
            MaterialNode(material),
        ));
    }
    let image = crate::presentation::render_test_support::capture(&mut app, target);
    let pixels = image.try_into_dynamic().unwrap().into_rgba8();
    pixels
        .save(std::env::temp_dir().join("nfm-navigation-arrow.png"))
        .unwrap();
    for column in 0..4_u32 {
        let colored = (32..96)
            .flat_map(|y| (column * 112..(column + 1) * 112).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let p = pixels.get_pixel(x, y);
                p[0].max(p[2]) > 120 && p[1] > 70
            })
            .count();
        assert!(colored > 150, "visible arrow in column {column}: {colored}");
    }
    // The broad head must appear at the far end for an ahead target and
    // at the near end for a behind target, even when both share a shaft.
    let width = |column: u32, y| {
        (column * 112..(column + 1) * 112)
            .filter(|&x| {
                let p = pixels.get_pixel(x, y);
                p[0].max(p[2]) > 120 && p[1] > 70
            })
            .count()
    };
    assert!(width(0, 56) > width(1, 56), "ahead head appears at the top");
    assert!(
        width(1, 72) > width(0, 72),
        "behind head appears at the bottom"
    );
}
