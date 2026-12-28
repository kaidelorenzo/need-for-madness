//! Menu information; interactive controls are owned by navigation.
mod stats;
use super::{Page, PreviewStatus, Selection};
use crate::{content::CAR_LABELS, presentation::AuxiliaryHud, race::RacePhase};
use bevy::prelude::*;
#[cfg(test)]
pub(super) use stats::Fill;
pub(super) use stats::update as update_stats;

#[derive(Component)]
pub(super) struct Overlay;

pub(super) fn cover_preview(
    theme: Res<super::theme::Theme>,
    scene: Option<Res<super::preview::Scene>>,
    selection: Res<Selection>,
    graphics: Option<Res<crate::presentation::PreviewGraphics>>,
    mut overlay: Query<&mut BackgroundColor, With<Overlay>>,
) {
    let covered =
        graphics.is_some() || scene.is_none_or(|scene| scene.selection.stage != selection.stage);
    let color = if covered {
        theme.surface(PREVIEW_BACKGROUND)
    } else {
        Color::NONE
    };
    for mut background in &mut overlay {
        background.set_if_neq(BackgroundColor(color));
    }
}
#[derive(Component)]
pub(super) struct StageTip;
const GOLD: Color = Color::srgb(1.0, 0.78, 0.23);
pub(super) const PREVIEW_BACKGROUND: Color = Color::srgb(0.025, 0.035, 0.05);
#[derive(Component)]
pub(super) enum Label {
    Title,
    Context,
    Hint,
    Mode,
}
fn text(value: &str, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(value),
        TextFont {
            font_size: bevy::text::FontSize::Px(size),
            ..default()
        },
        super::theme::text(color),
    )
}
#[derive(Component)]
pub(super) struct PlayerList;

pub(super) fn spawn(mut commands: Commands) {
    commands
        .spawn((
            AuxiliaryHud,
            Overlay,
            BackgroundColor(PREVIEW_BACKGROUND),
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
                super::preview_boot::LoadingHeader,
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: px(6),
                    ..default()
                },
                super::theme::panel(Color::srgba(0.02, 0.03, 0.04, 0.65)),
            ))
            .with_children(|header| {
                header.spawn(text("NEED FOR MADNESS", 34.0, GOLD));
                header.spawn((Label::Mode, text("MAIN MENU", 14.0, Color::WHITE)));
            });
            root.spawn((
                Node {
                    width: percent(60),
                    padding: UiRect::all(px(22)),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(12),
                    border_radius: BorderRadius::all(px(10)),
                    ..default()
                },
                super::theme::panel(Color::srgba(0.025, 0.035, 0.05, 0.92)),
            ))
            .with_children(|panel| {
                panel.spawn((Label::Context, text("CHOOSE A TRACK", 14.0, GOLD)));
                panel.spawn((Label::Title, text("", 30.0, Color::WHITE)));
                panel.spawn((
                    PlayerList,
                    bevy::ui_widgets::ScrollArea,
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: px(6),
                        max_height: px(300),
                        overflow: Overflow::scroll_y(),
                        ..default()
                    },
                ));
                stats::spawn(panel);
                panel.spawn((StageTip, text("", 18.0, Color::srgb(0.9, 0.85, 0.65))));
                panel.spawn((
                    Label::Hint,
                    text(
                        "Left / Right: choose track   |   Choose a button to continue",
                        16.0,
                        Color::srgb(0.75, 0.8, 0.86),
                    ),
                ));
            });
        });
}
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Information<'w> {
    campaigns: Res<'w, super::campaign::Campaigns>,
    library: Res<'w, super::library::Library>,
    browser: Res<'w, super::browse::Browser>,
    prompts: Res<'w, crate::input::Prompts>,
    pool: Res<'w, super::opponents::Pool>,
}
pub(super) fn update_tips(
    (page, selection): (Res<Page>, Res<Selection>),
    network: Res<super::network::NetworkMenu>,
    information: Information,
    nearby: Res<super::nearby::Nearby>,
    focus: Res<bevy::input_focus::InputFocus>,
    controls: Query<(
        Entity,
        &super::navigation::Control,
        &bevy::picking::hover::Hovered,
    )>,
    mut tips: Query<&mut Text, (With<StageTip>, Without<Label>)>,
) {
    let Information {
        campaigns,
        library,
        browser,
        prompts,
        ..
    } = information;
    let empty = browser.empty(*page, &library, &campaigns, network.choice);
    let hovered = prompts
        .mouse()
        .then(|| controls.iter().find(|(_, _, hover)| hover.get()))
        .flatten();
    let focused = focus.get().and_then(|e| controls.get(e).ok());
    let host_help = hovered
        .or(focused)
        .and_then(|(_, control, _)| match control.intent {
            super::navigation::Intent::Menu(action) => super::nearby::host_help(action),
            _ => None,
        });
    for mut tip in &mut tips {
        tip.set_if_neq(Text::new(if *page == Page::NearbyHost {
            host_help.unwrap_or("Games you host here are visible to nearby players.")
        } else if *page == Page::NearbyDetails {
            nearby.selected.as_ref().map_or(
                "This game is no longer available.",
                super::nearby::Game::description,
            )
        } else if *page == Page::Tracks && !empty {
            campaigns
                .intro(network.choice, *selection, &library)
                .unwrap_or_else(|| super::tips::stage_tip(selection.stage))
        } else {
            ""
        }));
    }
}

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct MenuState<'w> {
    page: Res<'w, Page>,
    selection: Res<'w, Selection>,
    status: Res<'w, PreviewStatus>,
    preparing: Option<Res<'w, super::offline::Preparing>>,
    graphics: Option<Res<'w, crate::presentation::PreviewGraphics>>,
}

#[allow(
    clippy::too_many_lines,
    reason = "Keep the menu label presentation in one place"
)]
pub(super) fn update(
    menu: MenuState,
    mut texts: Query<(&Label, &mut Text, &mut TextFont)>,
    network: Res<super::network::NetworkMenu>,
    information: Information,
    nearby: Res<super::nearby::Nearby>,
    paint: Res<super::paint::Editor>,
    discovery: Res<super::discovery::Discovery>,
) {
    let MenuState {
        page,
        selection,
        status,
        preparing,
        graphics,
    } = menu;
    let loading_hint = || {
        const LOADING: &str = "Loading track preview...";
        graphics.as_ref().map_or_else(
            || LOADING.to_owned(),
            |preview| preview.0.loading_text(LOADING),
        )
    };
    let Information {
        campaigns,
        library,
        browser,
        prompts,
        pool,
    } = information;
    let empty = browser.empty(*page, &library, &campaigns, network.choice);
    let lock_reason = campaigns.lock_reason(network.choice, *selection, &library);
    let menu_error = network.error.as_ref().or(nearby.error.as_ref());
    for (label, mut value, mut font) in &mut texts {
        #[cfg(target_os = "linux")]
        if nearby.guest_action(*page, &network).is_some() {
            update_title_font(*page, label, &mut font);
            value.set_if_neq(Text::new(match label {
                Label::Mode => "BLUETOOTH".into(),
                Label::Context => "PAIRING REQUEST".into(),
                Label::Title => "Pair a guest device?".into(),
                Label::Hint => nearby.host_pairing.text().unwrap_or_default(),
            }));
            continue;
        }
        if !discovery.ready && matches!(label, Label::Hint) {
            value.set_if_neq(Text::new("Loading tracks, cars, and campaigns..."));
            continue;
        }
        if *page == Page::Home
            && matches!(*status, PreviewStatus::Loading)
            && matches!(label, Label::Hint)
        {
            value.set_if_neq(Text::new(loading_hint()));
            continue;
        }
        if network.operation_busy() && matches!(label, Label::Hint) {
            value.set_if_neq(Text::new("Preparing race content..."));
            continue;
        }
        if *page == Page::OpponentPool {
            value.set_if_neq(Text::new(pool_text(label, &pool, &library, *prompts)));
            continue;
        }

        if let Some(edition) = campaigns.reset {
            value.set_if_neq(Text::new(reset_text(
                campaigns.selected(edition),
                label,
                *prompts,
            )));
            continue;
        }
        update_title_font(*page, label, &mut font);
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
                "Choose a category with the menu buttons"
            }));
            continue;
        }
        if let Some(content) = nearby_text(*page, label, &nearby, &network) {
            value.set_if_neq(Text::new(content));
            continue;
        }
        if let Some(content) = lobby_text(
            *page,
            label,
            &network,
            &nearby,
            Some(library.stage_label(selection.stage)),
            *prompts,
        ) {
            if **value != content {
                **value = content;
            }
            continue;
        }
        let content = match label {
            Label::Title if empty => if *page == Page::Cars {
                "No custom cars found"
            } else {
                "No custom tracks found"
            }
            .into(),
            Label::Hint if empty => "Choose a category with the menu buttons".into(),
            Label::Title if *page == Page::Paint => paint.title(selection.paint),
            Label::Context if *page == Page::Paint => "CAR PAINT - RGB / HEX".into(),
            Label::Hint if *page == Page::Paint => network.error.clone().unwrap_or_else(|| {
                "Enter #RRGGBB or adjust RGB. Colors apply immediately for this session.".into()
            }),
            Label::Title if *page == Page::Controls => prompts.controls(),
            Label::Context if *page == Page::Controls => "CONTROLS".into(),
            Label::Mode => mode_label(&campaigns, &network),
            Label::Hint if campaigns.error.is_some() => {
                format!("Progress save: {}", campaigns.error.as_deref().unwrap())
            }
            Label::Hint if menu_error.is_some() => menu_error.unwrap().clone(),
            Label::Hint if lock_reason.is_some() => lock_reason.clone().unwrap(),
            Label::Title if *page == Page::Cars => library.car_label(selection.car).into(),
            Label::Title => library.stage_label(selection.stage).into(),
            Label::Context => with_readiness(
                browser.context(*page, *selection, &library, &campaigns, network.choice),
                *page,
                network.lobby.as_ref().and_then(|l| l.view()),
            ),
            Label::Hint if *page == Page::Starting && preparing.is_some() => {
                format!(
                    "Preparing race... | {}",
                    prompts.navigation(false, "cancel")
                )
            }
            Label::Hint if *page == Page::Starting => "Heading to the starting grid...".into(),
            Label::Hint if matches!(*status, PreviewStatus::Failed(_)) => {
                let PreviewStatus::Failed(error) = &*status else {
                    unreachable!()
                };
                format!("{error} - choose another selection to retry")
            }
            Label::Hint if matches!(*status, PreviewStatus::Loading) => loading_hint(),
            Label::Hint => navigation_hint(*page, *prompts),
        };
        if **value != content {
            **value = content;
        }
    }
}

fn pool_text(
    label: &Label,
    pool: &super::opponents::Pool,
    library: &super::library::Library,
    prompts: crate::input::Prompts,
) -> String {
    match label {
        Label::Title => "Opponent cars".into(),
        Label::Context if pool.count(library) == 0 => "No bots — solo race".into(),
        Label::Context => format!(
            "{} models enabled | Smaller pools repeat models",
            pool.count(library)
        ),
        Label::Hint => format!(
            "{}: toggle | {}: back | No enabled cars means a solo race",
            prompts.select(),
            prompts.back()
        ),
        Label::Mode => "FREEPLAY".into(),
    }
}

fn title_font_size(page: Page) -> bevy::text::FontSize {
    bevy::text::FontSize::Px(match page {
        Page::Controls => 16.0,
        Page::Lobby => 18.0,
        _ => 30.0,
    })
}

fn with_readiness(context: String, page: Page, view: Option<&nfm_net::lobby::View>) -> String {
    if page == Page::Cars
        && let Some(view) = view
    {
        format!(
            "{context} | {}/{} ready",
            view.members.iter().filter(|m| m.ready).count(),
            view.members.len()
        )
    } else {
        context
    }
}

fn reset_text(
    campaign: Option<&nfm_content::campaign::Campaign>,
    label: &Label,
    prompts: crate::input::Prompts,
) -> String {
    let name = campaign.map_or("Campaign", |c| c.name.as_str());
    match label {
        Label::Title => format!("Reset {name} progress?"),
        Label::Hint => format!(
            "Choose Reset campaign to confirm | {}: cancel",
            prompts.back()
        ),
        _ => String::new(),
    }
}

fn navigation_hint(page: Page, prompts: crate::input::Prompts) -> String {
    prompts.navigation(
        matches!(page, Page::Cars | Page::Tracks | Page::Lobby),
        "back",
    )
}

fn mode_label(
    campaigns: &super::campaign::Campaigns,
    network: &super::network::NetworkMenu,
) -> String {
    if network.lobby.is_some() {
        return network.choice.label().into();
    }
    if let Some(edition) = campaigns.selected(network.choice) {
        let campaign = network.choice.is_campaign();
        format!(
            "{} {} | {}/{} stages cleared | {}",
            if campaign {
                "CAMPAIGN"
            } else {
                "FREEPLAY PRESET"
            },
            edition.name,
            campaigns.progress.completed_campaign(edition),
            edition.stages.len(),
            if campaign {
                "Campaign progress"
            } else {
                "Practice preset"
            }
        )
    } else {
        "FREEPLAY".into()
    }
}

fn lobby_text(
    page: Page,
    label: &Label,
    network: &super::network::NetworkMenu,
    nearby: &super::nearby::Nearby,
    title: Option<&str>,
    prompts: crate::input::Prompts,
) -> Option<String> {
    let content = match page {
        page if page.is_navigation() => match label {
            Label::Mode => match page {
                Page::Home => "MAIN MENU",
                Page::Singleplayer => "SINGLEPLAYER",
                Page::Multiplayer => "MULTIPLAYER",
                _ => network
                    .choice
                    .selected(Page::Multiplayer)
                    .option_label(Page::Multiplayer),
            }
            .into(),
            Label::Context => match page {
                Page::Home => "CHOOSE HOW TO PLAY",
                Page::Singleplayer => "CHOOSE A MODE",
                Page::Multiplayer => "CHOOSE A CONNECTION TYPE",
                _ => "JOIN OR HOST A LOBBY",
            }
            .into(),
            Label::Title => match page {
                Page::Home => "Choose how to play",
                Page::Singleplayer => "Campaigns and free racing",
                Page::Multiplayer => "Race with friends",
                _ => "Join a lobby or host a game",
            }
            .into(),
            Label::Hint => network.error.clone().unwrap_or_else(|| {
                prompts.navigation(false, if page == Page::Home { "quit" } else { "back" })
            }),
        },
        Page::RoomDetails => room_role_text(label, network),
        Page::Rooms => match label {
            Label::Mode => "SERVER ROOMS".into(),
            Label::Context => format!("Server: {}", network.address),
            Label::Title if network.directory.is_none() && network.error.is_some() => {
                "Unable to connect to server".into()
            }
            Label::Title => if network
                .directory
                .as_ref()
                .is_some_and(nfm_net::rooms::Client::connected)
            {
                "Host a room or join a room"
            } else {
                "Connecting to server..."
            }
            .into(),
            Label::Hint => network.error.clone().unwrap_or_else(|| {
                if network
                    .directory
                    .as_ref()
                    .is_some_and(|d| d.connected() && d.rooms.is_empty())
                {
                    "No public rooms - host a room or enter a key".into()
                } else {
                    prompts.navigation(false, "back")
                }
            }),
        },
        Page::HostRoom | Page::RoomKey => room_entry_text(page, label, network),
        Page::Address => match label {
            Label::Mode => network.choice.label().into(),
            Label::Context => if network.choice == super::network::Choice::Server {
                "SEPARATE SERVER - DEFAULT PORT 3456"
            } else {
                "JOIN A PEER LOBBY - DEFAULT PORT 7000"
            }
            .into(),
            Label::Title => if network.choice == super::network::Choice::Server {
                "Join a server"
            } else {
                "Join a lobby"
            }
            .into(),
            Label::Hint => address_hint(network, prompts),
        },
        Page::Timing(timing) => match label {
            Label::Mode => "SIMULATION".into(),
            Label::Context => "DEFAULT FOR NEW RACES".into(),
            Label::Title => timing.title().into(),
            Label::Hint => network
                .error
                .clone()
                .unwrap_or_else(|| timing.hint().into()),
        },
        Page::Nickname => match label {
            Label::Mode => "PLAYER IDENTITY".into(),
            Label::Context => "NICKNAME - EMPTY USES AN AUTOMATIC PLAYER NAME".into(),
            Label::Title => "Choose a nickname".into(),
            Label::Hint => network.error.clone().unwrap_or_else(|| {
                format!(
                    "Up to 24 characters | {}",
                    prompts.navigation(false, "cancel")
                )
            }),
        },
        Page::Lobby => room_text(label, network, nearby, title, prompts),
        _ => return None,
    };
    Some(content)
}
fn address_hint(network: &super::network::NetworkMenu, prompts: crate::input::Prompts) -> String {
    network.error.clone().unwrap_or_else(|| {
        let message = if network.connecting() {
            "Connecting..."
        } else if network.address.trim().is_empty() {
            "Enter a hostname or IP address to enable Connect"
        } else if !network.can_join() {
            "Use a hostname, IPv4, or [IPv6]:port (port 1..65535)"
        } else {
            "Ready to connect"
        };
        format!("{message} | {}", prompts.navigation(false, "cancel"))
    })
}

fn room_role_text(label: &Label, network: &super::network::NetworkMenu) -> String {
    match label {
        Label::Mode => "SELECT ROOM ROLE".into(),
        Label::Context => "JOIN OR SPECTATE".into(),
        Label::Title => network
            .selected_room
            .and_then(|id| network.room(id))
            .map_or_else(
                || "Room no longer available".into(),
                |room| {
                    format!(
                        "Room {:08X} ({}/{})",
                        room.id & u64::from(u32::MAX),
                        room.players,
                        room.capacity
                    )
                },
            ),
        Label::Hint => network.error.clone().unwrap_or_default(),
    }
}

fn room_entry_text(page: Page, label: &Label, network: &super::network::NetworkMenu) -> String {
    match label {
        Label::Mode => "SERVER ROOMS".into(),
        Label::Context => format!("Server: {}", network.address),
        Label::Title => if page == Page::HostRoom {
            "Host a room"
        } else {
            "Enter room key"
        }
        .into(),
        Label::Hint => network.error.clone().unwrap_or_else(|| {
            if page == Page::HostRoom {
                "Unlisted rooms can only be found using their key. Every room has a key.".into()
            } else {
                "Ask the room host for their 32-character key.".into()
            }
        }),
    }
}

fn room_text(
    label: &Label,
    network: &super::network::NetworkMenu,
    nearby: &super::nearby::Nearby,
    title: Option<&str>,
    prompts: crate::input::Prompts,
) -> String {
    if matches!(label, Label::Hint | Label::Title)
        && network
            .lobby
            .as_ref()
            .is_some_and(nfm_net::lobby::Lobby::transferring)
    {
        return "Moving room to another server...".into();
    }
    if matches!(label, Label::Hint | Label::Title)
        && network
            .lobby
            .as_ref()
            .is_some_and(nfm_net::lobby::Lobby::recovering)
    {
        return "Recovering room · waiting for player majority".into();
    }
    match label {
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
                    "{} | {} drivers + {} bots / {} racers | {} spectators | {} Hz | Laps: {}",
                    title.unwrap_or("Track"),
                    v.members.len(),
                    v.bot_count(),
                    v.settings.capacity.get(),
                    v.spectators.len(),
                    v.settings.tick_hz,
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
            |_| "Players".into(),
        ),
        Label::Hint => {
            if network.loading_content() && network.error.is_none() {
                return "Preparing race content...".into();
            }
            let transport = network
                .lobby
                .as_ref()
                .and_then(|l| nearby.lobby_transport(l))
                .map_or_else(String::new, |label| format!("{label} | "));
            let controls = prompts.navigation(false, "leave");
            let error = network.error.clone().or_else(|| {
                network
                    .lobby
                    .as_ref()
                    .and_then(|l| nearby.lobby_radio_notice(l))
            });
            format!(
                "{}{}{}",
                error.map_or_else(String::new, |e| format!("{e}\n")),
                network
                    .lobby
                    .as_ref()
                    .and_then(|l| l.view())
                    .and_then(|v| v.room_key.as_ref())
                    .map_or(transport.clone(), |key| format!(
                        "Room key: {key}\n{transport}"
                    )),
                controls
            )
        }
    }
}

pub(super) fn player_label(
    m: &nfm_net::lobby::Member,
    index: usize,
    local: bool,
    owner: u64,
) -> String {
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

    format!(
        "{}{}{} - {} - {}",
        name,
        if local { " (you)" } else { "" },
        if m.id == owner { " [host]" } else { "" },
        car,
        if m.ready { "READY" } else { "not ready" }
    )
}

fn nearby_text(
    page: Page,
    label: &Label,
    nearby: &super::nearby::Nearby,
    network: &super::network::NetworkMenu,
) -> Option<String> {
    #[cfg(target_os = "linux")]
    if network.error.is_none()
        && matches!(page, Page::Lobby | Page::Nearby)
        && matches!(label, Label::Hint)
        && let Some(notice) = nearby.direct.notice()
    {
        return Some(notice);
    }
    if !page.is_nearby() {
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        if page == Page::Lobby && matches!(label, Label::Hint) {
            return nearby.hotspot.host_notice();
        }
        return None;
    }
    Some(match label {
        Label::Context if page == Page::NearbyDetails => nearby.selected.as_ref().map_or_else(
            || "NEARBY GAME".into(),
            |game| {
                format!(
                    "{} - {}/{} players - {}",
                    game.transport_label(),
                    game.info.players,
                    game.info.capacity,
                    if game.info.racing {
                        "Race in progress"
                    } else {
                        "In lobby"
                    }
                )
            },
        ),
        Label::Context if page == Page::NearbyConnecting && network.error.is_none() => {
            nearby.pairing.seconds_left().map_or_else(
                || "NEARBY GAMES".into(),
                |seconds| format!("BLUETOOTH SETUP  •  {seconds}s left"),
            )
        }
        Label::Context => "NEARBY GAMES".into(),
        Label::Title if page == Page::NearbyConnecting && network.error.is_some() => {
            "Could not connect".into()
        }
        Label::Title if page == Page::NearbyConnecting && nearby.pairing.prompt().is_some() => {
            "Pair over Bluetooth".into()
        }
        Label::Hint
            if page == Page::NearbyConnecting
                && network.error.is_none()
                && nearby.pairing.prompt().is_some() =>
        {
            nearby.pairing.text().unwrap_or_default()
        }
        Label::Title if page == Page::NearbyConnecting => "Connecting to nearby game...".into(),
        Label::Title if page == Page::NearbyHost => "Host a public nearby game".into(),
        Label::Title if page == Page::NearbyDetails => nearby
            .selected
            .as_ref()
            .map_or("Game unavailable", |g| g.info.title.as_str())
            .into(),
        Label::Title if nearby.games.is_empty() => "Looking for nearby games...".into(),
        Label::Title => "Nearby games".into(),
        Label::Hint => network
            .error
            .as_deref()
            .or(nearby.error.as_deref())
            .unwrap_or_else(|| {
                if page == Page::NearbyConnecting {
                    nearby.connection_status()
                } else if page == Page::NearbyHost {
                    "Choose a connection. The game handles discovery and setup."
                } else {
                    "No internet required. Private rooms are not listed."
                }
            })
            .into(),
        Label::Mode => "MULTIPLAYER".into(),
    })
}

fn update_title_font(page: Page, label: &Label, font: &mut TextFont) {
    if matches!(label, Label::Title) {
        let size = title_font_size(page);
        if font.font_size != size {
            font.font_size = size;
        }
    }
}
