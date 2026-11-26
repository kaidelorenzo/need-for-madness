//! Window policy is local presentation. Bevy/winit tracks the OS scale factor;
//! UI dimensions and minimum size are logical pixels, never physical pixels.
#![allow(clippy::needless_pass_by_value)]
mod performance;
use crate::presentation::{AuxiliaryHud, CountdownHud, RaceCamera, RaceHud};
use bevy::{
    camera::visibility::RenderLayers,
    prelude::*,
    render::{
        RenderPlugin,
        settings::{MemoryHints, RenderCreation, WgpuSettings},
    },
    window::{
        Monitor, MonitorSelection, OnMonitor, PresentMode, PrimaryWindow, VideoMode,
        VideoModeSelection, WindowBackendScaleFactorChanged, WindowMode, WindowResized,
        WindowScaleFactorChanged,
    },
};
const MIN_WIDTH: f32 = 960.0;
const MIN_HEIGHT: f32 = 540.0;
pub(crate) const STATUS_HUD_CLEARANCE: f32 = 96.0;

pub(super) fn experimental_hdr_handoff_enabled() -> bool {
    cfg!(target_os = "linux") && std::env::var_os("NFM_EXPERIMENT_HDR_HANDOFF").is_some()
}

pub(super) fn experimental_hdr_cover_enabled() -> bool {
    experimental_hdr_handoff_enabled() && std::env::var_os("NFM_EXPERIMENT_HDR_2D").is_some()
}

pub(super) fn render_plugin() -> RenderPlugin {
    if experimental_hdr_cover_enabled() {
        // The 2D cover presents while a worker allocates the new HDR targets.
        // Smaller Vulkan allocator blocks shorten waits in other render systems.
        RenderPlugin {
            render_creation: RenderCreation::Automatic(Box::new(WgpuSettings {
                memory_hints: MemoryHints::MemoryUsage,
                ..default()
            })),
            ..default()
        }
    } else {
        RenderPlugin::default()
    }
}

pub(super) fn present_mode(fullscreen: bool) -> PresentMode {
    let flag = if fullscreen {
        "NFM_EXPERIMENT_FULLSCREEN_MAILBOX"
    } else {
        "NFM_EXPERIMENT_WINDOWED_MAILBOX"
    };
    if cfg!(target_os = "linux") && std::env::var_os(flag).is_some() {
        // Bevy falls back to FIFO if the surface lacks Mailbox support.
        PresentMode::Mailbox
    } else {
        PresentMode::Fifo
    }
}

pub(super) fn window_mode(fullscreen: bool, monitor: MonitorSelection) -> WindowMode {
    if fullscreen {
        // Linux builds support Wayland only. Its compositor owns the display
        // mode; requesting exclusive fullscreen is ignored by winit.
        if cfg!(target_os = "linux") {
            WindowMode::BorderlessFullscreen(monitor)
        } else {
            WindowMode::Fullscreen(monitor, VideoModeSelection::Current)
        }
    } else {
        WindowMode::Windowed
    }
}
pub(super) struct DisplayPlugin;
impl Plugin for DisplayPlugin {
    fn build(&self, app: &mut App) {
        install_fullscreen(app);
        performance::configure_profiling(app);
        app.init_resource::<performance::FramePacing>()
            .add_systems(Last, performance::pacing)
            .add_plugins(bevy::diagnostic::FrameTimeDiagnosticsPlugin::default())
            .add_systems(Startup, (setup, status_hud))
            .add_systems(
                Update,
                performance::update.run_if(bevy::time::common_conditions::on_real_timer(
                    std::time::Duration::from_millis(100),
                )),
            )
            .add_systems(
                PostUpdate,
                (adapt, performance::visibility)
                    .before(bevy::camera::CameraUpdateSystems)
                    .before(bevy::ui::UiSystems::Prepare),
            )
            .add_systems(
                PostUpdate,
                log_resize.after(bevy::camera::CameraUpdateSystems),
            );
    }
}
#[derive(Component)]
struct TooSmall;

pub(crate) fn status_hud(mut commands: Commands) {
    commands
        .spawn((
            AuxiliaryHud,
            bevy::picking::Pickable::IGNORE,
            Node {
                position_type: PositionType::Absolute,
                right: px(12),
                bottom: px(12),
                max_width: percent(50),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::End,
                row_gap: px(4),
                ..default()
            },
            GlobalZIndex(90),
        ))
        .with_children(|stack| {
            performance::spawn(stack);
            crate::audio::spawn_now_playing(stack);
        });
}

fn setup(mut commands: Commands) {
    commands
        .spawn((
            TooSmall,
            Node {
                width: percent(100),
                height: percent(100),
                display: Display::None,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                padding: UiRect::all(px(12)),
                ..default()
            },
            BackgroundColor(Color::BLACK),
            GlobalZIndex(100),
        ))
        .with_children(|parent| {
            parent.spawn((
                Text::new("Window too small\nMinimum: 960 x 540\nResize the window to continue."),
                TextFont {
                    font_size: bevy::text::FontSize::Px(24.0),
                    ..default()
                },
                TextColor(Color::WHITE),
                TextLayout::justify(Justify::Center),
            ));
        });
}
fn too_small(window: &Window) -> bool {
    window.width() < MIN_WIDTH || window.height() < MIN_HEIGHT
}
type SizeDependentUi = Or<(
    With<TooSmall>,
    With<RaceHud>,
    With<CountdownHud>,
    With<AuxiliaryHud>,
)>;
fn adapt(
    windows: Query<&Window, With<PrimaryWindow>>,
    settings: Option<Res<crate::menu::settings::Panel>>,
    mut cameras: Query<&mut RenderLayers, With<RaceCamera>>,
    mut nodes: Query<(&mut Node, Has<TooSmall>), SizeDependentUi>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let small = too_small(window);
    // The size warning and opaque Settings panel cover the scene. The camera
    // still draws their UI while the scene meshes are culled.
    let settings_only = settings.is_some_and(|settings| settings.open && !settings.warm_scene);
    let desired = if small || settings_only {
        RenderLayers::none()
    } else {
        RenderLayers::default()
    };
    for mut layers in &mut cameras {
        if *layers != desired {
            *layers = desired.clone();
        }
    }
    for (mut node, message) in &mut nodes {
        let desired = if message == small {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != desired {
            node.display = desired;
        }
    }
}

fn preferred_video_mode(monitor: &Monitor) -> Option<VideoMode> {
    monitor
        .video_modes
        .iter()
        .copied()
        .filter(|mode| mode.physical_size == monitor.physical_size())
        .max_by_key(|mode| (mode.refresh_rate_millihertz, mode.bit_depth))
}

fn prefer_high_refresh_fullscreen(
    monitors: Query<&Monitor>,
    mut windows: Query<(&mut Window, &OnMonitor), With<PrimaryWindow>>,
) {
    for (mut window, on_monitor) in &mut windows {
        if !matches!(
            window.mode,
            WindowMode::Fullscreen(_, VideoModeSelection::Current)
        ) {
            continue;
        }
        let Ok(monitor) = monitors.get(on_monitor.0) else {
            continue;
        };
        let Some(mode) = preferred_video_mode(monitor) else {
            warn!(
                monitor = ?monitor.name,
                physical_size = ?monitor.physical_size(),
                "No exclusive fullscreen video mode matches the monitor resolution"
            );
            continue;
        };
        info!(
            monitor = ?monitor.name,
            width = mode.physical_size.x,
            height = mode.physical_size.y,
            refresh_hz = f64::from(mode.refresh_rate_millihertz) / 1000.0,
            bit_depth = mode.bit_depth,
            reported_refresh_hz = ?monitor
                .refresh_rate_millihertz
                .map(|rate| f64::from(rate) / 1000.0),
            "Selected exclusive fullscreen video mode"
        );
        window.mode = WindowMode::Fullscreen(
            MonitorSelection::Entity(on_monitor.0),
            VideoModeSelection::Specific(mode),
        );
    }
}

pub(crate) fn install_fullscreen(app: &mut App) {
    // Resolve the monitor's video mode in the same schedule as the preference
    // change, so winit receives one final request rather than two transitions.
    app.add_systems(
        PostUpdate,
        (apply_fullscreen, prefer_high_refresh_fullscreen)
            .chain()
            .before(bevy::camera::CameraUpdateSystems),
    );
}

fn apply_fullscreen(
    preferences: Res<crate::menu::settings::Values>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    for mut window in &mut windows {
        let fullscreen = !matches!(window.mode, WindowMode::Windowed);
        if fullscreen == preferences.display.fullscreen {
            continue;
        }
        window.mode = window_mode(preferences.display.fullscreen, MonitorSelection::Current);
        window.present_mode = present_mode(preferences.display.fullscreen);
        debug!(
            mode = ?window.mode,
            physical_size = ?window.physical_size(),
            "Requested window mode change; waiting for the native resize"
        );
    }
}

fn log_resize(
    mut resized: MessageReader<WindowResized>,
    mut backend_scaled: MessageReader<WindowBackendScaleFactorChanged>,
    mut scaled: MessageReader<WindowScaleFactorChanged>,
    windows: Query<&Window, With<PrimaryWindow>>,
    cameras: Query<(&Camera, &Projection), With<RaceCamera>>,
    time: Res<Time<Real>>,
) {
    let mut changed = false;
    for event in backend_scaled.read() {
        if let Ok(window) = windows.get(event.window) {
            changed = true;
            debug!(elapsed_ms = time.elapsed_secs_f64() * 1000.0,
                native_scale = event.scale_factor, effective_scale = window.scale_factor(),
                physical_size = ?window.physical_size(), logical_size = ?window.size(),
                "Native backend scale factor changed");
        }
    }
    for event in scaled.read() {
        if windows.get(event.window).is_ok() {
            changed = true;
            debug!(
                elapsed_ms = time.elapsed_secs_f64() * 1000.0,
                effective_scale = event.scale_factor,
                "Effective game scale factor changed"
            );
        }
    }
    for event in resized.read() {
        let Ok(window) = windows.get(event.window) else {
            continue;
        };
        changed = true;
        debug!(
            elapsed_ms = time.elapsed_secs_f64() * 1000.0,
            mode = ?window.mode,
            physical_size = ?window.physical_size(),
            logical_size = ?window.size(),
            scale_factor = window.scale_factor(),
            previous_frame_ms = time.delta_secs_f64() * 1000.0,
            "Processed native window resize"
        );
    }
    if changed {
        for (camera, projection) in &cameras {
            let vertical_fov = match projection {
                Projection::Perspective(projection) => Some(projection.fov.to_degrees()),
                _ => None,
            };
            debug!(
                vertical_fov_degrees = ?vertical_fov,
                physical_viewport = ?camera.physical_viewport_size(),
                logical_viewport = ?camera.logical_viewport_size(),
                "Camera dimensions after resize"
            );
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn monitor_with_modes(video_modes: Vec<VideoMode>) -> Monitor {
        Monitor {
            name: Some("Test display".into()),
            physical_height: 2160,
            physical_width: 3840,
            physical_position: IVec2::ZERO,
            refresh_rate_millihertz: Some(60_000),
            scale_factor: 1.0,
            video_modes,
        }
    }

    #[test]
    fn fullscreen_prefers_highest_refresh_at_native_resolution() {
        let mode = preferred_video_mode(&monitor_with_modes(vec![
            VideoMode {
                physical_size: UVec2::new(3840, 2160),
                bit_depth: 10,
                refresh_rate_millihertz: 60_000,
            },
            VideoMode {
                physical_size: UVec2::new(2560, 1440),
                bit_depth: 10,
                refresh_rate_millihertz: 144_000,
            },
            VideoMode {
                physical_size: UVec2::new(3840, 2160),
                bit_depth: 8,
                refresh_rate_millihertz: 120_000,
            },
        ]))
        .unwrap();
        assert_eq!(mode.physical_size, UVec2::new(3840, 2160));
        assert_eq!(mode.refresh_rate_millihertz, 120_000);
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(crate::menu::settings::Values::new(
                nfm_config::Settings::default(),
            ))
            .init_resource::<crate::menu::settings::Store>();
        install_fullscreen(&mut app);
        let monitor = app.world_mut().spawn(monitor_with_modes(vec![mode])).id();
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow, OnMonitor(monitor)))
            .id();
        app.update();
        let expected = if cfg!(target_os = "linux") {
            WindowMode::BorderlessFullscreen(MonitorSelection::Current)
        } else {
            WindowMode::Fullscreen(
                MonitorSelection::Entity(monitor),
                VideoModeSelection::Specific(mode),
            )
        };
        assert_eq!(app.world().get::<Window>(window).unwrap().mode, expected);
        app.world_mut()
            .resource_mut::<crate::menu::settings::Values>()
            .display
            .hdr = false;
        app.update();
        assert_eq!(
            app.world().get::<Window>(window).unwrap().mode,
            expected,
            "unrelated preferences must preserve the selected video mode"
        );
    }

    #[test]
    fn minimum_is_in_logical_pixels_and_updates_with_system_scaling() {
        let mut window = Window {
            resolution: (1920, 1080).into(),
            ..default()
        };
        window.resolution.set_scale_factor(2.0);
        assert!(!too_small(&window));
        window.resolution.set_physical_resolution(1918, 1080);
        assert!(too_small(&window));
        window.resolution.set_scale_factor(1.0);
        assert!(!too_small(&window));
    }
    #[test]
    fn fps_preference_hides_only_the_counter_in_the_bottom_right_stack() {
        use crate::menu::settings::Values;

        let mut app = App::new();
        app.insert_resource(Values::new(nfm_config::Settings::default()))
            .add_systems(Startup, status_hud)
            .add_systems(Update, (adapt, performance::visibility));
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        app.update();

        let (stack, children) = app
            .world_mut()
            .query_filtered::<(Entity, &Children), With<AuxiliaryHud>>()
            .single(app.world())
            .unwrap();
        let [fps, music] = **children else {
            panic!("expected the FPS counter above music status");
        };
        assert!(app.world().get::<performance::FrameRate>(fps).is_some());
        assert_eq!(app.world().get::<Node>(stack).unwrap().bottom, px(12));
        assert_eq!(app.world().get::<Node>(fps).unwrap().display, Display::Flex);

        app.world_mut().resource_mut::<Values>().display.show_fps = false;
        app.update();
        assert_eq!(app.world().get::<Node>(fps).unwrap().display, Display::None);
        assert_eq!(
            app.world().get::<Node>(music).unwrap().display,
            Display::Flex
        );

        for size in [(800, 500), (1280, 720)] {
            app.world_mut()
                .get_mut::<Window>(window)
                .unwrap()
                .resolution
                .set_physical_resolution(size.0, size.1);
            app.update();
        }
        assert_eq!(
            app.world().get::<Node>(stack).unwrap().display,
            Display::Flex
        );
        assert_eq!(app.world().get::<Node>(fps).unwrap().display, Display::None);

        app.world_mut().resource_mut::<Values>().display.show_fps = true;
        app.update();
        assert_eq!(app.world().get::<Node>(fps).unwrap().display, Display::Flex);
    }

    #[test]
    fn undersized_window_hides_race_and_restores_it_on_resize() {
        let mut app = App::new();
        app.add_systems(Update, adapt);
        let window = app
            .world_mut()
            .spawn((
                Window {
                    resolution: (800, 600).into(),
                    ..default()
                },
                PrimaryWindow,
            ))
            .id();
        let camera = app
            .world_mut()
            .spawn((
                Camera::default(),
                RaceCamera::default(),
                RenderLayers::default(),
            ))
            .id();
        let hud = app.world_mut().spawn((Node::default(), RaceHud)).id();
        let auxiliary = app.world_mut().spawn((Node::default(), AuxiliaryHud)).id();
        let message = app.world_mut().spawn((Node::default(), TooSmall)).id();
        app.update();
        assert!(app.world().get::<Camera>(camera).unwrap().is_active);
        assert_eq!(
            *app.world().get::<RenderLayers>(camera).unwrap(),
            RenderLayers::none()
        );
        assert_eq!(app.world().get::<Node>(hud).unwrap().display, Display::None);
        assert_eq!(
            app.world().get::<Node>(auxiliary).unwrap().display,
            Display::None
        );
        assert_eq!(
            app.world().get::<Node>(message).unwrap().display,
            Display::Flex
        );
        app.world_mut()
            .get_mut::<Window>(window)
            .unwrap()
            .resolution
            .set_physical_resolution(1280, 720);
        app.update();
        assert!(app.world().get::<Camera>(camera).unwrap().is_active);
        assert_eq!(
            *app.world().get::<RenderLayers>(camera).unwrap(),
            RenderLayers::default()
        );
        assert_eq!(app.world().get::<Node>(hud).unwrap().display, Display::Flex);
        assert_eq!(
            app.world().get::<Node>(auxiliary).unwrap().display,
            Display::Flex
        );
        assert_eq!(
            app.world().get::<Node>(message).unwrap().display,
            Display::None
        );
    }

    #[test]
    fn settings_hide_scene_meshes_while_the_ui_camera_stays_active() {
        use crate::menu::settings::Panel;

        let mut app = App::new();
        app.init_resource::<Panel>().add_systems(Update, adapt);
        app.world_mut().spawn((
            Window {
                resolution: (1280, 720).into(),
                ..default()
            },
            PrimaryWindow,
        ));
        let camera = app
            .world_mut()
            .spawn((
                Camera::default(),
                RaceCamera::default(),
                RenderLayers::default(),
            ))
            .id();
        for (open, layers) in [
            (true, RenderLayers::none()),
            (false, RenderLayers::default()),
        ] {
            app.world_mut().resource_mut::<Panel>().open = open;
            app.update();
            assert!(app.world().get::<Camera>(camera).unwrap().is_active);
            assert_eq!(app.world().get::<RenderLayers>(camera), Some(&layers));
        }
    }
}
