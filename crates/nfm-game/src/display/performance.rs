//! Render-frame diagnostics, independent of the fixed simulation rate.
mod cpu;
mod gpu;
mod warning;
use bevy::{
    diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin},
    log::tracing,
    prelude::*,
};
pub(crate) use warning::LowFps;

fn frame_budget_ms(monitor: Option<&bevy::window::Monitor>) -> f64 {
    let refresh = monitor
        .and_then(|monitor| monitor.refresh_rate_millihertz)
        .filter(|&rate| rate > 0)
        .unwrap_or(60_000);
    1_000_000.0 / f64::from(refresh)
}

#[derive(Resource, Default)]
pub(super) struct FramePacing {
    warning: warning::Detector,
    previous_tick: Option<u32>,
    frames: u32,
    total_ms: f64,
    late: u32,
    worst_ms: f64,
    largest_frame_advance: u32,
    reported_at: f64,
}

/// Report app frame intervals as context for the preparation timings.
pub(super) fn pacing(
    time: Res<Time<Real>>,
    windows: Query<(&Window, Option<&bevy::window::OnMonitor>), With<bevy::window::PrimaryWindow>>,
    monitors: Query<&bevy::window::Monitor>,
    race: Option<Res<crate::race::Race>>,
    ui: Res<crate::race::RaceUi>,
    mut warning: Query<&mut Node, With<LowFps>>,
    mut pacing: ResMut<FramePacing>,
) {
    let Ok((window, monitor)) = windows.single() else {
        return;
    };
    let tick = race.as_ref().map(|r| r.current.frame);
    let batch = tick
        .zip(pacing.previous_tick)
        .map_or(0, |(now, before)| now.saturating_sub(before));
    pacing.previous_tick = tick;
    let now = time.elapsed_secs_f64();
    let budget_ms = frame_budget_ms(monitor.and_then(|m| monitors.get(m.0).ok()));
    let frame_ms = time.delta_secs_f64() * 1000.0;
    let active = window.focused
        && !ui.is_open()
        && race.as_ref().is_some_and(|race| {
            race.error.is_none()
                && race.mode.ready()
                && race.current.frame > 0
                && !race.is_finished()
        });
    let visible = pacing.warning.sample(active, frame_ms, budget_ms);
    for node in &mut warning {
        crate::presentation::show_notice(node, visible);
    }
    if !window.focused || now < 2.0 {
        return;
    }
    pacing.frames += 1;
    pacing.total_ms += frame_ms;
    if frame_ms > budget_ms * 1.75 {
        pacing.late += 1;
        pacing.worst_ms = pacing.worst_ms.max(frame_ms);
        pacing.largest_frame_advance = pacing.largest_frame_advance.max(batch);
    }
    if now - pacing.reported_at >= 5.0 {
        let mean_frame_ms = pacing.total_ms / f64::from(pacing.frames.max(1));
        let mean_fps = 1_000.0 / mean_frame_ms;
        if pacing.late > 0 {
            let background = race
                .as_ref()
                .and_then(|race| race.background_performance())
                .unwrap_or_default();
            debug!(
                queued_commands = background.queued_commands,
                simulation_work_ms = background.last_work_ms,
                snapshot_age_ms = background.snapshot_age_ms,
                mean_fps,
                mean_frame_ms,
                physical_width = window.physical_width(),
                physical_height = window.physical_height(),
                slow_frames = pacing.late,
                worst_frame_ms = pacing.worst_ms,
                largest_simulation_frame_advance = pacing.largest_frame_advance,
                budget_ms,
                "long app frame intervals"
            );
        } else {
            debug!(
                mean_fps,
                mean_frame_ms,
                physical_width = window.physical_width(),
                physical_height = window.physical_height(),
                budget_ms,
                "app frame intervals"
            );
        }
        pacing.frames = 0;
        pacing.total_ms = 0.0;
        pacing.late = 0;
        pacing.worst_ms = 0.0;
        pacing.largest_frame_advance = 0;
        pacing.reported_at = now;
    }
}

pub(super) fn spawn(parent: &mut ChildSpawnerCommands) {
    parent.spawn((
        bevy::picking::Pickable::IGNORE,
        FrameRate,
        Text::new("FPS: -- | -- ms"),
        TextFont {
            font_size: bevy::text::FontSize::Px(16.0),
            ..default()
        },
        crate::menu::theme::text(Color::WHITE),
        Node {
            padding: UiRect::all(px(6)),
            ..default()
        },
        crate::menu::theme::panel(Color::srgba(0.02, 0.03, 0.04, 0.65)),
    ));
}

#[derive(Component)]
pub(super) struct FrameRate;

pub(super) fn visibility(
    values: Option<Res<crate::menu::settings::Values>>,
    mut counters: Query<&mut Node, With<FrameRate>>,
) {
    let show = values.is_none_or(|values| values.display.show_fps);
    let display = if show { Display::Flex } else { Display::None };
    for mut node in &mut counters {
        if node.display != display {
            node.display = display;
        }
    }
}

/// Opt into CPU or GPU profiling only when its dedicated debug target is enabled.
pub(super) fn configure_profiling(app: &mut App) {
    if tracing::enabled!(target: "nfm_game::display::performance::cpu", tracing::Level::DEBUG) {
        cpu::install(app);
    }
    if tracing::enabled!(target: "nfm_game::display::performance::gpu", tracing::Level::DEBUG) {
        app.add_plugins(bevy::render::diagnostic::RenderDiagnosticsPlugin);
        gpu::install(app);
    }
}

pub(super) fn update(
    diagnostics: Res<DiagnosticsStore>,
    mut text: Query<&mut Text, With<FrameRate>>,
) {
    let fps = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FPS)
        .and_then(bevy::diagnostic::Diagnostic::smoothed);
    let frame_ms = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FRAME_TIME)
        .and_then(bevy::diagnostic::Diagnostic::smoothed);
    if let (Some(fps), Some(frame_ms)) = (fps, frame_ms) {
        for mut text in &mut text {
            text.set_if_neq(Text::new(format!("FPS: {fps:.0} | {frame_ms:.1} ms")));
        }
    }
}
