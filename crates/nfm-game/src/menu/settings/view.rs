use super::{Context, Panel, Row, Store, Values};
use bevy::{
    camera::Hdr,
    core_pipeline::tonemapping::{DebandDither, Tonemapping},
    prelude::*,
    window::{MonitorSelection, PrimaryWindow, WindowMode},
};
#[derive(Component)]
pub(super) struct Root;
#[derive(Component)]
pub(super) struct Rows;
#[derive(Component)]
pub(super) struct Status;
fn text(value: &str, size: f32) -> impl Bundle {
    (
        Text::new(value),
        TextFont {
            font_size: bevy::text::FontSize::Px(size),
            ..default()
        },
    )
}
pub(super) fn spawn(mut commands: Commands) {
    commands
        .spawn((
            Root,
            crate::presentation::AuxiliaryHud,
            Visibility::Hidden,
            GlobalZIndex(60),
            Node {
                width: percent(100),
                height: percent(100),
                position_type: PositionType::Absolute,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.015, 0.02, 0.03, 0.97)),
        ))
        .with_children(|root| {
            root.spawn(Node {
                padding: UiRect::all(px(28)),
                flex_direction: FlexDirection::Column,
                row_gap: px(18),
                ..default()
            })
            .with_children(|panel| {
                panel.spawn(text("SETTINGS", 30.0));
                panel.spawn((Rows, text("", 24.0)));
                panel.spawn((Status, text("", 16.0)));
                panel.spawn(text(
                    concat!(
                        "Up/Down: choose | Left/Right: adjust | Esc: back\n",
                        "Controller: D-pad | Right face button: back\n",
                        "Display and audio changes apply immediately.",
                    ),
                    16.0,
                ));
            });
        });
}
pub(super) fn update(
    panel: Res<Panel>,
    values: Res<Values>,
    store: Res<Store>,
    context: Context,
    mut roots: Query<&mut Visibility, With<Root>>,
    mut rows: Query<&mut Text, With<Rows>>,
    mut status: Query<&mut Text, (With<Status>, Without<Rows>)>,
) {
    for mut root in &mut roots {
        root.set_if_neq(if panel.open {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    if !panel.open {
        return;
    }
    let entries = [
        format!(
            "Fullscreen: {}",
            if values.fullscreen { "On" } else { "Off" }
        ),
        format!("HDR rendering: {}", if values.hdr { "On" } else { "Off" }),
        format!("Music volume: {:.0}%", values.music_volume * 100.0),
        format!("Effects volume: {:.0}%", values.effects_volume * 100.0),
        format!(
            "Simulation: {} Hz{}",
            context.rate(values.tick_hz),
            if context.rate_locked() {
                " (locked)"
            } else {
                ""
            }
        ),
    ];
    let text = entries
        .iter()
        .zip(Row::ALL)
        .map(|(s, row)| format!("{} {s}", if row == panel.selected { ">" } else { " " }))
        .collect::<Vec<_>>()
        .join("\n\n");
    for mut row in &mut rows {
        row.set_if_neq(Text::new(&text));
    }
    for mut status in &mut status {
        status.set_if_neq(Text::new(
            store
                .error
                .as_deref()
                .unwrap_or("Simulation rate: solo player / host only, before a race."),
        ));
    }
}
pub(super) fn apply(
    values: Res<Values>,
    mut rendering: Option<ResMut<crate::presentation::RenderingSettings>>,
    mut commands: Commands,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
    cameras: Query<(Entity, Has<Hdr>), With<crate::presentation::RaceCamera>>,
) {
    if !values.is_changed() {
        return;
    }
    if let Some(rendering) = rendering.as_deref_mut() {
        rendering.hdr = values.hdr;
    }
    for mut window in &mut windows {
        if matches!(window.mode, WindowMode::Windowed) == values.fullscreen {
            window.mode = crate::display::window_mode(values.fullscreen, MonitorSelection::Current);
        }
    }
    for (entity, hdr) in &cameras {
        if hdr == values.hdr {
            continue;
        }
        if values.hdr {
            commands
                .entity(entity)
                .insert((Hdr, Tonemapping::AgX, DebandDither::Enabled));
        } else {
            commands
                .entity(entity)
                .remove::<(Hdr, Tonemapping, DebandDither)>();
        }
    }
}
