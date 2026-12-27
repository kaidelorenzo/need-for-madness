//! Pause backdrop and race information. Interactive buttons live in menu navigation.
use super::{AuxiliaryHud, CameraSettings, RaceHudLayer};
use crate::{
    input::{FixedInputIconText, InputIconFonts, PromptAction, Prompts},
    race::{Mode, PausePage, Race, RaceUi},
};
use bevy::{prelude::*, text::FontSource};

#[derive(Component)]
pub(super) enum Part {
    Backdrop,
    Page(PausePage),
    Mode(bool),
    Status(bool),
    ConnectionError,
    Prompt(Prompts),
    Camera,
}

pub(super) fn spawn(
    mut commands: Commands,
    hud: Single<Entity, With<RaceHudLayer>>,
    prompts: Res<Prompts>,
    fonts: Option<Res<InputIconFonts>>,
    camera: Res<CameraSettings>,
) {
    commands
        .spawn((
            ChildOf(*hud),
            Part::Backdrop,
            AuxiliaryHud,
            Visibility::Hidden,
            GlobalZIndex(40),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                ..default()
            },
            crate::menu::theme::panel(Color::srgba(0.01, 0.015, 0.025, 0.8)),
        ))
        .with_children(|root| {
            if let Some(fonts) = fonts.as_deref() {
                warm_shared_prompts(root, *prompts, fonts);
            }
            for page in [PausePage::Menu, PausePage::Controls] {
                root.spawn((
                    Part::Page(page),
                    Visibility::Hidden,
                    Node {
                        position_type: PositionType::Absolute,
                        width: percent(55),
                        max_width: px(760),
                        padding: UiRect::all(px(22)),
                        flex_direction: FlexDirection::Column,
                        row_gap: px(12),
                        ..default()
                    },
                ))
                .with_children(|panel| {
                    if page == PausePage::Controls {
                        panel.spawn(label("CONTROLS", 32.0));
                    } else {
                        panel.spawn(overlap()).with_children(|title| {
                            for (offline, text) in [(true, "PAUSED"), (false, "RACE MENU")] {
                                title.spawn((Part::Mode(offline), layer(), label(text, 32.0)));
                            }
                        });
                    }
                    panel.spawn(overlap()).with_children(|status| {
                        for (offline, text) in [
                            (true, "Race paused"),
                            (false, "Online race continues while this menu is open"),
                        ] {
                            status.spawn((Part::Status(offline), layer(), label(text, 18.0)));
                        }
                        status.spawn((Part::ConnectionError, layer(), label("", 18.0)));
                    });
                    if page == PausePage::Controls {
                        prompt_labels(
                            panel,
                            *prompts,
                            fonts.as_deref(),
                            Color::WHITE,
                            Prompts::controls,
                        );
                        panel.spawn((Part::Camera, label(&camera_hint(&camera, false), 16.0)));
                    }
                    prompt_labels(
                        panel,
                        *prompts,
                        fonts.as_deref(),
                        Color::srgb(0.75, 0.8, 0.9),
                        |style| {
                            if page == PausePage::Controls {
                                format!("{} | Back", style.back())
                            } else {
                                format!(
                                    "{} | {}: resume",
                                    style.navigation(false, "resume"),
                                    style.action(PromptAction::Pause),
                                )
                            }
                        },
                    );
                });
            }
        });
}

fn label(text: &str, size: f32) -> impl Bundle {
    (
        Text::new(text),
        TextFont::from_font_size(size),
        crate::menu::theme::text(Color::WHITE),
    )
}

fn prompt_labels(
    parent: &mut ChildSpawnerCommands,
    prompts: Prompts,
    fonts: Option<&InputIconFonts>,
    color: Color,
    text: impl Fn(Prompts) -> String,
) {
    parent.spawn(overlap()).with_children(|row| {
        for style in prompts.styles() {
            let font = fonts.map_or_else(FontSource::default, |fonts| fonts.source(style));
            row.spawn((
                Part::Prompt(style),
                layer(),
                Text::new(text(style)),
                TextFont {
                    font,
                    ..TextFont::from_font_size(16.0)
                },
                FixedInputIconText,
                crate::menu::theme::text(color),
            ));
        }
    });
}

fn warm_shared_prompts(
    parent: &mut ChildSpawnerCommands,
    prompts: Prompts,
    fonts: &InputIconFonts,
) {
    // The retained pages use 16 px text. Pause also exposes menu buttons and
    // can change the input device shown on the race compass in the same frame.
    parent
        .spawn((
            Visibility::Hidden,
            Node {
                position_type: PositionType::Absolute,
                flex_direction: FlexDirection::Column,
                ..default()
            },
        ))
        .with_children(|root| {
            for style in prompts.styles() {
                let back = style.badge(PromptAction::Back);
                let select = style.badge(PromptAction::Select);
                let navigation = style.action(PromptAction::Navigation);
                let font = fonts.source(style);
                for (text, size) in [
                    (
                        format!("Back {back} Resume {back} {select}"),
                        crate::menu::MENU_CAPTION_SIZE,
                    ),
                    (
                        super::navigation::caption_glyphs(&navigation),
                        super::navigation::CAPTION_SIZE,
                    ),
                ] {
                    root.spawn((
                        Text::new(text),
                        TextFont {
                            font: font.clone(),
                            ..TextFont::from_font_size(size)
                        },
                        FixedInputIconText,
                    ));
                }
            }
        });
}

fn camera_hint(camera: &CameraSettings, wasted: bool) -> String {
    let selection = if wasted {
        "Cycle viewed cars (including yours)"
    } else {
        "Navigation: route / nearest car / off"
    };
    format!("Camera: {}\n{selection}", camera.label())
}

// Overlapping cells keep every variant at its final width while hidden.
fn overlap() -> Node {
    Node {
        display: Display::Grid,
        grid_template_columns: vec![RepeatedGridTrack::flex(1, 1.0)],
        ..default()
    }
}

fn layer() -> (Visibility, Node) {
    (
        Visibility::Hidden,
        Node {
            grid_column: GridPlacement::start(1),
            grid_row: GridPlacement::start(1),
            ..default()
        },
    )
}

pub(super) fn update(
    race: Res<Race>,
    ui: Res<RaceUi>,
    prompts: Res<Prompts>,
    camera: Res<CameraSettings>,
    mut parts: Query<(&Part, &mut Visibility, Option<&mut Text>)>,
    lobby: Option<Res<crate::menu::LobbySession>>,
    settings: Option<Res<crate::menu::settings::Panel>>,
) {
    let page = if settings.as_ref().is_some_and(|s| s.open) {
        PausePage::Closed
    } else {
        ui.page
    };
    let offline = matches!(race.mode, Mode::Offline(_));
    let error = lobby.as_ref().and_then(|session| session.error());
    for (part, mut visibility, text) in &mut parts {
        let shown = match *part {
            Part::Backdrop => page != PausePage::Closed,
            Part::Page(own_page) => own_page == page,
            Part::Mode(own_mode) => own_mode == offline,
            Part::Status(own_mode) => error.is_none() && own_mode == offline,
            Part::ConnectionError => {
                if let (Some(error), Some(mut text)) = (error, text) {
                    text.set_if_neq(Text::new(format!(
                        "Lobby connection lost: {error}. Return to the main menu to reconnect.",
                    )));
                }
                error.is_some()
            }
            Part::Prompt(style) => prompts.same_style(style),
            Part::Camera => {
                if page == PausePage::Controls
                    && let Some(mut text) = text
                {
                    text.set_if_neq(Text::new(camera_hint(&camera, race.local_wasted())));
                }
                true
            }
        };
        visibility.set_if_neq(if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}
