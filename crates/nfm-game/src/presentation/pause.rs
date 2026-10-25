//! Pause backdrop and race information. Interactive buttons live in menu navigation.
use super::{AuxiliaryHud, CameraSettings, RacePresentation};
use crate::{
    input::Prompts,
    race::{Mode, PausePage, Race, RaceUi},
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
                align_items: AlignItems::FlexStart,
                justify_content: JustifyContent::FlexStart,
                ..default()
            },
            BackgroundColor(Color::srgba(0.01, 0.015, 0.025, 0.8)),
        ))
        .with_children(|root| {
            root.spawn(Node {
                width: percent(55),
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
                panel.spawn((
                    Label::Controls,
                    Text::new(""),
                    TextColor(Color::WHITE),
                    TextFont {
                        font_size: bevy::text::FontSize::Px(16.0),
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
                        font_size: bevy::text::FontSize::Px(16.0),
                        ..default()
                    },
                ));
            });
        });
}

#[derive(SystemParam)]
pub(super) struct Visuals<'w, 's> {
    roots: Query<'w, 's, &'static mut Visibility, With<Root>>,
    labels: Query<'w, 's, (&'static Label, &'static mut Text, &'static mut Node)>,
}

pub(super) fn update(
    race: Res<Race>,
    ui: Res<RaceUi>,
    prompts: Res<Prompts>,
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
    for (label, mut text, mut node) in &mut visuals.labels {
        if matches!(label, Label::Controls) {
            let display = if ui.page == PausePage::Controls {
                Display::Flex
            } else {
                Display::None
            };
            if node.display != display {
                node.display = display;
            }
        }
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
            Label::Controls => controls(&race, &camera, *prompts),
            Label::Hint => {
                if ui.page == PausePage::Controls {
                    format!("{} | Back", prompts.back())
                } else {
                    format!(
                        "{} | {}: resume",
                        prompts.navigation(false, "resume"),
                        prompts.action(crate::input::PromptAction::Pause)
                    )
                }
            }
        };
        text.set_if_neq(Text::new(value));
    }
}
fn controls(race: &Race, camera: &CameraSettings, prompts: Prompts) -> String {
    let selection = if race.local_wasted() {
        "Cycle viewed cars (including yours)"
    } else {
        "Navigation: route / nearest car / off"
    };
    format!(
        "{}\n\nCamera: {}\n{selection}",
        prompts.controls(),
        camera.label()
    )
}
