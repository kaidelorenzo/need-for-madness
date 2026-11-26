//! Shared offscreen renderer for material integration tests; no windows or input devices.
use bevy::{
    prelude::*,
    render::{
        RenderPlugin,
        settings::{Backends, WgpuSettings},
        view::screenshot::{Screenshot, ScreenshotCaptured},
    },
    window::ExitCondition,
};

pub(crate) fn app(material_install: fn(&mut App)) -> App {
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
                // Test images require every queued material pipeline to be
                // drawable; a fixed warm-up alone races asynchronous compilation.
                synchronous_pipeline_compilation: true,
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
    );
    LOG.call_once(|| {
        app.add_plugins(bevy::log::LogPlugin::default());
    });
    material_install(&mut app);
    app.init_resource::<Capture>();
    app.finish();
    app.cleanup();
    app
}

#[derive(Resource, Default)]
struct Capture(Option<Image>);

pub(crate) fn capture(app: &mut App, target: Handle<Image>) -> Image {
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
    panic!("offscreen material screenshot was not captured");
}
