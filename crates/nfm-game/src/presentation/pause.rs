//! Keyboard/controller pause menu; it owns no simulation or network state.
use super::{AuxiliaryHud, CameraSettings, RacePresentation};
use crate::{
    input::ControllerInput,
    race::{Mode, PauseChoice, PausePage, Race, RaceUi},
};
use bevy::{ecs::system::SystemParam, prelude::*};

#[derive(Component)]
struct Root;
#[derive(Component)]
enum Label {
    Title,
    Status,
    Controls,
    Hint,
}
#[derive(Component)]
enum Section {
    Choices,
    Controls,
}
#[derive(Component)]
struct Item(PauseChoice);

pub(super) fn spawn(commands: &mut Commands) {
    commands
        .spawn((
            Root,
            AuxiliaryHud,
            RacePresentation,
            Visibility::Hidden,
            GlobalZIndex(40),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.01, 0.015, 0.025, 0.8)),
        ))
        .with_children(|root| {
            root.spawn(Node {
                width: percent(90),
                max_width: px(760),
                padding: UiRect::all(px(22)),
                flex_direction: FlexDirection::Column,
                row_gap: px(12),
                ..default()
            })
            .with_children(|panel| {
                for (label, size) in [(Label::Title, 32.0), (Label::Status, 18.0)] {
                    panel.spawn((
                        label,
                        Text::new(""),
                        TextColor(Color::WHITE),
                        TextFont {
                            font_size: bevy::text::FontSize::Px(size),
                            ..default()
                        },
                    ));
                }
                panel
                    .spawn((
                        Section::Choices,
                        Node {
                            flex_direction: FlexDirection::Column,
                            row_gap: px(8),
                            ..default()
                        },
                    ))
                    .with_children(|items| {
                        for choice in PauseChoice::ALL {
                            items.spawn((
                                Item(choice),
                                Text::new(choice.label()),
                                TextColor(Color::WHITE),
                                TextFont {
                                    font_size: bevy::text::FontSize::Px(24.0),
                                    ..default()
                                },
                                Node {
                                    padding: UiRect::all(px(10)),
                                    ..default()
                                },
                                BackgroundColor(Color::NONE),
                            ));
                        }
                    });
                panel.spawn((
                    Section::Controls,
                    Label::Controls,
                    Text::new(""),
                    TextColor(Color::WHITE),
                    TextFont {
                        font_size: bevy::text::FontSize::Px(18.0),
                        ..default()
                    },
                    Node {
                        display: Display::None,
                        ..default()
                    },
                ));
                panel.spawn((
                    Label::Hint,
                    Text::new(""),
                    TextColor(Color::srgb(0.75, 0.8, 0.9)),
                    TextFont {
                        font_size: bevy::text::FontSize::Px(18.0),
                        ..default()
                    },
                ));
            });
        });
}

#[derive(SystemParam)]
pub(super) struct Visuals<'w, 's> {
    roots: Query<'w, 's, &'static mut Visibility, With<Root>>,
    sections: Query<'w, 's, (&'static Section, &'static mut Node), Without<Item>>,
    items: Query<
        'w,
        's,
        (
            &'static Item,
            &'static mut BackgroundColor,
            &'static mut Node,
        ),
        Without<Section>,
    >,
    labels: Query<'w, 's, (&'static Label, &'static mut Text)>,
}

pub(super) fn update(
    race: Res<Race>,
    ui: Res<RaceUi>,
    controller: Res<ControllerInput>,
    camera: Res<CameraSettings>,
    mut visuals: Visuals,
    lobby: Option<Res<crate::menu::LobbySession>>,
    settings: Option<Res<crate::menu::settings::Panel>>,
) {
    for mut visibility in &mut visuals.roots {
        visibility.set_if_neq(
            if ui.is_open() && !settings.as_ref().is_some_and(|s| s.open) {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            },
        );
    }
    if !ui.is_open() {
        return;
    }
    for (section, mut node) in &mut visuals.sections {
        let visible = matches!(
            (section, ui.page),
            (Section::Choices, PausePage::Menu) | (Section::Controls, PausePage::Controls)
        );
        let display = if visible {
            Display::Flex
        } else {
            Display::None
        };
        if node.display != display {
            node.display = display;
        }
    }
    for (item, mut background, mut node) in &mut visuals.items {
        node.display = if item.0 == PauseChoice::Lobby
            && !lobby.as_ref().is_some_and(|lobby| lobby.is_host())
        {
            Display::None
        } else {
            Display::Flex
        };
        background.set_if_neq(BackgroundColor(if item.0 == ui.selected {
            Color::srgb(0.12, 0.35, 0.55)
        } else {
            Color::srgba(0.12, 0.15, 0.2, 0.8)
        }));
    }
    for (label, mut text) in &mut visuals.labels {
        let value = match label {
            Label::Title => if ui.page == PausePage::Controls {
                "CONTROLS"
            } else if matches!(race.mode, Mode::Offline(_)) {
                "PAUSED"
            } else {
                "RACE MENU"
            }
            .into(),
            Label::Status if lobby.as_ref().and_then(|l| l.error()).is_some() => format!(
                "Lobby connection lost: {}. Return to the main menu to reconnect.",
                lobby.as_ref().and_then(|l| l.error()).unwrap()
            ),
            Label::Status => if matches!(race.mode, Mode::Offline(_)) {
                "Race paused"
            } else {
                "Online race continues while this menu is open"
            }
            .into(),
            Label::Controls => controls(&race, &camera, controller.connected),
            Label::Hint => match (ui.page, controller.connected) {
                (PausePage::Controls, true) => "Right face button | Back",
                (PausePage::Controls, false) => "Esc | Back",
                (_, true) => "D-pad up/down | Choose    Bottom | Select    Menu/Start | Resume",
                (_, false) => "Up / Down | Choose    Enter | Select    Esc | Resume",
            }
            .into(),
        };
        text.set_if_neq(Text::new(value));
    }
}
fn controls(race: &Race, camera: &CameraSettings, controller: bool) -> String {
    let selection = if race.local_wasted() {
        "Cycle viewed cars (including yours)"
    } else {
        "Navigation: route / nearest car / off"
    };
    if controller {
        format!(
            "D-pad left/right | Steer    RT/LT | Accelerate / brake\nBottom | Handbrake / tricks    Top | Camera: {}\nView/Select | {selection}\nLeft face button | Race and network details\nMenu/Start or right face button | Pause / race menu\nLB/RB (hold) | Look left/right    Stick clicks | Music/effects mute\nRestart | Select Request restart in the race menu\nF11 | Fullscreen",
            camera.label()
        )
    } else {
        format!(
            "WASD / arrows | Drive    Space | Handbrake / tricks\nV | Camera: {}    Z / X (hold) | Look left / right\nTab | {selection}\nM / N | Music / effects mute    F11 | Fullscreen\nR | Restart (all players agree online)\nF3 | Race and network details    Esc | Pause / race menu",
            camera.label()
        )
    }
}
