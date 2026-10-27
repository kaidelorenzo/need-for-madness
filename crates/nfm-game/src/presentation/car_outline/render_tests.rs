//! Real offscreen material compilation/readback; no window or input devices.
use super::*;
use crate::presentation::ModelSurface;
use bevy::{
    camera::{Hdr, RenderTarget},
    core_pipeline::tonemapping::Tonemapping,
    render::{
        RenderPlugin,
        settings::{Backends, WgpuSettings},
        view::screenshot::{Screenshot, ScreenshotCaptured},
    },
    window::ExitCondition,
};

#[derive(Resource, Default)]
struct Capture(Option<Image>);

fn render_app() -> App {
    static LOG: std::sync::Once = std::sync::Once::new();
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .build()
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                ..default()
            })
            .set(RenderPlugin {
                render_creation: WgpuSettings {
                    backends: Some(Backends::PRIMARY),
                    ..default()
                }
                .into(),
                ..default()
            })
            .disable::<bevy::winit::WinitPlugin>()
            .disable::<bevy::gilrs::GilrsPlugin>()
            .disable::<bevy::audio::AudioPlugin>()
            .disable::<bevy::log::LogPlugin>(),
    )
    .add_plugins(MaterialPlugin::<CarMaterial>::default());
    LOG.call_once(|| {
        app.add_plugins(bevy::log::LogPlugin::default());
    });
    install(&mut app);
    app.init_resource::<Capture>()
        .insert_resource(ClearColor(Color::srgb(0.2, 0.2, 0.2)));
    app.finish();
    app.cleanup();
    app
}

#[derive(Clone, Copy)]
enum Scene {
    Panel(ModelSurface),
    Car,
}

fn render(hdr: bool, scale: f32, scene: Scene) -> Image {
    let mut app = render_app();
    let target = app
        .world_mut()
        .resource_mut::<Assets<Image>>()
        .add(Image::new_target_texture(
            256,
            256,
            bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
            None,
        ));
    let mut camera = app.world_mut().spawn((
        Camera3d::default(),
        Camera::default(),
        RenderTarget::Image(target.clone().into()),
        match scene {
            Scene::Panel(_) => Tonemapping::None,
            Scene::Car => Tonemapping::TonyMcMapface,
        },
        match scene {
            Scene::Panel(_) => Transform::from_xyz(0.0, 0.0, 8.0),
            Scene::Car => Transform::from_xyz(5.0, 3.0, 7.0),
        }
        .looking_at(Vec3::ZERO, Vec3::Y),
    ));
    if hdr {
        camera.insert(Hdr);
    }
    match scene {
        Scene::Panel(surface) => panel(&mut app, scale, surface),
        Scene::Car => car(&mut app),
    }
    for frame in 0..1000 {
        app.update();
        if frame == 100 {
            app.world_mut()
                .spawn(Screenshot::image(target.clone()))
                .observe(
                    |event: On<ScreenshotCaptured>, mut capture: ResMut<Capture>| {
                        capture.0 = Some(event.image.clone());
                    },
                );
        }
        if let Some(image) = app.world_mut().resource_mut::<Capture>().0.take() {
            return image;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("offscreen outline screenshot was not captured");
}

fn panel(app: &mut App, scale: f32, surface: ModelSurface) {
    let polygon = nfm_sim::model::Polygon {
        vertices: vec![
            [-200, -200, 0],
            [200, -200, 0],
            [200, 200, 0],
            [-200, 200, 0],
        ],
        color: [255; 3],
        material: if surface == ModelSurface::Glass {
            nfm_sim::model::PolygonMaterial::Glass
        } else {
            default()
        },
        paint: default(),
        light: if surface == ModelSurface::FrontLight {
            nfm_sim::model::LightChannel::Front
        } else {
            default()
        },
        surface: default(),
    };
    let mesh = super::super::car_mesh(&[polygon], None, surface, 0.0);
    let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(mesh);
    let mut base = if surface == ModelSurface::Glass {
        super::super::glass_material()
    } else {
        super::super::car_material()
    };
    base.unlit = true;
    let material = app
        .world_mut()
        .resource_mut::<Assets<CarMaterial>>()
        .add(CarMaterial {
            base,
            extension: CarOutline {
                settings: Vec4::new(
                    CarOutline::default().settings.x,
                    scale,
                    f32::from(u8::from(surface == ModelSurface::FrontLight)),
                    0.0,
                ),
            },
        });
    app.world_mut()
        .spawn((Mesh3d(mesh), MeshMaterial3d(material)));
}

fn car(app: &mut App) {
    use bevy::ecs::system::RunSystemOnce;
    use nfm_sim::{
        definition::{CarPaint, RaceDefinition},
        race::Simulation,
        roster::PlayerCount,
    };
    let definition = RaceDefinition::practice(PlayerCount::new(1).unwrap());
    let snapshot = Simulation::from_definition(&definition).snapshot();
    app.init_resource::<super::super::CarRenderAssets>();
    app.world_mut()
        .run_system_once(
            move |mut commands: Commands,
                  mut meshes: ResMut<Assets<Mesh>>,
                  mut materials: ResMut<Assets<StandardMaterial>>,
                  mut cars: ResMut<Assets<CarMaterial>>,
                  mut assets: ResMut<super::super::CarRenderAssets>| {
                let entity = super::super::spawn_car(
                    &mut commands,
                    &mut meshes,
                    (&mut materials, &mut cars),
                    &snapshot.cars[0],
                    &definition.cars()[0],
                    CarPaint::default(),
                    &mut assets,
                );
                commands.entity(entity).insert(Transform::default());
                commands.spawn((
                    DirectionalLight {
                        illuminance: 12000.0,
                        shadow_maps_enabled: false,
                        ..default()
                    },
                    Transform::from_xyz(4.0, 8.0, 5.0).looking_at(Vec3::ZERO, Vec3::Y),
                ));
            },
        )
        .unwrap();
    let mut query = app.world_mut().query_filtered::<Entity, With<Camera3d>>();
    let camera = query.single(app.world()).unwrap();
    app.world_mut().entity_mut(camera).insert((
        bevy::camera::Exposure::OVERCAST,
        AmbientLight {
            brightness: 3000.0,
            ..default()
        },
    ));
}

#[test]
#[ignore = "requires a graphics adapter; can use software Vulkan via VK_ICD_FILENAMES"]
fn authored_quad_renders_borders_without_a_triangle_diagonal_in_hdr_and_sdr() {
    let mut widths = Vec::new();
    for (hdr, scale, surface) in [
        (false, 1.0, ModelSurface::Opaque),
        (true, 1.0, ModelSurface::Opaque),
        (false, 2.0, ModelSurface::Opaque),
        (false, 1.0, ModelSurface::Glass),
        (false, 1.0, ModelSurface::FrontLight),
        (true, 1.0, ModelSurface::FrontLight),
    ] {
        let image = render(hdr, scale, Scene::Panel(surface))
            .try_into_dynamic()
            .unwrap()
            .to_rgb8();
        image
            .save(
                std::env::temp_dir()
                    .join(format!("nfm-outline-{surface:?}-hdr{hdr}-scale{scale}.png")),
            )
            .unwrap();
        let row = |x| image.get_pixel(x, 128).0;
        let inside = |rgb: [u8; 3]| {
            rgb.into_iter().all(|v| {
                if surface == ModelSurface::Glass {
                    v > 160 && v < 210
                } else {
                    v > 230
                }
            })
        };
        let black = |rgb: [u8; 3]| rgb.into_iter().all(|v| v < 20);
        let left = (0..256)
            .find(|&x| inside(row(x)))
            .expect("panel must render");
        let right = (0..256).rfind(|&x| inside(row(x))).unwrap();
        assert!(left > 3 && right < 252);
        assert!(
            (left..=right).all(|x| inside(row(x))),
            "triangulation seam crossed {surface:?}"
        );
        let border = |rgb: [u8; 3]| {
            if surface == ModelSurface::FrontLight {
                rgb.into_iter().all(|v| (115..=160).contains(&v))
            } else {
                black(rgb)
            }
        };
        assert!(
            (left - 3..left).any(|x| border(row(x))),
            "left border missing on {surface:?}"
        );
        assert!(
            (right + 1..=right + 3).any(|x| border(row(x))),
            "right border missing on {surface:?}"
        );
        if surface == ModelSurface::Opaque && !hdr {
            widths.push((0..256).filter(|&x| black(row(x))).count());
        }
    }
    assert!(
        widths[1] > widths[0],
        "DPI scaling must increase the stroke footprint"
    );
    original_car_surfaces_render_together();
}

fn original_car_surfaces_render_together() {
    let image = render(false, 1.0, Scene::Car)
        .try_into_dynamic()
        .unwrap()
        .to_rgb8();
    image
        .save(std::env::temp_dir().join("nfm-outlined-tornado.png"))
        .unwrap();
    let painted = image
        .pixels()
        .filter(|rgb| {
            let channels = rgb.0;
            channels
                .iter()
                .max()
                .unwrap()
                .abs_diff(*channels.iter().min().unwrap())
                > 25
        })
        .count();
    assert!(
        painted > 500,
        "original car paint must render, not only the wheels or background"
    );
}
