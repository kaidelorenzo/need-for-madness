//! Native Bevy buttons, pointer picking, tab focus, and selection shortcuts.
use super::{Action, Page, PreviewStatus, Selection, preview::Scene};
use crate::{presentation::AuxiliaryHud, race::RacePhase};
use bevy::{
    ecs::query::QueryData,
    input_focus::{
        InputFocus,
        tab_navigation::{TabGroup, TabIndex},
    },
    picking::hover::Hovered,
    prelude::*,
    ui::{InteractionDisabled, Pressed},
    ui_widgets::{Activate, Button},
};

// Original CarDefine.names, in the built-in model slot order.
const CAR_LABELS: [&str; 16] = [
    "Tornado Shark",
    "Formula 7",
    "Wow Caninaro",
    "La Vita Crab",
    "Nimi",
    "MAX Revenge",
    "Lead Oxide",
    "Kool Kat",
    "Drifter X",
    "Sword of Justice",
    "High Rider",
    "EL KING",
    "Mighty Eight",
    "M A S H E E N",
    "Radical One",
    "DR Monstaa",
];
const INK: Color = Color::srgb(0.07, 0.09, 0.12);
const GOLD: Color = Color::srgb(1.0, 0.78, 0.23);
#[derive(Component)]
pub(super) struct MenuButton(pub(super) Action);
#[derive(Component)]
pub(super) enum Label {
    Title,
    Context,
    Hint,
    Confirm,
}
fn text(value: &str, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(value),
        TextFont {
            font_size: bevy::text::FontSize::Px(size),
            ..default()
        },
        TextColor(color),
    )
}
fn button(parent: &mut ChildSpawnerCommands, action: Action, title: &str, tab: i32) {
    parent
        .spawn((
            Button,
            MenuButton(action),
            Hovered::default(),
            TabIndex(tab),
            Node {
                padding: UiRect::axes(px(22), px(14)),
                min_width: px(56),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(6)),
                ..default()
            },
            BorderColor::all(Color::srgba(1.0, 1.0, 1.0, 0.25)),
            BackgroundColor(INK),
        ))
        .observe(move |_: On<Activate>, mut actions: MessageWriter<Action>| {
            actions.write(action);
        })
        .with_children(|button| {
            let mut label = button.spawn(text(title, 20.0, Color::WHITE));
            if action == Action::Confirm {
                label.insert(Label::Confirm);
            }
        });
}
pub(super) fn spawn(mut commands: Commands) {
    commands
        .spawn((
            AuxiliaryHud,
            DespawnOnExit(RacePhase::Menu),
            TabGroup::default(),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                padding: UiRect::all(px(28)),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::SpaceBetween,
                ..default()
            },
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(6),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.02, 0.03, 0.04, 0.65)),
            ))
            .with_children(|header| {
                header.spawn(text("NEED FOR MADNESS", 34.0, GOLD));
                header.spawn(text("SINGLE PLAYER", 14.0, Color::WHITE));
            });
            root.spawn((
                Node {
                    padding: UiRect::all(px(22)),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(12),
                    border_radius: BorderRadius::all(px(10)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.025, 0.035, 0.05, 0.92)),
            ))
            .with_children(|panel| {
                panel.spawn((Label::Context, text("CHOOSE A TRACK", 14.0, GOLD)));
                panel.spawn((Label::Title, text("Loading preview…", 30.0, Color::WHITE)));
                panel
                    .spawn(Node {
                        flex_direction: FlexDirection::Row,
                        column_gap: px(12),
                        ..default()
                    })
                    .with_children(|row| {
                        button(row, Action::Previous, "<", 0);
                        button(row, Action::Next, ">", 1);
                        button(row, Action::SelectCar, "Select car", 2);
                        button(row, Action::Confirm, "Start race", 3);
                    });
                panel.spawn((
                    Label::Hint,
                    text(
                        "Left / Right: choose track   |   C: select car   |   Enter: start",
                        16.0,
                        Color::srgb(0.75, 0.8, 0.86),
                    ),
                ));
            });
        });
}
pub(super) fn input(
    keys: Res<ButtonInput<KeyCode>>,
    page: Res<Page>,
    focus: Res<InputFocus>,
    mut actions: MessageWriter<Action>,
) {
    if *page == Page::Starting {
        return;
    }
    let action = if keys.just_pressed(KeyCode::ArrowLeft) {
        Some(Action::Previous)
    } else if keys.just_pressed(KeyCode::ArrowRight) {
        Some(Action::Next)
    } else if keys.just_pressed(KeyCode::KeyC) {
        Some(Action::SelectCar)
    } else if keys.just_pressed(KeyCode::Escape) {
        Some(Action::Back)
    } else if focus.get().is_none() && keys.just_pressed(KeyCode::Enter) {
        Some(Action::Confirm)
    } else {
        None
    };
    if let Some(action) = action {
        actions.write(action);
    }
}
#[derive(QueryData)]
#[query_data(mutable)]
pub(super) struct ButtonView {
    entity: Entity,
    action: &'static MenuButton,
    hovered: &'static Hovered,
    pressed: Has<Pressed>,
    disabled: Has<InteractionDisabled>,
    color: &'static mut BackgroundColor,
    border: &'static mut BorderColor,
    node: &'static mut Node,
}
pub(super) fn update(
    menu: (Res<Page>, Res<Selection>, Res<PreviewStatus>),
    scene: Option<Res<Scene>>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
    mut texts: Query<(&Label, &mut Text)>,
    mut buttons: Query<ButtonView>,
) {
    let (page, selection, status) = menu;
    if page.is_changed() {
        focus.clear();
    }
    for (label, mut value) in &mut texts {
        let content = match label {
            Label::Title if matches!(*status, PreviewStatus::Loading) => "Loading preview…".into(),
            Label::Title if matches!(*status, PreviewStatus::Failed(_)) => {
                "Preview unavailable".into()
            }
            Label::Title if *page == Page::Cars => CAR_LABELS[selection.car].into(),
            Label::Title => scene
                .as_ref()
                .map_or_else(String::new, |scene| scene.title.clone()),
            Label::Context if *page == Page::Cars => {
                format!("CHOOSE YOUR CAR   /   {} OF 16", selection.car + 1)
            }
            Label::Context => format!("CHOOSE A TRACK   /   {} OF 32", selection.stage + 1),
            Label::Confirm if *page == Page::Cars => "Done".into(),
            Label::Confirm => "Start race".into(),
            Label::Hint if *page == Page::Starting => "Heading to the starting grid…".into(),
            Label::Hint if matches!(*status, PreviewStatus::Failed(_)) => {
                let PreviewStatus::Failed(error) = &*status else {
                    unreachable!()
                };
                format!("{error} — choose another selection to retry")
            }
            Label::Hint if *page == Page::Cars => {
                "Left/Right: car | Automatic orbit | Enter/Esc: done | Tab: focus | M: music".into()
            }
            Label::Hint => {
                "Left/Right: track | C: car | Enter: start | Tab: focus | M: music | Esc: quit"
                    .into()
            }
        };
        if **value != content {
            **value = content;
        }
    }
    for mut button in &mut buttons {
        let action = button.action.0;
        let entity = button.entity;
        button.node.display = if action == Action::SelectCar && *page == Page::Cars {
            Display::None
        } else {
            Display::Flex
        };
        let enabled = *page != Page::Starting
            && !(action == Action::SelectCar && *page == Page::Cars)
            && (action != Action::Confirm || matches!(*status, PreviewStatus::Ready));
        if enabled == button.disabled {
            if enabled {
                commands.entity(entity).remove::<InteractionDisabled>();
            } else {
                commands.entity(entity).insert(InteractionDisabled);
            }
        }
        *button.color = BackgroundColor(if !enabled {
            Color::srgb(0.13, 0.14, 0.16)
        } else if button.pressed {
            Color::srgb(0.5, 0.34, 0.08)
        } else if button.hovered.get() || focus.get() == Some(entity) {
            Color::srgb(0.25, 0.22, 0.15)
        } else if action == Action::Confirm {
            Color::srgb(0.32, 0.22, 0.06)
        } else {
            INK
        });
        button.border.set_all(
            if enabled && (button.hovered.get() || focus.get() == Some(entity)) {
                GOLD
            } else {
                Color::srgba(1.0, 1.0, 1.0, 0.25)
            },
        );
    }
}
