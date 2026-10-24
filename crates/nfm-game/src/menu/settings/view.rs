use super::{Panel, Store, Values};
use bevy::{
    camera::Hdr,
    prelude::*,
    window::{MonitorSelection, PrimaryWindow, WindowMode},
};
#[derive(Component)]
pub(super) struct Root;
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
                align_items: AlignItems::FlexStart,
                justify_content: JustifyContent::FlexStart,
                padding: UiRect::all(px(28)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.015, 0.02, 0.03, 0.97)),
        ))
        .with_children(|root| {
            root.spawn(Node {
                width: percent(55),
                padding: UiRect::all(px(28)),
                flex_direction: FlexDirection::Column,
                row_gap: px(18),
                ..default()
            })
            .with_children(|panel| {
                panel.spawn(text("SETTINGS", 30.0));
                panel.spawn((Status, text("", 16.0)));
                panel.spawn(text(
                    "Choose a button to adjust. Changes apply immediately.",
                    16.0,
                ));
            });
        });
}
pub(super) fn update(
    panel: Res<Panel>,
    store: Res<Store>,
    mut roots: Query<&mut Visibility, With<Root>>,
    mut status: Query<&mut Text, With<Status>>,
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
    for mut status in &mut status {
        let message = if let Some(error) = &store.error {
            format!("Menu settings could not be saved or loaded: {error}")
        } else if store.persistent() {
            "HDR and simulation rate are saved in menu.toml. Other settings last for this session."
                .into()
        } else {
            "Settings last for this session. Config launches do not read or write menu.toml.".into()
        };
        status.set_if_neq(Text::new(message));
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
            commands.entity(entity).insert(Hdr);
        } else {
            commands.entity(entity).remove::<Hdr>();
        }
    }
}
