//! Menu actions are shared by native Bevy buttons, keyboard, and controllers.
use super::{
    Action, Page,
    campaign::Campaigns,
    network::{Choice, NetworkMenu},
    settings,
};
use bevy::{
    input_focus::{
        FocusCause, FocusGained, InputFocus, InputFocusPlugin,
        directional_navigation::{DirectionalNavigationMap, DirectionalNavigationPlugin},
        tab_navigation::TabIndex,
    },
    math::CompassOctant,
    picking::hover::Hovered,
    prelude::*,
    ui::{InteractionDisabled, Pressed},
    ui_widgets::{Activate, Button, ButtonPlugin, ScrollArea, ScrollAreaPlugin, ScrollIntoView},
};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Intent {
    Menu(Action),
    Choose(Choice),
    Settings,
    Setting(settings::Row, bool),
    CloseSettings,
    Entry,
    Pause(crate::race::PauseChoice),
    PauseBack,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum View {
    Screen(Page),
    Settings,
    Reset,
    Pause(crate::race::PausePage),
}
#[derive(Clone, Debug, PartialEq)]
struct Spec {
    label: String,
    intent: Intent,
    enabled: bool,
    back: bool,
    player: Option<String>,
}
impl Spec {
    fn new(label: impl Into<String>, intent: Intent) -> Self {
        Self {
            label: label.into(),
            intent,
            enabled: true,
            back: false,
            player: None,
        }
    }
    fn back(label: &str, intent: Intent) -> Self {
        Self {
            back: true,
            ..Self::new(label, intent)
        }
    }
}
#[derive(Component)]
struct Root;
#[derive(Component)]
pub(super) struct Control {
    pub intent: Intent,
    view: View,
    pub enabled: bool,
    pub back: bool,
}
#[derive(Message)]
pub(super) struct Press(pub Entity);
#[derive(Resource, Default)]
struct Layout {
    view: Option<View>,
    specs: Vec<Spec>,
}

pub(super) fn install(app: &mut App) {
    crate::clipboard::install(app);
    super::text_entry::install(app);
    if !app.is_plugin_added::<InputFocusPlugin>() {
        app.add_plugins(InputFocusPlugin);
    }
    if !app.is_plugin_added::<ButtonPlugin>() {
        app.add_plugins(ButtonPlugin);
    }
    if !app.is_plugin_added::<ScrollAreaPlugin>() {
        app.add_plugins(ScrollAreaPlugin);
    }
    app.add_observer(|event: On<FocusGained>, mut commands: Commands| {
        commands.trigger(ScrollIntoView {
            entity: event.entity,
        });
    });
    app.add_plugins(DirectionalNavigationPlugin)
        .init_resource::<Layout>()
        .add_message::<Press>()
        .add_observer(activated)
        .add_systems(Startup, spawn)
        .add_systems(
            Update,
            (super::input::read, dispatch)
                .chain()
                .after(crate::race::handle_controls)
                .before(super::actions::apply)
                .before(settings::input),
        )
        .add_systems(
            Update,
            (sync, style, entry_style, captions)
                .chain()
                .after(super::actions::apply)
                .after(settings::input)
                .before(super::ui::update),
        );
}
fn spawn(mut commands: Commands) {
    commands.spawn((
        Root,
        ScrollArea,
        crate::presentation::AuxiliaryHud,
        GlobalZIndex(80),
        Node {
            position_type: PositionType::Absolute,
            right: px(28),
            top: px(72),
            bottom: px(16),
            // Leave room for activation hints without wrapping the focused label.
            width: px(340),
            flex_direction: FlexDirection::Column,
            row_gap: px(4),
            overflow: Overflow::scroll_y(),
            ..default()
        },
    ));
}
fn activated(event: On<Activate>, mut presses: MessageWriter<Press>) {
    presses.write(Press(event.entity));
}

#[derive(bevy::ecs::system::SystemParam)]
struct Context<'w> {
    race_defaults: Res<'w, super::Defaults>,
    page: Option<Res<'w, Page>>,
    network: Option<Res<'w, NetworkMenu>>,
    campaigns: Res<'w, Campaigns>,
    panel: Res<'w, settings::Panel>,
    values: Res<'w, settings::Values>,
    race: Option<Res<'w, crate::race::Race>>,
    pause: Res<'w, crate::race::RaceUi>,
    session: Option<Res<'w, super::LobbySession>>,
    browser: Res<'w, super::browse::Browser>,
    library: Res<'w, super::library::Library>,
    selection: Option<Res<'w, super::Selection>>,
    last_lobby: Res<'w, super::rejoin::LastLobby>,
    paint: Res<'w, super::paint::Editor>,
    pool: Res<'w, super::opponents::Pool>,
    scene: Option<Res<'w, super::preview::Scene>>,
}
impl Context<'_> {
    fn view(&self) -> Option<View> {
        if self.panel.open {
            Some(View::Settings)
        } else if self.page.is_some() && self.campaigns.reset.is_some() {
            Some(View::Reset)
        } else {
            self.page
                .as_deref()
                .copied()
                .filter(|page| *page != Page::Starting)
                .map(View::Screen)
                .or_else(|| self.pause.is_open().then_some(View::Pause(self.pause.page)))
        }
    }
    fn specs(&self) -> Vec<Spec> {
        let Some(view) = self.view() else {
            return Vec::new();
        };
        if let View::Pause(page) = view {
            let mut specs = pause_specs(page, self.session.as_ref().is_some_and(|l| l.is_host()));
            if self.race.as_ref().is_some_and(|r| r.is_spectator()) {
                specs.retain(|s| s.intent != Intent::Pause(crate::race::PauseChoice::Restart));
            }
            return specs;
        }
        if view == View::Settings {
            return self.settings();
        }
        let back = Spec::back("Back", Intent::Menu(Action::Back));
        if view == View::Reset {
            return vec![
                Spec::new("Reset campaign progress", Intent::Menu(Action::Confirm)),
                Spec::back("Cancel", Intent::Menu(Action::Back)),
            ];
        }
        let (Some(page), Some(network)) = (self.page.as_deref(), self.network.as_deref()) else {
            return Vec::new();
        };
        if page.is_navigation() {
            let mut specs: Vec<_> = Choice::options(*page, network.choice)
                .iter()
                .map(|choice| Spec::new(choice.option_label(*page), Intent::Choose(*choice)))
                .collect();
            if *page == Page::Singleplayer {
                for (index, campaign) in self.campaigns.custom.iter().enumerate() {
                    specs.push(Spec::new(
                        &campaign.name,
                        Intent::Choose(Choice::CustomCampaign(index)),
                    ));
                }
            }
            if *page == Page::Home {
                specs.push(Spec::new("Settings", Intent::Settings));
                specs.push(Spec::new("Controls", Intent::Menu(Action::Controls)));
                specs.push(Spec::back("Quit", Intent::Menu(Action::Back)));
            } else {
                specs.push(back);
            }
            return specs;
        }
        if *page == Page::HostRoom {
            let mut create = Spec::new("Create room", Intent::Menu(Action::CreateRoom));
            create.enabled = network
                .directory
                .as_ref()
                .is_some_and(|d| d.connected() && !d.pending());
            return vec![visibility_spec(network.listed), create, back];
        }
        if *page == Page::RoomDetails {
            return selected_room_specs(network);
        }
        if *page == Page::Rooms {
            return room_specs(network);
        }
        if *page == Page::OpponentPool {
            return self.pool_specs(back);
        }
        if *page == Page::Paint {
            return self.paint_specs();
        }
        if page.accepts_text() {
            return text_specs(*page, network);
        }
        if *page == Page::Controls {
            return vec![back];
        }
        self.browser(*page, network, back)
    }
    fn pool_specs(&self, back: Spec) -> Vec<Spec> {
        let mut specs = vec![
            Spec::new("Enable all", Intent::Menu(Action::AllOpponents(true))),
            Spec::new(
                "Disable all (solo)",
                Intent::Menu(Action::AllOpponents(false)),
            ),
        ];
        specs.extend(
            self.library
                .cars
                .iter()
                .enumerate()
                .filter(|(_, e)| e.path.is_none())
                .map(|(index, entry)| {
                    Spec::new(
                        format!(
                            "{}: {}",
                            entry.label,
                            if self.pool.enabled(&entry.key) {
                                "On"
                            } else {
                                "Off"
                            }
                        ),
                        Intent::Menu(Action::ToggleOpponent(index)),
                    )
                }),
        );
        specs.push(back);
        specs
    }
    fn directions(&self, page: Page, choice: Choice, selection: super::Selection) -> Vec<Spec> {
        let noun = if page == Page::Cars { "car" } else { "track" };
        [
            (false, "Previous", Action::Previous),
            (true, "Next", Action::Next),
        ]
        .into_iter()
        .map(|(next, direction, action)| {
            let mut spec = Spec::new(format!("{direction} {noun}"), Intent::Menu(action));
            spec.enabled = self
                .browser
                .adjacent(
                    selection,
                    page,
                    next,
                    &self.library,
                    &self.campaigns,
                    choice,
                )
                .is_some();
            if !spec.enabled {
                spec.label.push_str(" (unavailable)");
            }
            spec
        })
        .collect()
    }
    fn browser(&self, page: Page, network: &NetworkMenu, back: Spec) -> Vec<Spec> {
        let Some(selection) = self.selection.as_deref().copied() else {
            return Vec::new();
        };
        let lobby = network.lobby.as_ref();
        let host = lobby.is_some_and(nfm_net::lobby::Lobby::is_host);
        let mut specs = Vec::new();
        if matches!(page, Page::Tracks | Page::Cars) || (page == Page::Lobby && host) {
            specs.extend(self.directions(page, network.choice, selection));
            if !network.choice.is_campaign() {
                specs.push(Spec::new(
                    format!("Category: {}", self.browser.label(page, network.choice)),
                    Intent::Menu(Action::CycleCategory),
                ));
            }
        }
        if matches!(page, Page::Tracks | Page::Cars)
            && network.choice == Choice::Freeplay
            && self.campaigns.preset.is_none()
        {
            specs.push(Spec::new(
                format!("Opponent cars: {} enabled", self.pool.count(&self.library)),
                Intent::Menu(Action::OpponentPool),
            ));
        }
        if page == Page::Cars {
            specs.extend(car_paint_specs(
                selection,
                self.scene
                    .as_ref()
                    .is_some_and(|scene| scene.selection.car == selection.car),
            ));
        }
        if page == Page::Tracks && network.choice.single_player() {
            specs.extend(rate_specs(self.race_defaults.race.tick_hz));
        }
        if page == Page::Tracks && network.choice == Choice::Freeplay {
            specs.push(self.preset_spec());
        }
        if page == Page::Tracks && network.choice.is_campaign() {
            specs.push(Spec::new(
                "Reset campaign progress",
                Intent::Menu(Action::ResetProgress),
            ));
        }
        if page == Page::Lobby
            && host
            && let Some(view) = lobby.and_then(nfm_net::lobby::Lobby::view)
        {
            if view.room_key.is_some() {
                specs.push(visibility_spec(view.listed));
            }
            if view.kind == nfm_net::lobby::Kind::Casual {
                specs.extend(rate_specs(view.settings.tick_hz));
            }
            for (label, action) in [
                (format!("Bots: {}", view.settings.bots), Action::Bots),
                (
                    format!(
                        "Laps: {}",
                        view.settings
                            .laps
                            .map_or("Track default".into(), |n| n.to_string())
                    ),
                    Action::Laps,
                ),
                (
                    format!("Maximum players: {}", view.settings.capacity.get()),
                    Action::Capacity,
                ),
            ] {
                specs.push(Spec::new(label, Intent::Menu(action)));
            }
        }
        if matches!(page, Page::Tracks | Page::Cars | Page::Lobby)
            && !lobby.is_some_and(nfm_net::lobby::Lobby::is_spectator)
        {
            specs.extend(self.race_actions(page, network, selection));
        }
        if page == Page::Lobby {
            if lobby.is_none() && self.last_lobby.target.is_some() {
                specs.push(Spec::new("Retry rejoin", Intent::Menu(Action::Rejoin)));
            }
            specs.extend(room_utilities(lobby));
            specs.extend(player_specs(lobby));
        }
        specs.push(if page == Page::Lobby {
            Spec::back("Leave lobby", Intent::Menu(Action::Back))
        } else {
            back
        });
        specs
    }
    fn race_actions(
        &self,
        page: Page,
        network: &NetworkMenu,
        selection: super::Selection,
    ) -> Vec<Spec> {
        let locked = self
            .campaigns
            .lock_reason(network.choice, selection, &self.library)
            .is_some();
        let mut specs = Vec::new();
        let label = if page == Page::Cars {
            if let Some(lobby) = network.lobby.as_ref() {
                if !network.ready() {
                    "Ready"
                } else if lobby.is_host()
                    && !lobby.view().is_some_and(nfm_net::lobby::View::can_start)
                {
                    "Waiting for players"
                } else if lobby.is_host() {
                    "Start race"
                } else {
                    "Waiting for host"
                }
            } else {
                "Start race"
            }
        } else {
            "Choose car"
        };
        if page == Page::Cars && network.lobby.is_some() && network.ready() {
            specs.push(Spec::new("Cancel ready", Intent::Menu(Action::Ready)));
        }
        let mut confirm = Spec::new(
            if locked {
                format!("{label} (locked)")
            } else {
                label.into()
            },
            Intent::Menu(Action::Confirm),
        );
        let waiting = page == Page::Cars && network.ready();
        let can_start = !waiting
            || network.lobby.as_ref().is_none_or(|l| {
                l.is_host() && l.view().is_some_and(nfm_net::lobby::View::can_start)
            });
        confirm.enabled = !locked
            && can_start
            && !self
                .browser
                .empty(page, &self.library, &self.campaigns, network.choice)
            && (page != Page::Lobby || network.lobby.as_ref().is_some_and(|l| l.view().is_some()));
        specs.push(confirm);
        specs
    }
    fn preset_spec(&self) -> Spec {
        let preset = self
            .campaigns
            .preset
            .map_or("Random opponents", nfm_content::campaign::Edition::label);
        Spec::new(
            format!("Race preset: {preset}"),
            Intent::Menu(Action::Preset),
        )
    }
    fn paint_specs(&self) -> Vec<Spec> {
        let paint = self.selection.as_ref().and_then(|s| s.paint);
        let color = self.paint.color(paint);
        let mut specs = vec![Spec::new(&self.paint.hex, Intent::Entry)];
        let mut apply = Spec::new("Apply RGB color", Intent::Menu(Action::Confirm));
        apply.enabled = self.paint.parsed().is_some();
        specs.push(apply);
        for component in super::paint::Component::ALL {
            for (suffix, next) in [("-", false), ("+", true)] {
                let value = color[component.index()];
                let mut spec = Spec::new(
                    format!("{}: {value} {suffix}", component.label()),
                    Intent::Menu(Action::PaintAdjust(component, next)),
                );
                spec.enabled = if next { value < 255 } else { value > 0 };
                specs.push(spec);
            }
        }
        specs.push(Spec::new(
            "Use original channel color",
            Intent::Menu(Action::OriginalPaint),
        ));
        specs.push(Spec::back("Back", Intent::Menu(Action::Back)));
        specs
    }
    fn settings(&self) -> Vec<Spec> {
        use settings::Row;
        let mut specs = vec![Spec::new("Edit nickname", Intent::Menu(Action::Nickname))];
        for row in Row::ALL {
            let label = match row {
                Row::Fullscreen => format!(
                    "Fullscreen: {}",
                    if self.values.display.fullscreen {
                        "On"
                    } else {
                        "Off"
                    }
                ),
                Row::Hdr => format!(
                    "HDR: {}",
                    if self.values.display.hdr { "On" } else { "Off" }
                ),
                Row::Msaa => format!(
                    "MSAA: {}",
                    match self.values.display.msaa {
                        nfm_config::MsaaSamples::Two => "2x",
                        nfm_config::MsaaSamples::Four => "4x",
                    }
                ),
                Row::Music => format!("Music volume: {:.0}%", self.values.music_volume() * 100.0),
                Row::Effects => {
                    format!(
                        "Effects volume: {:.0}%",
                        self.values.effects_volume() * 100.0
                    )
                }
            };
            if matches!(row, Row::Fullscreen | Row::Hdr | Row::Msaa) {
                specs.push(Spec::new(label, Intent::Setting(row, true)));
            } else {
                for (suffix, next) in [("-", false), ("+", true)] {
                    specs.push(Spec::new(
                        format!("{label} {suffix}"),
                        Intent::Setting(row, next),
                    ));
                }
            }
        }
        specs.push(Spec::back("Back", Intent::CloseSettings));
        specs
    }
}

fn car_paint_specs(selection: super::Selection, ready: bool) -> Vec<Spec> {
    let mut specs = Vec::new();
    for channel in [
        super::paint::Channel::Primary,
        super::paint::Channel::Secondary,
    ] {
        let mut spec = Spec::new(
            format!(
                "{} paint: {}",
                channel.label(),
                channel.describe(selection.paint)
            ),
            Intent::Menu(Action::Paint(channel)),
        );
        spec.enabled = ready;
        specs.push(spec);
    }
    let mut reset = Spec::new("Restore original colors", Intent::Menu(Action::ResetPaint));
    reset.enabled = selection.paint.is_some();
    specs.push(reset);
    specs
}
fn player_specs(lobby: Option<&nfm_net::lobby::Lobby>) -> Vec<Spec> {
    let mut specs = Vec::new();
    if let Some(lobby) = lobby
        && let Some(view) = lobby.view()
    {
        let spectating = lobby.is_spectator();
        let mut spec = Spec::new(
            if spectating { "Join race" } else { "Spectate" },
            Intent::Menu(Action::ToggleSpectating),
        );
        spec.enabled = !spectating || view.members.len() < view.settings.capacity.get();
        if !spec.enabled {
            spec.label.push_str(" (room full)");
        }
        specs.push(spec);
    }
    if let Some(lobby) = lobby
        && let Some(view) = lobby.view()
    {
        for (index, member) in view.members.iter().enumerate() {
            let mut spec = Spec::new("Make host", Intent::Menu(Action::TransferHost(member.id)));
            spec.player = Some(super::ui::player_label(
                member,
                index,
                member.id == lobby.local_id(),
                view.owner,
            ));
            spec.enabled = lobby.is_host() && member.id != view.owner;
            specs.push(spec);
        }
    }
    specs
}

fn room_utilities(lobby: Option<&nfm_net::lobby::Lobby>) -> Vec<Spec> {
    let mut specs = Vec::new();
    if lobby
        .and_then(nfm_net::lobby::Lobby::view)
        .is_some_and(|v| v.room_key.is_some())
    {
        specs.push(Spec::new(
            "Copy room key",
            Intent::Menu(Action::CopyRoomKey),
        ));
    }
    specs
}

fn visibility_spec(listed: bool) -> Spec {
    Spec::new(
        format!("Show in public list: {}", if listed { "On" } else { "Off" }),
        Intent::Menu(Action::Visibility),
    )
}

fn room_specs(network: &NetworkMenu) -> Vec<Spec> {
    let connected = network
        .directory
        .as_ref()
        .is_some_and(nfm_net::rooms::Client::connected);
    let mut host = Spec::new("Host a room", Intent::Menu(Action::HostRoom));
    host.enabled = connected
        && !network
            .directory
            .as_ref()
            .is_some_and(nfm_net::rooms::Client::pending);
    let mut key = Spec::new("Enter room key", Intent::Menu(Action::EnterRoomKey));
    key.enabled = connected;
    let mut specs = vec![host, key];
    if let Some(directory) = &network.directory {
        for room in &directory.rooms {
            let join = Spec::new(
                format!(
                    "Room {:08X} ({}/{}){}",
                    room.id & u64::from(u32::MAX),
                    room.players,
                    room.capacity,
                    if room.racing { " - racing" } else { "" }
                ),
                Intent::Menu(Action::SelectRoom(room.id)),
            );
            specs.push(join);
        }
    } else {
        specs.push(Spec::new("Retry connection", Intent::Menu(Action::Confirm)));
    }
    specs.push(Spec::back("Back", Intent::Menu(Action::Back)));
    specs
}

fn rate_specs(rate: u32) -> Vec<Spec> {
    [("-", false), ("+", true)]
        .into_iter()
        .map(|(suffix, next)| {
            let mut spec = Spec::new(
                format!("Simulation: {rate} Hz {suffix}"),
                Intent::Menu(Action::TickRate(next)),
            );
            spec.enabled = if next { rate < 240 } else { rate > 20 };
            spec
        })
        .collect()
}

fn selected_room_specs(network: &NetworkMenu) -> Vec<Spec> {
    let room = network.selected_room.and_then(|id| network.room(id));
    let mut specs = Vec::new();
    if let Some(room) = room {
        let mut join = Spec::new("Join race", Intent::Menu(Action::JoinRoom(room.id)));
        join.enabled = !room.racing && room.players < room.capacity;
        if !join.enabled {
            join.label.push_str(if room.racing {
                " (race in progress)"
            } else {
                " (room full)"
            });
        }
        specs.push(join);
        specs.push(Spec::new(
            "Spectate",
            Intent::Menu(Action::SpectateRoom(room.id)),
        ));
    }
    specs.push(Spec::back("Back", Intent::Menu(Action::Back)));
    specs
}

fn text_specs(page: Page, network: &NetworkMenu) -> Vec<Spec> {
    if page == Page::RoomKey {
        let key = network.room_key.trim().replace('-', "");
        let valid = key.len() == 32 && key.bytes().all(|b| b.is_ascii_hexdigit());
        let mut specs = vec![Spec::new(&network.room_key, Intent::Entry)];
        let mut find = Spec::new("Find room", Intent::Menu(Action::FindRoomKey));
        find.enabled = valid
            && network
                .directory
                .as_ref()
                .is_some_and(|d| d.connected() && !d.pending());
        specs.push(find);
        specs.push(Spec::back("Cancel", Intent::Menu(Action::Back)));
        return specs;
    }
    let joining = page == Page::Address;
    let entry = if joining {
        &network.address
    } else {
        &network.nickname
    };
    let mut confirm = Spec::new(
        if joining { "Connect" } else { "Save nickname" },
        Intent::Menu(Action::Confirm),
    );
    confirm.enabled = !joining || network.can_join();
    let mut specs = vec![Spec::new(entry, Intent::Entry), confirm];
    specs.push(Spec::back("Cancel", Intent::Menu(Action::Back)));
    specs
}

fn pause_specs(page: crate::race::PausePage, host: bool) -> Vec<Spec> {
    use crate::race::{PauseChoice, PausePage};
    if page == PausePage::Controls {
        return vec![Spec::back("Back", Intent::PauseBack)];
    }
    PauseChoice::ALL
        .into_iter()
        .filter(|choice| *choice != PauseChoice::Lobby || host)
        .map(|choice| {
            if choice == PauseChoice::Resume {
                Spec::back(choice.label(), Intent::Pause(choice))
            } else {
                Spec::new(choice.label(), Intent::Pause(choice))
            }
        })
        .collect()
}

#[derive(bevy::ecs::system::SystemParam)]
struct Roots<'w, 's> {
    main: Single<'w, 's, Entity, With<Root>>,
    players: Option<Single<'w, 's, Entity, With<super::ui::PlayerList>>>,
    captions: Query<'w, 's, (Entity, &'static Caption)>,
}

fn sync(
    mut commands: Commands,
    context: Context,
    mut layout: ResMut<Layout>,
    roots: Roots,
    controls: Query<(Entity, &Control)>,
    mut focus: ResMut<InputFocus>,
    mut map: ResMut<DirectionalNavigationMap>,
) {
    let Roots {
        main: root,
        players,
        captions,
    } = roots;
    let view = context.view();
    let specs = context.specs();
    if layout.view == view && layout.specs == specs {
        return;
    }
    // Preserve editors and toggle-list focus/scroll while their labels change.
    if let Some(view @ View::Screen(page)) = view
        && (page.accepts_text() || page == Page::OpponentPool)
        && layout.view == Some(view)
    {
        refresh_controls(&mut commands, &specs, &controls, &captions, &mut map, view);
        layout.specs = specs;
        return;
    }
    // Retain focus for updates inside this screen, never across screen entries.
    let same_screen_focus = (layout.view == view)
        .then(|| {
            focus
                .get()
                .and_then(|entity| controls.get(entity).ok())
                .map(|(_, control)| control.intent)
        })
        .flatten();
    commands.entity(*root).despawn_children();
    if let Some(players) = players.as_deref() {
        commands.entity(*players).despawn_children();
    }
    map.neighbors.clear();
    let mut entities = Vec::new();
    let mut desired = None;
    let preferred = same_screen_focus.or(match view {
        Some(View::Screen(Page::Tracks | Page::Cars | Page::Lobby)) => {
            Some(Intent::Menu(Action::Confirm))
        }
        _ => None,
    });
    if let Some(view) = view {
        for (index, spec) in specs.iter().enumerate() {
            let entry = spec.intent == Intent::Entry;
            if entry {
                entry_label(&mut commands, *root, &context);
            }
            let Some(parent) =
                player_parent(&mut commands, *root, players.as_deref().copied(), spec)
            else {
                continue;
            };
            let entity = spawn_control(&mut commands, parent, index, spec, view);
            if spec.enabled {
                entities.push(entity);
                if preferred == Some(spec.intent) {
                    desired = Some(entity);
                }
            }
        }
    }
    map.add_looping_edges(&entities, CompassOctant::South);
    map.add_looping_edges(&entities, CompassOctant::East);
    if let Some(entity) = desired.or_else(|| entities.first().copied()) {
        focus.set(entity, FocusCause::Navigated);
    } else if focus.get().is_some_and(|e| controls.contains(e)) {
        focus.clear();
    }
    layout.view = view;
    layout.specs = specs;
}

fn refresh_controls(
    commands: &mut Commands,
    specs: &[Spec],
    controls: &Query<(Entity, &Control)>,
    captions: &Query<(Entity, &Caption)>,
    map: &mut DirectionalNavigationMap,
    view: View,
) {
    map.neighbors.clear();
    let mut enabled = Vec::new();
    for spec in specs {
        let Some((entity, _)) = controls.iter().find(|(_, c)| c.intent == spec.intent) else {
            continue;
        };
        commands.entity(entity).insert(Control {
            intent: spec.intent,
            view,
            enabled: spec.enabled,
            back: spec.back,
        });
        if spec.enabled {
            enabled.push(entity);
            commands.entity(entity).remove::<InteractionDisabled>();
        } else {
            commands.entity(entity).insert(InteractionDisabled);
        }
        for (label, caption) in captions
            .iter()
            .filter(|(_, caption)| caption.button == entity)
        {
            commands.entity(label).insert((
                Caption {
                    label: spec.label.clone(),
                    intent: caption.intent,
                    back: caption.back,
                    button: entity,
                },
                TextColor(if spec.enabled {
                    Color::WHITE
                } else {
                    Color::srgb(0.4, 0.43, 0.47)
                }),
            ));
        }
    }
    map.add_looping_edges(&enabled, CompassOctant::South);
    map.add_looping_edges(&enabled, CompassOctant::East);
}

fn player_parent(
    commands: &mut Commands,
    root: Entity,
    players: Option<Entity>,
    spec: &Spec,
) -> Option<Entity> {
    let Some(label) = &spec.player else {
        return Some(root);
    };
    let parent = players?;
    let row = commands
        .spawn((
            Node {
                align_items: AlignItems::Center,
                column_gap: px(12),
                flex_shrink: 0.0,
                ..default()
            },
            ChildOf(parent),
        ))
        .id();
    commands.spawn((
        Text::new(label),
        TextFont {
            font_size: bevy::text::FontSize::Px(18.0),
            ..default()
        },
        Node {
            flex_grow: 1.0,
            ..default()
        },
        ChildOf(row),
    ));
    spec.enabled.then_some(row)
}
fn spawn_control(
    commands: &mut Commands,
    parent: Entity,
    index: usize,
    spec: &Spec,
    view: View,
) -> Entity {
    let entry = spec.intent == Intent::Entry;
    let mut button = commands.spawn((
        Control {
            intent: spec.intent,
            view,
            enabled: spec.enabled,
            back: spec.back,
        },
        TabIndex(i32::try_from(index).expect("small menu")),
        Hovered::default(),
        Node {
            min_height: px(28),
            flex_shrink: 0.0,
            padding: UiRect::axes(px(12), px(4)),
            align_items: AlignItems::Center,
            border: UiRect::all(px(if entry { 1.0 } else { 0.0 })),
            border_radius: BorderRadius::all(px(if entry { 2.0 } else { 5.0 })),
            ..default()
        },
        BackgroundColor(Color::srgb(0.07, 0.09, 0.13)),
        BorderColor::all(Color::srgb(0.35, 0.4, 0.48)),
        ChildOf(parent),
    ));
    if spec.intent != Intent::Entry {
        button.insert(Button);
    }
    if !spec.enabled {
        button.insert(InteractionDisabled);
    }
    if entry {
        let View::Screen(page) = view else {
            unreachable!("text fields belong to menu screens");
        };
        let mut text = bevy::text::EditableText::new(&spec.label);
        if page == Page::Paint {
            text.queue_edit(bevy::text::TextEdit::SelectAll);
        }
        button.insert((
            bevy::ui_widgets::TextInput,
            bevy::text::EditableText {
                max_characters: Some(super::text_entry::limit(page)),
                allow_newlines: false,
                visible_lines: Some(1.0),
                visible_width: Some(22.0),
                ..text
            },
            super::text_entry::Field(spec.label.clone()),
            bevy::text::TextCursorStyle::default(),
            TextLayout::no_wrap(),
            TextFont {
                font_size: bevy::text::FontSize::Px(15.0),
                ..default()
            },
        ));
        return button.id();
    }
    button.with_child((
        Caption {
            label: spec.label.clone(),
            intent: spec.intent,
            back: spec.back,
            button: button.id(),
        },
        Text::new(&spec.label),
        TextFont {
            font_size: bevy::text::FontSize::Px(15.0),
            ..default()
        },
        TextColor(if spec.enabled {
            Color::WHITE
        } else {
            Color::srgb(0.4, 0.43, 0.47)
        }),
    ));
    button.id()
}

fn entry_label(commands: &mut Commands, root: Entity, context: &Context) {
    let label = match context.page.as_deref() {
        Some(Page::Nickname) => "Nickname",
        Some(Page::Paint) => "RGB color (#RRGGBB)",
        Some(Page::RoomKey) => "Room key",
        _ if context
            .network
            .as_ref()
            .is_some_and(|n| n.choice == Choice::Server) =>
        {
            "Server address"
        }
        _ => "Host address",
    };
    commands.spawn((
        Text::new(label),
        TextFont {
            font_size: bevy::text::FontSize::Px(14.0),
            ..default()
        },
        TextColor(Color::srgb(0.75, 0.79, 0.85)),
        ChildOf(root),
    ));
}

fn dispatch(
    mut presses: MessageReader<Press>,
    controls: Query<&Control>,
    menu: (Option<Res<Page>>, Res<Campaigns>, Res<crate::race::RaceUi>),
    mut network: Option<ResMut<NetworkMenu>>,
    mut actions: MessageWriter<Action>,
    mut panel: ResMut<settings::Panel>,
    (mut changes, mut pause): (
        MessageWriter<settings::Change>,
        MessageWriter<crate::race::PauseAction>,
    ),
) {
    let mut seen = HashSet::new();
    for Press(entity) in presses.read() {
        if !seen.insert(*entity) {
            continue;
        }
        let Ok(control) = controls.get(*entity) else {
            continue;
        };
        let view = if panel.open {
            Some(View::Settings)
        } else if menu.0.is_some() && menu.1.reset.is_some() {
            Some(View::Reset)
        } else {
            menu.0
                .as_deref()
                .copied()
                .filter(|p| *p != Page::Starting)
                .map(View::Screen)
                .or_else(|| menu.2.is_open().then_some(View::Pause(menu.2.page)))
        };
        if !control.enabled || Some(control.view) != view {
            continue;
        }
        match control.intent {
            Intent::Menu(action) => {
                actions.write(action);
            }
            Intent::Choose(choice) => {
                if let Some(network) = network.as_deref_mut() {
                    network.choice = choice;
                    actions.write(Action::Confirm);
                }
            }
            Intent::Settings => panel.show(),
            Intent::Setting(row, next) => {
                changes.write(settings::Change::Adjust(row, next));
            }
            Intent::CloseSettings => {
                changes.write(settings::Change::Back);
            }
            Intent::Pause(choice) => {
                pause.write(crate::race::PauseAction::Choose(choice));
            }
            Intent::PauseBack => {
                pause.write(crate::race::PauseAction::Back);
            }
            Intent::Entry => {
                if menu.0.as_deref() != Some(&Page::Paint) {
                    actions.write(Action::Confirm);
                }
            }
        }
    }
}
#[derive(Component)]
struct Caption {
    label: String,
    intent: Intent,
    back: bool,
    button: Entity,
}
fn captions(
    prompts: Res<crate::input::Prompts>,
    focus: Res<InputFocus>,
    mut labels: Query<(&Caption, &mut Text)>,
) {
    use crate::input::PromptAction;
    for (caption, mut text) in &mut labels {
        let hint = match caption.intent {
            Intent::Menu(Action::Previous) => Some(PromptAction::Previous),
            Intent::Menu(Action::Next) => Some(PromptAction::Next),
            _ if caption.back => Some(PromptAction::Back),
            _ if focus.get() == Some(caption.button) => Some(PromptAction::Select),
            _ => None,
        };
        text.set_if_neq(Text::new(hint.map_or_else(
            || caption.label.clone(),
            |action| format!("{} {}", caption.label, prompts.badge(action)),
        )));
    }
}
fn style(
    focus: Res<InputFocus>,
    mut controls: Query<(
        Entity,
        &Control,
        &Hovered,
        Has<Pressed>,
        &mut BackgroundColor,
    )>,
) {
    for (entity, control, hovered, pressed, mut color) in &mut controls {
        if control.intent == Intent::Entry {
            continue;
        }
        let color_value = if !control.enabled {
            Color::srgb(0.05, 0.06, 0.08)
        } else if pressed {
            Color::srgb(0.45, 0.3, 0.06)
        } else if focus.get() == Some(entity) {
            Color::srgb(0.3, 0.22, 0.07)
        } else if hovered.get() {
            Color::srgb(0.13, 0.17, 0.23)
        } else {
            Color::srgb(0.07, 0.09, 0.13)
        };
        color.set_if_neq(BackgroundColor(color_value));
    }
}

fn entry_style(
    focus: Res<InputFocus>,
    mut controls: Query<(Entity, &Control, &mut BackgroundColor, &mut BorderColor)>,
) {
    for (entity, control, mut color, mut border) in &mut controls {
        if control.intent == Intent::Entry {
            color.set_if_neq(BackgroundColor(Color::srgb(0.02, 0.03, 0.05)));
            border.set_if_neq(BorderColor::all(if focus.get() == Some(entity) {
                Color::srgb(0.55, 0.75, 1.0)
            } else {
                Color::srgb(0.35, 0.4, 0.48)
            }));
        }
    }
}
