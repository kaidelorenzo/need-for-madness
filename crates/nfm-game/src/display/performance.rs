//! Render-frame diagnostics, independent of the fixed simulation rate.
use bevy::{
    diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin},
    prelude::*,
};

#[derive(Resource, Default)]
pub(super) struct FramePacing {
    previous_tick: Option<u32>,
    late: u32,
    worst_ms: f64,
    largest_frame_advance: u32,
    reported_at: f64,
}

/// Report actual missed-frame budgets, without continuously logging healthy play.
pub(super) fn pacing(
    time: Res<Time<Real>>,
    windows: Query<(&Window, Option<&bevy::window::OnMonitor>), With<bevy::window::PrimaryWindow>>,
    monitors: Query<&bevy::window::Monitor>,
    race: Option<Res<crate::race::Race>>,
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
    if !window.focused || now < 2.0 {
        return;
    }
    let refresh = monitor
        .and_then(|m| monitors.get(m.0).ok())
        .and_then(|m| m.refresh_rate_millihertz)
        .unwrap_or(60_000);
    let budget_ms = 1_000_000.0 / f64::from(refresh.max(1));
    let frame_ms = time.delta_secs_f64() * 1000.0;
    if frame_ms > budget_ms * 1.75 {
        pacing.late += 1;
        pacing.worst_ms = pacing.worst_ms.max(frame_ms);
        pacing.largest_frame_advance = pacing.largest_frame_advance.max(batch);
    }
    if now - pacing.reported_at >= 5.0 {
        if pacing.late > 0 {
            warn!(
                slow_frames = pacing.late,
                worst_frame_ms = pacing.worst_ms,
                largest_simulation_frame_advance = pacing.largest_frame_advance,
                budget_ms,
                "render frame pacing degraded"
            );
        }
        pacing.late = 0;
        pacing.worst_ms = 0.0;
        pacing.largest_frame_advance = 0;
        pacing.reported_at = now;
    }
}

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
