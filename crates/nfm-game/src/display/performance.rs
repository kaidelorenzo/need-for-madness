//! Render-frame diagnostics, independent of the fixed simulation rate.
use bevy::{
    diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin},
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
