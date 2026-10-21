//! Keyboard shortcuts and a passive menu overlay.
use super::{Page, PreviewStatus, Selection, preview::Scene};
use crate::{content::CAR_LABELS, presentation::AuxiliaryHud, race::RacePhase};
use bevy::prelude::*;

#[derive(Component)]
pub(super) struct Overlay;
#[derive(Component)]
pub(super) struct StageTip;
const GOLD: Color = Color::srgb(1.0, 0.78, 0.23);
#[derive(Component)]
pub(super) enum Label {
    Title,
    Context,
    Hint,
    Mode,
    Stats,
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
pub(super) fn spawn(mut commands: Commands) {
    commands
        .spawn((
            AuxiliaryHud,
            Overlay,
            BackgroundColor(Color::NONE),
            DespawnOnExit(RacePhase::Menu),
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
                header.spawn((Label::Mode, text("MAIN MENU", 14.0, Color::WHITE)));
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
                panel.spawn((Label::Title, text("Loading preview...", 30.0, Color::WHITE)));
                panel.spawn((Label::Stats, text("", 16.0, Color::WHITE)));
                panel.spawn((StageTip, text("", 18.0, Color::srgb(0.9, 0.85, 0.65))));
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
pub(super) use super::input::read as input;
pub(super) fn update(
    menu: (Res<Page>, Res<Selection>, Res<PreviewStatus>),
    scene: Option<Res<Scene>>,
    controller: Res<crate::input::ControllerInput>,
    mut texts: Query<(&Label, &mut Text, &mut TextFont)>,
    network: Res<super::network::NetworkMenu>,
    mut tips: Query<&mut Text, (With<StageTip>, Without<Label>)>,
    information: (
        Res<super::campaign::Campaigns>,
        Res<super::library::Library>,
        Res<super::browse::Browser>,
    ),
) {
    let (page, selection, status) = menu;
    let (campaigns, library, browser) = information;
    let empty = browser.empty(*page, &library, &campaigns, network.choice);
    for mut tip in &mut tips {
        tip.set_if_neq(Text::new(if *page == Page::Tracks && !empty {
            super::tips::stage_tip(selection.stage)
        } else {
            ""
        }));
    }
    for (label, mut value, mut font) in &mut texts {
        if let Some(edition) = campaigns.reset {
            value.set_if_neq(Text::new(reset_text(edition, label)));
            continue;
        }
        if matches!(label, Label::Title) {
            let size = bevy::text::FontSize::Px(if *page == Page::Lobby { 18.0 } else { 30.0 });
            if font.font_size != size {
                font.font_size = size;
            }
        }
        if *page == Page::Lobby && matches!(label, Label::Mode) {
            value.set_if_neq(Text::new(format!(
                "{} / {}",
                network.choice.label(),
                browser.label(*page, network.choice)
            )));
            continue;
        }
        if *page == Page::Lobby && empty && matches!(label, Label::Context | Label::Hint) {
            value.set_if_neq(Text::new(if matches!(label, Label::Context) {
                "No custom tracks found"
            } else {
                "Up/Down: category | Esc: leave"
            }));
            continue;
        }
        if let Some(content) = lobby_text(*page, label, &network, scene.as_deref()) {
            if **value != content {
                **value = content;
            }
            continue;
        }
        let content = match label {
            Label::Stats if empty => String::new(),
            Label::Title if empty => if *page == Page::Cars {
                "No custom cars found"
            } else {
                "No custom tracks found"
            }
            .into(),
            Label::Hint if empty => "Up/Down: category | Esc: back".into(),
            Label::Hint if browser.error.is_some() => {
                format!("Selection save: {}", browser.error.as_deref().unwrap())
            }
            Label::Stats if *page == Page::Cars => ratings(&library, selection.car),
            Label::Stats => String::new(),
            Label::Mode => mode_label(&campaigns, &network),
            Label::Hint if campaigns.error.is_some() => {
                format!("Progress save: {}", campaigns.error.as_deref().unwrap())
            }
            Label::Hint if network.error.is_some() => network.error.clone().unwrap(),
            Label::Title if matches!(*status, PreviewStatus::Loading) => {
                if *page == Page::Cars {
                    format!("{} - Loading preview...", library.cars[selection.car].label)
                } else {
                    format!("Track {} - Loading preview...", selection.stage + 1)
                }
            }
            Label::Title if matches!(*status, PreviewStatus::Failed(_)) => {
                "Preview unavailable".into()
            }
            Label::Title if *page == Page::Cars => library.cars[selection.car].label.clone(),
            Label::Title => scene
                .as_ref()
                .map_or_else(String::new, |scene| scene.title.clone()),
            Label::Context => {
                browser.context(*page, *selection, &library, &campaigns, network.choice)
            }
            Label::Hint if *page == Page::Starting => "Heading to the starting grid...".into(),
            Label::Hint if matches!(*status, PreviewStatus::Failed(_)) => {
                let PreviewStatus::Failed(error) = &*status else {
                    unreachable!()
                };
                format!("{error} - choose another selection to retry")
            }
            Label::Hint => {
                navigation_hint(*page, controller.connected, network.lobby.is_some()).into()
            }
        };
        let content = if network.choice.edition().is_some() && matches!(label, Label::Hint) {
            content.replace("Up/Down: category | ", "")
        } else {
            content
        };
        if **value != content {
            **value = content;
        }
    }
}

fn reset_text(edition: nfm_content::campaign::Edition, label: &Label) -> String {
    match label {
        Label::Title => format!("Reset {} progress?", edition.label()),
        Label::Hint => "Enter: reset this campaign | Esc: cancel".into(),
        _ => String::new(),
    }
}

fn navigation_hint(page: Page, controller: bool, lobby: bool) -> &'static str {
    match (page == Page::Cars, controller, lobby) {
        (true, true, true) => {
            "D-pad L/R: car | Up/Down: category | R bumper: paint | Bottom/Start: ready/start | Right: back"
        }
        (true, true, false) => {
            "D-pad L/R: car | Up/Down: category | R bumper: paint | Bottom/Start: race | Right: back"
        }
        (false, true, _) => {
            "D-pad L/R: track | Up/Down: category | Left button: car | Bottom/Start: race | Right: back"
        }
        (true, false, true) => {
            "Left/Right: car | Up/Down: category | P: paint | F2: nickname | Enter: ready/start | Esc: back"
        }
        (true, false, false) => {
            "Left/Right: car | Up/Down: category | P: paint | F2: nickname | Enter: start | Esc: back"
        }
        (false, false, _) => {
            "Left/Right: track | Up/Down: category | C: car | Enter: start | F4: settings | Esc: menu"
        }
    }
}

fn ratings(library: &super::library::Library, car: usize) -> String {
    let r = nfm_content::ratings::Ratings::from_spec(
        library.cars[car].spec.expect("validated car entry"),
    );
    format!(
        "SPEED {:.0}   ACCELERATION {:.0}   HANDLING {:.0}\nSTUNTS {:.0}   STRENGTH {:.0}   ENDURANCE {:.0}  (ratings / 100)",
        r.speed, r.acceleration, r.handling, r.stunts, r.strength, r.endurance
    )
}

fn mode_label(
    campaigns: &super::campaign::Campaigns,
    network: &super::network::NetworkMenu,
) -> String {
    if network.lobby.is_some() {
        return network.choice.label().into();
    }
    if let Some(edition) = campaigns.edition(network.choice) {
        let campaign = network.choice.edition().is_some();
        format!(
            "{} {} | {}/{} stages cleared | {}",
            if campaign {
                "CAMPAIGN"
            } else {
                "FREEPLAY PRESET"
            },
            edition.label(),
            campaigns.progress.completed(edition),
            edition.len(),
            if campaign {
                "Delete: reset progress"
            } else {
                "F3: change preset"
            }
        )
    } else {
        "FREEPLAY | F3: random / NFM1 / NFM2 race presets".into()
    }
}

fn lobby_text(
    page: Page,
    label: &Label,
    network: &super::network::NetworkMenu,
    scene: Option<&Scene>,
) -> Option<String> {
    use super::network::Choice;
    if matches!(label, Label::Stats) {
        return matches!(
            page,
            Page::Home | Page::Address | Page::Nickname | Page::Lobby
        )
        .then(String::new);
    }
    let content = match page {
        Page::Home => match label {
            Label::Stats => String::new(),
            Label::Mode => "MAIN MENU".into(),
            Label::Context => "CHOOSE HOW TO PLAY".into(),
            Label::Title => Choice::ALL
                .iter()
                .map(|choice| {
                    format!(
                        "{} {}",
                        if *choice == network.choice { ">" } else { " " },
                        choice.label()
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"),
            Label::Hint => {
                "Up/Down: choose | Enter: continue | F4 / L bumper: settings | Esc: quit".into()
            }
        },
        Page::Address => match label {
            Label::Stats => String::new(),
            Label::Mode => network.choice.label().into(),
            Label::Context => {
                if network.choice.hosting() {
                    "HOST ADDRESS - EMPTY USES PORT 7000".into()
                } else {
                    "HOST IP ADDRESS - OPTIONAL :PORT".into()
                }
            }
            Label::Title => format!("{}|", network.address),
            Label::Hint => network
                .error
                .clone()
                .unwrap_or_else(|| "Type an address | Enter: connect | Esc: back".into()),
        },
        Page::Nickname => match label {
            Label::Stats => String::new(),
            Label::Mode => "PLAYER IDENTITY".into(),
            Label::Context => "NICKNAME - EMPTY USES AN AUTOMATIC PLAYER NAME".into(),
            Label::Title => format!("{}|", network.nickname),
            Label::Hint => network
                .error
                .clone()
                .unwrap_or_else(|| "Up to 24 characters | Enter: save | Esc: cancel".into()),
        },
        Page::Lobby => room_text(label, network, scene),
        _ => return None,
    };
    Some(content)
}

fn room_text(
    label: &Label,
    network: &super::network::NetworkMenu,
    scene: Option<&Scene>,
) -> String {
    match label {
        Label::Stats => String::new(),
        Label::Mode => network.choice.label().into(),
        Label::Context => network.lobby.as_ref().and_then(|l| l.view()).map_or_else(
            || {
                if network.launch.is_some() {
                    "PREPARING RACE".into()
                } else {
                    "CONNECTING".into()
                }
            },
            |v| {
                format!(
                    "{} | {}/{} players | {} bots | Laps: {}",
                    scene
                        .filter(|s| s.selection.stage + 1 == usize::from(v.settings.stage))
                        .map_or("Loading preview...", |s| s.title.as_str()),
                    v.members.len(),
                    v.settings.capacity.get(),
                    v.settings.bots,
                    v.settings
                        .laps
                        .map_or_else(|| "track default".into(), |n| n.to_string())
                )
            },
        ),
        Label::Title => network.lobby.as_ref().and_then(|l| l.view()).map_or_else(
            || {
                network.error.clone().unwrap_or_else(|| {
                    if network.launch.is_some() {
                        "Loading race preview...".into()
                    } else {
                        "Connecting to host...".into()
                    }
                })
            },
            |view| {
                view.members
                    .iter()
                    .enumerate()
                    .map(|(index, m)| {
                        let car = m
                            .selection
                            .car
                            .as_deref()
                            .and_then(|key| {
                                nfm_sim::catalog::CAR_NAMES
                                    .iter()
                                    .position(|name| *name == key)
                            })
                            .map_or("Car", |i| CAR_LABELS[i]);
                        let fallback = format!("Player {}", index + 1);
                        let name = m.selection.nickname.as_deref().unwrap_or(&fallback);
                        let local = network.lobby.as_ref().is_some_and(|l| l.local_id() == m.id);
                        format!(
                            "{}{}{} - {} - {}",
                            name,
                            if local { " (you)" } else { "" },
                            if index == 0 { " [host]" } else { "" },
                            car,
                            if m.ready { "READY" } else { "not ready" }
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            },
        ),
        Label::Hint => {
            let host = network
                .lobby
                .as_ref()
                .is_some_and(nfm_net::lobby::Lobby::is_host);
            let address = network
                .lobby
                .as_ref()
                .and_then(|l| l.local_addr().ok())
                .map_or_else(String::new, |a| format!("Local port {} | ", a.port()));
            let controls = if host {
                "Left/Right: track | Up/Down: category | B: bots | L: laps | H: capacity | C: car | F4: settings | R: ready | Enter: start | Esc: leave"
            } else {
                "C: car | F2: nickname | F4: settings | R/Enter: ready | Esc: leave"
            };
            format!(
                "{}{}{}",
                network
                    .error
                    .as_ref()
                    .map_or_else(String::new, |e| format!("{e}\n")),
                address,
                controls
            )
        }
    }
}
