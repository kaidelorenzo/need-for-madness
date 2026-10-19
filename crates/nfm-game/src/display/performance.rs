//! Render-frame diagnostics, independent of the fixed simulation rate.
mod cpu;
use bevy::{
    diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin},
    log::tracing,
    prelude::*,
};

pub(super) fn setup(mut commands: Commands) {
    commands.spawn((
        crate::presentation::AuxiliaryHud,
        FrameRate,
        Text::new("FPS: -- | -- ms"),
        TextFont {
            font_size: bevy::text::FontSize::Px(16.0),
            ..default()
        },
        TextColor(Color::WHITE),
        Node {
            position_type: PositionType::Absolute,
            top: px(12),
            right: px(12),
            padding: UiRect::all(px(6)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.02, 0.03, 0.04, 0.65)),
        GlobalZIndex(50),
    ));
}

#[derive(Component)]
pub(super) struct FrameRate;

#[derive(Resource)]
pub(super) struct PresentationProbe;

pub(super) fn update(
    diagnostics: Res<DiagnosticsStore>,
    mut text: Query<&mut Text, With<FrameRate>>,
    probe: Option<Res<PresentationProbe>>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
) {
    let fps = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(bevy::diagnostic::Diagnostic::smoothed);
    let frame_ms = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FRAME_TIME)
        .and_then(bevy::diagnostic::Diagnostic::smoothed);
    if let (Some(fps), Some(frame_ms)) = (fps, frame_ms) {
        let presentation = if probe.is_some() {
            windows.single().map_or_else(
                |_| String::new(),
                |window| format!("\nF6 | requested: {:?}", window.present_mode),
            )
        } else {
            String::new()
        };
        for mut text in &mut text {
            text.set_if_neq(Text::new(format!(
                "FPS: {fps:.0} | {frame_ms:.1} ms{presentation}"
            )));
        }
    }
}

/// Use the normal log filter to opt into GPU queries and readbacks. Ordinary
/// play keeps the inexpensive FPS counter without render-profiling overhead.
pub(super) fn configure_profiling(app: &mut App) {
    if tracing::enabled!(target: "nfm_game::display::performance::cpu", tracing::Level::DEBUG) {
        cpu::install(app);
        app.insert_resource(PresentationProbe)
            .add_systems(Update, probe_present_mode);
    }
    if tracing::enabled!(tracing::Level::DEBUG) {
        app.add_plugins(bevy::render::diagnostic::RenderDiagnosticsPlugin)
            .add_systems(
                Update,
                log_render_timings.run_if(bevy::time::common_conditions::on_real_timer(
                    std::time::Duration::from_secs(2),
                )),
            );
    }
}

/// Diagnostic-only control: compare presentation without changing saved preferences.
fn probe_present_mode(
    keys: Res<ButtonInput<KeyCode>>,
    mut window: Single<&mut Window, With<bevy::window::PrimaryWindow>>,
) {
    if keys.just_pressed(KeyCode::F6) {
        window.present_mode = match window.present_mode {
            bevy::window::PresentMode::Fifo => bevy::window::PresentMode::Mailbox,
            bevy::window::PresentMode::Mailbox => bevy::window::PresentMode::AutoNoVsync,
            _ => bevy::window::PresentMode::Fifo,
        };
        info!(requested_present_mode = ?window.present_mode,
            physical_size = ?window.physical_size(), mode = ?window.mode,
            "Presentation probe changed; unsupported modes may fall back");
    }
}

fn log_render_timings(diagnostics: Res<DiagnosticsStore>) {
    let mut passes = std::collections::BTreeMap::new();
    for diagnostic in diagnostics.iter() {
        let path = diagnostic.path().as_str();
        if !path.starts_with("render/")
            || diagnostic
                .measurement()
                .is_none_or(|sample| sample.time.elapsed().as_secs_f32() > 4.0)
        {
            continue;
        }
        let (pass, gpu) = if let Some(pass) = path.strip_suffix("/elapsed_gpu") {
            (pass, true)
        } else if let Some(pass) = path.strip_suffix("/elapsed_cpu") {
            (pass, false)
        } else {
            continue;
        };
        let entry = passes.entry(pass).or_insert((None, None));
        if gpu {
            entry.1 = diagnostic.smoothed();
        } else {
            entry.0 = diagnostic.smoothed();
        }
    }
    let mut passes: Vec<_> = passes.into_iter().collect();
    passes.sort_by(|(_, (a_cpu, a_gpu)), (_, (b_cpu, b_gpu))| {
        b_gpu
            .or(*b_cpu)
            .unwrap_or_default()
            .total_cmp(&a_gpu.or(*a_cpu).unwrap_or_default())
    });
    for (pass, (cpu_ms, gpu_ms)) in passes.into_iter().take(6) {
        // Bevy spans can nest. Report each independently; summing them would
        // double-count work. CPU spans measure encoding, not the whole update.
        debug!(pass, cpu_encode_ms = cpu_ms, gpu_ms, "Render pass timing");
    }
}
