//! Compare a warmed HDR/LDR camera pair with changing a live camera's format.
//!
//! Run with `cargo run -p nfm-game --release --example hdr_switch` and press H.
//! `--fullscreen --auto` captures repeatable toggles at native resolution.
//! Add `--live-target` to exercise Bevy's ordinary camera format change.
#![allow(clippy::needless_pass_by_value, reason = "Bevy system parameters")]

use bevy::{
    camera::{CameraOutputMode, ClearColorConfig, Hdr},
    core_pipeline::{schedule::camera_driver, tonemapping::Tonemapping},
    ecs::system::SystemParam,
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        camera::SortedCameras,
        extract_resource::{ExtractResource, ExtractResourcePlugin},
        render_resource::{BlendState, PipelineCache, Texture},
        renderer::RenderGraph,
        view::ViewTarget,
    },
    window::{MonitorSelection, PresentMode, WindowMode},
};
use clap::Parser;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

#[derive(Parser, Resource)]
struct Options {
    /// Run at the display's full resolution.
    #[arg(long)]
    fullscreen: bool,
    /// Toggle Hdr on one camera to compare with the warmed pair.
    #[arg(long)]
    live_target: bool,
    /// Toggle sixteen times after warmup and then exit.
    #[arg(long)]
    auto: bool,
    /// Milliseconds between automatic toggles.
    #[arg(long, default_value_t = 200, value_parser = clap::value_parser!(u64).range(1..))]
    interval_ms: u64,
}

const LDR_ORDER: isize = -1;
const HDR_ORDER: isize = 0;

#[derive(Resource, Clone, ExtractResource)]
#[extract_app(RenderApp)]
struct Selection {
    hdr: bool,
    pair: bool,
    ready: Arc<AtomicBool>,
}

fn main() -> AppExit {
    let options = Options::parse();
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "HDR switch | H to toggle | Esc to exit".into(),
            resolution: (1024, 640).into(),
            resizable: false,
            mode: if options.fullscreen {
                WindowMode::BorderlessFullscreen(MonitorSelection::Primary)
            } else {
                WindowMode::Windowed
            },
            present_mode: PresentMode::Fifo,
            ..default()
        }),
        ..default()
    }))
    .insert_resource(Selection {
        hdr: true,
        pair: !options.live_target,
        ready: Arc::default(),
    })
    .insert_resource(options)
    .add_plugins(ExtractResourcePlugin::<Selection>::default())
    .add_systems(Startup, setup)
    .add_systems(Update, (animate, toggle));

    app.sub_app_mut(RenderApp)
        .add_systems(RenderGraph, select_draw.before(camera_driver))
        .add_systems(Render, finish_warmup.after(RenderSystems::Render));
    app.run()
}

#[derive(Component)]
struct Cube;

#[derive(Component)]
struct HdrLabel;

fn setup(
    mut commands: Commands,
    selection: Res<Selection>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // High radiance highlights make the internal HDR toggle visible on an SDR display.
    commands.spawn((
        Cube,
        Mesh3d(meshes.add(Cuboid::new(1.75, 1.75, 1.75))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.10, 0.34, 0.20),
            metallic: 0.25,
            perceptual_roughness: 0.25,
            ..default()
        })),
        Transform::from_rotation(Quat::from_rotation_x(0.6)),
    ));
    commands.spawn((
        PointLight {
            color: Color::srgb(0.75, 1.0, 0.84),
            intensity: 1_600_000.0,
            ..default()
        },
        Transform::from_xyz(2.0, 3.0, 3.0),
    ));

    for hdr in [false, true] {
        if !hdr && !selection.pair {
            continue;
        }
        let mut camera = commands.spawn((
            Camera3d::default(),
            Camera {
                order: if hdr { HDR_ORDER } else { LDR_ORDER },
                clear_color: Color::srgb(0.025, 0.04, 0.065).into(),
                output_mode: CameraOutputMode::Write {
                    blend_state: Some(BlendState::REPLACE),
                    clear_color: ClearColorConfig::None,
                },
                ..default()
            },
            Transform::from_xyz(0.0, 0.0, 5.0).looking_at(Vec3::ZERO, Vec3::Y),
            Msaa::Sample2,
            Tonemapping::TonyMcMapface,
        ));
        if hdr {
            camera.insert(Hdr);
        }
        let camera = camera.id();
        commands.spawn((
            HdrLabel,
            UiTargetCamera(camera),
            Node {
                position_type: PositionType::Absolute,
                top: px(24),
                left: px(24),
                ..default()
            },
            Text::new(label(hdr)),
            TextFont::from_font_size(24.0),
        ));
    }
}

fn label(hdr: bool) -> String {
    let mode = if hdr { "HDR" } else { "LDR" };
    format!("{mode}   ·   H to toggle   ·   Esc to exit")
}

fn animate(time: Res<Time>, mut cube: Single<&mut Transform, With<Cube>>) {
    cube.rotate_y(time.delta_secs());
}

fn finish_warmup(
    selection: Option<Res<Selection>>,
    views: Query<&ViewTarget>,
    cache: Res<PipelineCache>,
) {
    let Some(selection) = selection else { return };
    let required_views = if selection.pair { 2 } else { 1 };
    if !selection.ready.load(Ordering::Acquire)
        && views
            .iter()
            .filter(|view| view.out_texture().is_some())
            .count()
            == required_views
        && cache.waiting_pipelines().next().is_none()
    {
        selection.ready.store(true, Ordering::Release);
    }
}

fn select_draw(
    selection: Res<Selection>,
    mut cameras: ResMut<SortedCameras>,
    views: Query<&ViewTarget>,
    mut last_hdr: Local<Option<bool>>,
) {
    if !selection.ready.load(Ordering::Acquire) {
        return;
    }
    if selection.pair {
        let order = if selection.hdr { HDR_ORDER } else { LDR_ORDER };
        // Keep both cameras in extraction and target preparation. Only the selected
        // camera records draws. Bevy rebuilds this list before the next frame.
        cameras.0.retain(|camera| camera.order == order);
    }
    if *last_hdr != Some(selection.hdr)
        && let [camera] = cameras.0.as_slice()
        && let Ok(view) = views.get(camera.entity)
    {
        *last_hdr = Some(selection.hdr);
        info!(
            hdr = selection.hdr,
            format = ?view.main_texture_format(),
            first = ?view.main_texture().id(),
            second = ?view.main_texture_other().id(),
            msaa = ?view.sampled_main_texture().map(Texture::id),
            "HDR_SWITCH drawing"
        );
    }
}

#[derive(Default)]
struct AutoRun {
    next: Option<Duration>,
    switches: u8,
}

#[derive(SystemParam)]
struct LiveTarget<'w, 's> {
    cameras: Query<'w, 's, Entity, With<Camera>>,
    labels: Query<'w, 's, &'static mut Text, With<HdrLabel>>,
}

fn toggle(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    timing: (Res<Options>, Res<Time<Real>>),
    mut selection: ResMut<Selection>,
    mut live: LiveTarget,
    mut output: MessageWriter<AppExit>,
    mut auto: Local<AutoRun>,
) {
    let (options, time) = timing;
    if keys.just_pressed(KeyCode::Escape) {
        output.write(AppExit::Success);
        return;
    }
    if !selection.ready.load(Ordering::Acquire) {
        return;
    }
    let now = time.elapsed();
    let next = *auto.next.get_or_insert_with(|| {
        info!("HDR_SWITCH ready");
        now + Duration::from_millis(400)
    });
    let auto_due = options.auto && now >= next;
    if auto_due && auto.switches == 16 {
        output.write(AppExit::Success);
        return;
    }
    if auto_due {
        auto.switches += 1;
        let pause_ms = if auto.switches == 16 {
            200
        } else {
            options.interval_ms
        };
        auto.next = Some(now + Duration::from_millis(pause_ms));
    }
    if auto_due || keys.just_pressed(KeyCode::KeyH) {
        selection.hdr = !selection.hdr;
        let hdr = selection.hdr;
        if !selection.pair {
            let camera = live.cameras.single().expect("one live-target camera");
            if hdr {
                commands.entity(camera).insert(Hdr);
            } else {
                commands.entity(camera).remove::<Hdr>();
            }
            live.labels.single_mut().expect("one live-target label").0 = label(hdr);
        }
        info!("HDR_SWITCH requested hdr={hdr}");
    }
}
