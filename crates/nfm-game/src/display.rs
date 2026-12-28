//! Window policy is local presentation. Bevy/winit tracks the OS scale factor;
//! UI dimensions and minimum size are logical pixels, never physical pixels.
#![allow(clippy::needless_pass_by_value)]
mod performance;
pub(crate) mod resolution;
use crate::presentation::{AuxiliaryHud, CountdownHud, RaceCamera, RaceHud};
use bevy::{
    camera::visibility::RenderLayers,
    prelude::*,
    render::{
        Render, RenderApp, RenderPlugin,
        settings::{Backends, WgpuSettings},
        view::ExtractedWindow,
    },
    window::{
        Monitor, MonitorSelection, OnMonitor, PrimaryWindow, VideoMode, VideoModeSelection,
        WindowBackendScaleFactorChanged, WindowMode, WindowResized, WindowScaleFactorChanged,
    },
    winit::{UpdateMode, WinitSettings},
};
pub(crate) use performance::LowFps;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
const MIN_WIDTH: f32 = 960.0;
const MIN_HEIGHT: f32 = 540.0;
pub(crate) const STATUS_HUD_CLEARANCE: f32 = 96.0;

pub(super) fn render_plugin() -> RenderPlugin {
    let mut settings = WgpuSettings::default();
    if cfg!(target_os = "windows") {
        // Selecting a single backend avoids initializing Vulkan on Windows
        // drivers that can abort the process during renderer startup.
        settings.backends = Some(Backends::DX12.with_env());
    }
    RenderPlugin {
        render_creation: settings.into(),
        ..default()
    }
}

pub(super) fn initial_window_mode(fullscreen: bool) -> WindowMode {
    // On Windows the hidden window must present once before the mode switch.
    window_mode(
        fullscreen && !cfg!(target_os = "windows"),
        MonitorSelection::Primary,
    )
}

fn window_mode(fullscreen: bool, monitor: MonitorSelection) -> WindowMode {
    if fullscreen {
        // The Linux build uses Wayland, where winit ignores exclusive requests.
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
        resolution::install(app);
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
                (adapt, performance::visibility, pause_update_mode)
                    .before(bevy::camera::CameraUpdateSystems)
                    .before(bevy::ui::UiSystems::Prepare),
            )
            .add_systems(
                PostUpdate,
                log_resize.after(bevy::camera::CameraUpdateSystems),
            );
    }
}

fn pause_update_mode(
    settings: Option<ResMut<WinitSettings>>,
    ui: Res<crate::race::RaceUi>,
    race: Option<Res<crate::race::Race>>,
    panel: Res<crate::menu::settings::Panel>,
    next: Res<NextState<crate::race::RacePhase>>,
) {
    let Some(mut settings) = settings else { return };
    let defaults = WinitSettings::game();
    let leaving_race = matches!(*next, NextState::Pending(crate::race::RacePhase::Menu));
    let (focused, unfocused) =
        if !leaving_race && !panel.open && race.as_ref().is_some_and(|race| ui.pauses(race)) {
            // Window events wake the pause menu immediately. Keep polling
            // controllers, which do not necessarily wake the window loop.
            let idle = UpdateMode::reactive_low_power(Duration::from_millis(33));
            (idle, idle)
        } else {
            (defaults.focused_mode, defaults.unfocused_mode)
        };
    if settings.focused_mode != focused || settings.unfocused_mode != unfocused {
        settings.focused_mode = focused;
        settings.unfocused_mode = unfocused;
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
            crate::menu::theme::panel(Color::BLACK),
            GlobalZIndex(100),
        ))
        .with_children(|parent| {
            parent.spawn((
                Text::new("Window too small\nMinimum: 960 x 540\nResize the window to continue."),
                TextFont {
                    font_size: bevy::text::FontSize::Px(24.0),
                    ..default()
                },
                crate::menu::theme::text(Color::WHITE),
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

#[derive(Clone, Default, Resource)]
struct FirstWindowPresent(Arc<AtomicBool>);

fn confirm_window_present(first: Res<FirstWindowPresent>, windows: Query<&ExtractedWindow>) {
    if windows
        .iter()
        .any(|window| !window.needs_initial_present && window.swap_chain_texture_format.is_some())
    {
        first.0.store(true, Ordering::Relaxed);
    }
}

// Windows reports 0x0 when minimized. Bevy clamps that to 1x1, but DX12
// can reject ResizeBuffers while minimized. Keep the existing surface until
// a real size arrives. Leave the OS window and UI dimensions untouched.
#[cfg(target_os = "windows")]
fn preserve_minimized_surface(
    mut last_size: Local<Option<(u32, u32)>>,
    mut windows: Query<&mut ExtractedWindow, With<PrimaryWindow>>,
) {
    let Ok(mut window) = windows.single_mut() else {
        return;
    };
    let size = (window.physical_width, window.physical_height);
    if size == (1, 1) {
        if let Some((width, height)) = *last_size {
            window.physical_width = width;
            window.physical_height = height;
            window.size_changed = false;
        }
    } else {
        *last_size = Some(size);
    }
}

pub(crate) fn install_fullscreen(app: &mut App) {
    #[cfg(target_os = "windows")]
    app.add_message::<bevy::window::WindowFocused>()
        .add_message::<bevy::window::WindowCloseRequested>()
        .add_systems(PostUpdate, minimize_on_focus_loss.before(apply_fullscreen))
        .add_systems(PostUpdate, hide_on_exit.after(apply_fullscreen));
    // Let DX12 create its swap chain before showing the window.
    // The render app can run asynchronously, so wait for its first present.
    if cfg!(target_os = "windows")
        && let Some(render) = app.get_sub_app_mut(RenderApp)
    {
        let first = FirstWindowPresent::default();
        #[cfg(target_os = "windows")]
        render.add_systems(
            Render,
            preserve_minimized_surface.before(bevy::render::view::create_surfaces),
        );
        render.insert_resource(first.clone()).add_systems(
            Render,
            confirm_window_present.after(bevy::render::renderer::render_system),
        );
        app.insert_resource(first);
    }
    // Resolve the monitor's video mode in the same schedule as the preference
    // change, so winit receives one final request rather than two transitions.
    app.add_systems(
        PostUpdate,
        (apply_fullscreen, prefer_high_refresh_fullscreen)
            .chain()
            .before(bevy::camera::CameraUpdateSystems),
    );
}

#[cfg(target_os = "windows")]
fn hide_on_exit(
    _: bevy::ecs::system::NonSendMarker,
    exits: MessageReader<AppExit>,
    mut close: MessageReader<bevy::window::WindowCloseRequested>,
    mut windows: Query<(Entity, &mut Window), With<PrimaryWindow>>,
) {
    let Ok((entity, mut window)) = windows.single_mut() else {
        return;
    };
    if (!exits.is_empty() || close.read().any(|event| event.window == entity))
        && matches!(window.mode, WindowMode::Fullscreen(..))
    {
        window.visible = false;
        // Dropping an exclusive winit window calls SetWindowPlacement, which
        // shows it again even after hiding. Release the display while hidden
        // without restoring the old placement. Bevy's mode stays unchanged.
        bevy::winit::WINIT_WINDOWS.with_borrow(|native| {
            if let Some(handle) = native.get_window(entity) {
                handle.set_visible(false);
                handle.set_fullscreen(Some(winit::window::Fullscreen::Borderless(None)));
            }
        });
    }
}

// winit makes exclusive windows topmost on Windows. Let the shell restore
// the minimized window when selected, without changing the video mode.
#[cfg(target_os = "windows")]
fn minimize_on_focus_loss(
    mut events: MessageReader<bevy::window::WindowFocused>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    for event in events.read() {
        if !event.focused
            && let Ok(mut window) = windows.get_mut(event.window)
            && !window.focused
            && window.visible
            && matches!(window.mode, WindowMode::Fullscreen(..))
        {
            window.set_minimized(true);
        }
    }
}

fn apply_fullscreen(
    mut commands: Commands,
    preferences: Res<crate::menu::settings::Values>,
    first: Option<Res<FirstWindowPresent>>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    if first
        .as_ref()
        .is_some_and(|first| !first.0.load(Ordering::Relaxed))
    {
        return;
    }
    let first_present = first.is_some();
    for mut window in &mut windows {
        // Bevy applies the final window mode before showing the native window.
        if first_present && !window.visible {
            window.visible = true;
        }
        let desired = window_mode(preferences.display.fullscreen, MonitorSelection::Current);
        if std::mem::discriminant(&window.mode) == std::mem::discriminant(&desired) {
            continue;
        }
        window.mode = desired;
        debug!(
            mode = ?window.mode,
            physical_size = ?window.physical_size(),
            "Requested window mode change; waiting for the native resize"
        );
    }
    if first_present {
        commands.remove_resource::<FirstWindowPresent>();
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
        let initial = if cfg!(target_os = "windows") {
            initial_window_mode(true)
        } else {
            WindowMode::Windowed
        };
        let window = app
            .world_mut()
            .spawn((
                Window {
                    mode: initial,
                    visible: false,
                    ..default()
                },
                PrimaryWindow,
                OnMonitor(monitor),
            ))
            .id();
        let first = FirstWindowPresent::default();
        app.insert_resource(first.clone());
        app.update();
        assert!(!app.world().get::<Window>(window).unwrap().visible);
        assert_eq!(
            app.world().get::<Window>(window).unwrap().mode,
            initial,
            "fullscreen must wait for the initial present when the gate is installed"
        );
        first.0.store(true, Ordering::Relaxed);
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
        assert!(app.world().get::<Window>(window).unwrap().visible);
        app.world_mut().get_mut::<Window>(window).unwrap().focused = false;
        #[cfg(target_os = "windows")]
        app.world_mut().write_message(bevy::window::WindowFocused {
            window,
            focused: false,
        });
        app.update();
        #[cfg(target_os = "windows")]
        assert_eq!(
            app.world_mut()
                .get_mut::<Window>(window)
                .unwrap()
                .internal
                .take_minimize_request(),
            Some(true)
        );
        let unfocused = app.world().get::<Window>(window).unwrap();
        assert_eq!(unfocused.mode, expected);
        assert!(!unfocused.focused);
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
    #[cfg(target_os = "windows")]
    fn fullscreen_hides_before_teardown_for_quit_and_native_close() {
        use bevy::window::WindowCloseRequested;
        for quit in [true, false] {
            let mut app = App::new();
            app.add_message::<WindowCloseRequested>()
                .add_systems(PostUpdate, hide_on_exit);
            let mode = window_mode(true, MonitorSelection::Primary);
            let window = app
                .world_mut()
                .spawn((Window { mode, ..default() }, PrimaryWindow))
                .id();
            let other = app.world_mut().spawn(Window::default()).id();
            app.world_mut()
                .write_message(WindowCloseRequested { window: other });
            app.update();
            assert!(app.world().get::<Window>(window).unwrap().visible);
            if quit {
                app.world_mut().write_message(AppExit::Success);
            } else {
                app.world_mut()
                    .write_message(WindowCloseRequested { window });
            }
            app.update();
            let win = app.world().get::<Window>(window).unwrap();
            assert!(!win.visible);
            assert_eq!(win.mode, mode);
        }
    }

    #[test]
    #[cfg(target_os = "windows")]
    fn minimized_surface_keeps_its_size_until_a_real_resize() {
        let mut app = App::new();
        app.add_systems(Update, preserve_minimized_surface);
        let entity = app
            .world_mut()
            .spawn((
                PrimaryWindow,
                ExtractedWindow {
                    physical_width: 1920,
                    physical_height: 1080,
                    present_mode: default(),
                    desired_maximum_frame_latency: None,
                    swap_chain_texture: None,
                    swap_chain_texture_view: None,
                    swap_chain_texture_format: None,
                    swap_chain_texture_view_format: None,
                    size_changed: false,
                    present_mode_changed: false,
                    alpha_mode: default(),
                    needs_initial_present: false,
                },
            ))
            .id();
        app.update();
        for (size, expected, changed) in [
            ((1, 1), (1920, 1080), false),
            ((1, 1), (1920, 1080), false),
            ((1280, 720), (1280, 720), true),
            ((1, 1), (1280, 720), false),
        ] {
            let mut surface = app.world_mut().get_mut::<ExtractedWindow>(entity).unwrap();
            (surface.physical_width, surface.physical_height) = size;
            surface.size_changed = true;
            app.update();
            let surface = app.world().get::<ExtractedWindow>(entity).unwrap();
            assert_eq!((surface.physical_width, surface.physical_height), expected);
            assert_eq!(surface.size_changed, changed);
        }
    }

    #[test]
    #[cfg(target_os = "windows")]
    fn windowed_and_already_refocused_windows_stay_visible() {
        use bevy::window::WindowFocused;
        let mut app = App::new();
        app.add_message::<WindowFocused>()
            .add_systems(PostUpdate, minimize_on_focus_loss);
        let window = app
            .world_mut()
            .spawn((
                Window {
                    focused: false,
                    ..default()
                },
                PrimaryWindow,
            ))
            .id();
        app.world_mut().write_message(WindowFocused {
            window,
            focused: false,
        });
        app.update();
        let mut win = app.world_mut().get_mut::<Window>(window).unwrap();
        assert_eq!(win.internal.take_minimize_request(), None);
        win.mode = window_mode(true, MonitorSelection::Current);
        win.focused = true;
        for focused in [false, true] {
            app.world_mut()
                .write_message(WindowFocused { window, focused });
        }
        app.update();
        assert_eq!(
            app.world_mut()
                .get_mut::<Window>(window)
                .unwrap()
                .internal
                .take_minimize_request(),
            None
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
