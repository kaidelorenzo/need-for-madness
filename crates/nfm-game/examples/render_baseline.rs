//! Isolate Bevy/driver presentation from game assets, simulation, audio, and networking.
#![allow(clippy::needless_pass_by_value)] // Bevy system parameters are passed by value.
use bevy::{
    camera::{Exposure, Hdr},
    core_pipeline::tonemapping::{DebandDither, Tonemapping},
    prelude::*,
    render::pipelined_rendering::PipelinedRenderingPlugin,
    window::{MonitorSelection, PresentMode, PrimaryWindow, WindowMode},
};
use clap::Parser;

#[derive(Parser)]
struct Arguments {
    /// Compare rendering on the main thread with Bevy's normal render pipelining.
    #[arg(long)]
    no_pipelining: bool,
}

fn main() {
    let args = Arguments::parse();
    let plugins = DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Bevy render baseline".into(),
            resolution: (1920, 1080).into(),
            present_mode: PresentMode::Fifo,
            ..default()
        }),
        ..default()
    });
    let mut app = App::new();
    if args.no_pipelining {
        app.add_plugins(plugins.disable::<PipelinedRenderingPlugin>());
    } else {
        app.add_plugins(plugins);
    }
    info!(pipelined = !args.no_pipelining, "Render baseline started");
    app.insert_resource(ClearColor(Color::srgb(0.35, 0.55, 0.75)))
        .add_systems(Startup, setup)
        .add_systems(Update, (controls, animate, report).chain())
        .run();
}

#[derive(Component)]
struct Spinner;
#[derive(Component)]
struct Status;

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(30.0, 30.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.25, 0.4, 0.2))),
    ));
    commands.spawn((
        Spinner,
        Mesh3d(meshes.add(Cuboid::new(2.0, 2.0, 2.0))),
        MeshMaterial3d(materials.add(Color::srgb(0.8, 0.15, 0.08))),
        Transform::from_xyz(0.0, 1.5, 0.0),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 12000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-4.0, 8.0, 3.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Camera3d::default(),
        Msaa::Sample4,
        Hdr,
        Tonemapping::AgX,
        Exposure::OVERCAST,
        DebandDither::Enabled,
        AmbientLight {
            brightness: 3000.0,
            ..default()
        },
        Transform::from_xyz(7.0, 6.0, 10.0).looking_at(Vec3::Y, Vec3::Y),
    ));
    commands.spawn((
        Status,
        Text::new("Preparing baseline..."),
        TextFont {
            font_size: bevy::text::FontSize::Px(16.0),
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            top: px(12),
            left: px(12),
            padding: UiRect::all(px(8)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.8)),
    ));
}

fn controls(keys: Res<ButtonInput<KeyCode>>, mut window: Single<&mut Window, With<PrimaryWindow>>) {
    if keys.just_pressed(KeyCode::F6) {
        window.present_mode = match window.present_mode {
            PresentMode::Fifo => PresentMode::Mailbox,
            PresentMode::Mailbox => PresentMode::AutoNoVsync,
            _ => PresentMode::Fifo,
        };
    }
    if keys.just_pressed(KeyCode::F10) {
        window.mode = WindowMode::Windowed;
        window.set_maximized(true);
    }
    if keys.just_pressed(KeyCode::F11) {
        window.mode = if window.mode == WindowMode::Windowed {
            WindowMode::BorderlessFullscreen(MonitorSelection::Current)
        } else {
            WindowMode::Windowed
        };
    }
}

fn animate(time: Res<Time>, mut spinner: Single<&mut Transform, With<Spinner>>) {
    spinner.rotation = Quat::from_rotation_y(time.elapsed_secs() * 0.6);
}

#[derive(Default)]
struct Samples {
    settings: Option<(UVec2, f32, WindowMode, PresentMode, bool)>,
    warm_until: f64,
    report_at: f64,
    milliseconds: Vec<f64>,
}

#[allow(clippy::cast_precision_loss)] // A two-second frame count fits f64 exactly.
fn report(
    time: Res<Time<Real>>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut text: Single<&mut Text, With<Status>>,
    mut samples: Local<Samples>,
) {
    let now = time.elapsed_secs_f64();
    let settings = (
        window.physical_size(),
        window.scale_factor(),
        window.mode,
        window.present_mode,
        window.focused,
    );
    if samples.settings.as_ref() != Some(&settings) {
        samples.settings = Some(settings);
        samples.milliseconds.clear();
        // Exclude surface reconfiguration and the desktop's resize animation.
        samples.warm_until = now + 1.0;
        samples.report_at = now + 3.0;
        text.0 = format!(
            "F6: FIFO / Mailbox / AutoNoVsync (requested)\nF10: maximize | F11: fullscreen\n{:?} | {} x {} physical | scale {}\nRequested {:?} | waiting for stable samples...",
            window.mode,
            window.physical_width(),
            window.physical_height(),
            window.scale_factor(),
            window.present_mode,
        );
        info!(physical_size = ?window.physical_size(), scale = window.scale_factor(),
            mode = ?window.mode, requested_present_mode = ?window.present_mode,
            focused = window.focused, "Baseline window changed");
    }
    if !window.focused || now < samples.warm_until {
        return;
    }
    samples.milliseconds.push(time.delta_secs_f64() * 1000.0);
    if now < samples.report_at {
        return;
    }
    samples.report_at = now + 2.0;
    samples.milliseconds.sort_by(f64::total_cmp);
    let count = samples.milliseconds.len();
    let mean_ms = samples.milliseconds.iter().sum::<f64>() / count as f64;
    let p95_ms = samples.milliseconds[(count * 95).div_ceil(100) - 1];
    let fps = 1000.0 / mean_ms;
    text.0 = format!(
        "F6: FIFO / Mailbox / AutoNoVsync (requested)\nF10: maximize | F11: fullscreen\n{:?} | {} x {} physical | scale {}\nRequested {:?} | {fps:.0} FPS | mean {mean_ms:.2} ms | p95 {p95_ms:.2} ms",
        window.mode,
        window.physical_width(),
        window.physical_height(),
        window.scale_factor(),
        window.present_mode,
    );
    info!(fps, mean_ms, p95_ms, samples = count, physical_size = ?window.physical_size(),
        mode = ?window.mode, requested_present_mode = ?window.present_mode, "Baseline frame timing");
    samples.milliseconds.clear();
}
