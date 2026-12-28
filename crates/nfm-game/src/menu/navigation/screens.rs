//! Screen contents and active-layer selection, independent of widget construction.
use super::Intent;
use crate::menu::{
    Action, Page,
    campaign::Campaigns,
    network::{Choice, NetworkMenu},
    settings,
};
use bevy::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum View {
    Screen(Page),
    Settings,
    Reset,
    Pause(crate::race::PausePage),
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Spec {
    pub(super) label: String,
    pub(super) intent: Intent,
    pub(super) enabled: bool,
    pub(super) back: bool,
    pub(super) player: Option<String>,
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

impl View {
    /// Widget rendering and event validation must agree on the active layer.
    pub(super) fn active(
        page: Option<Page>,
        settings_open: bool,
        resetting: bool,
        pause: &crate::race::RaceUi,
    ) -> Option<Self> {
        if settings_open {
            Some(Self::Settings)
        } else if page.is_some() && resetting {
            Some(Self::Reset)
        } else {
            page.filter(|page| *page != Page::Starting)
                .map(Self::Screen)
                .or_else(|| pause.is_open().then_some(Self::Pause(pause.page)))
        }
    }
}
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Context<'w> {
    pub(super) page: Option<Res<'w, Page>>,
    pub(super) network: Option<Res<'w, NetworkMenu>>,
    nearby: Res<'w, crate::menu::nearby::Nearby>,
    campaigns: Res<'w, Campaigns>,
    panel: Res<'w, settings::Panel>,
    pub(super) values: Res<'w, settings::Values>,
    race: Option<Res<'w, crate::race::Race>>,
    pause: Res<'w, crate::race::RaceUi>,
    session: Option<Res<'w, crate::menu::LobbySession>>,
    browser: Res<'w, crate::menu::browse::Browser>,
    library: Res<'w, crate::menu::library::Library>,
    selection: Option<Res<'w, crate::menu::Selection>>,
    last_lobby: Res<'w, crate::menu::rejoin::LastLobby>,
    paint: Res<'w, crate::menu::paint::Editor>,
    pool: Res<'w, crate::menu::opponents::Pool>,
    scene: Option<Res<'w, crate::menu::preview::Scene>>,
    discovery: Res<'w, crate::menu::discovery::Discovery>,
}
impl Context<'_> {
    pub(super) fn view(&self) -> Option<View> {
        if self.panel.closing {
            return None;
        }
        View::active(
            self.page.as_deref().copied(),
            self.panel.open,
            self.campaigns.reset.is_some(),
            &self.pause,
        )
    }
    pub(super) fn specs(&self) -> Vec<Spec> {
        #[cfg(target_os = "linux")]
        if let Some(View::Screen(page)) = self.view()
            && let Some(network) = self.network.as_deref()
            && let Some((id, label)) = self.nearby.guest_action(page, network)
        {
            return pairing_specs(id, label).into();
        }
        let mut specs = self.content_specs();
        if self
            .network
            .as_deref()
            .is_some_and(NetworkMenu::operation_busy)
            && matches!(self.view(), Some(View::Screen(_)))
        {
            for spec in &mut specs {
                spec.enabled &= matches!(spec.intent, Intent::Menu(Action::Back));
            }
        }
        if !self.discovery.ready
            && matches!(self.view(), Some(View::Screen(page)) if !matches!(page, Page::Timing(_)))
        {
            for spec in &mut specs {
                let available = match spec.intent {
                    Intent::Choose(_) => self.page.as_deref() == Some(&Page::Home),
                    Intent::Settings
                    | Intent::CloseSettings
                    | Intent::Setting(_, _)
                    | Intent::Menu(
                        Action::Back | Action::Controls | Action::Nickname | Action::EditTiming(_),
                    ) => true,
                    _ => false,
                };
                spec.enabled &= available;
            }
        }
        specs
    }
    fn content_specs(&self) -> Vec<Spec> {
        let Some(view) = self.view() else {
            return Vec::new();
        };
        if let View::Pause(page) = view {
            let mut specs = pause_specs(
                page,
                self.session.as_ref().is_some_and(|l| l.is_host()),
                self.race
                    .as_ref()
                    .is_some_and(|r| matches!(r.mode, crate::race::Mode::Offline(_))),
            );
            if self.race.as_ref().is_some_and(|r| r.is_spectator()) {
                specs.retain(|s| s.intent != Intent::Pause(crate::race::PauseChoice::Restart));
            }
            return specs;
        }
        if view == View::Settings {
            return settings_specs(&self.values, self.panel.physical_size);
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
        if page.is_nearby() {
            return nearby_specs(*page, &self.nearby, back);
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
        if let Page::Timing(timing) = page {
            return self.timing_specs(*timing, back);
        }
        if page.accepts_text() {
            return text_specs(*page, network);
        }
        if *page == Page::Controls {
            return vec![back];
        }
        self.browser(*page, network, back)
    }
    fn timing_specs(&self, timing: settings::Timing, back: Spec) -> Vec<Spec> {
        let entry = Spec::new(&self.panel.timing, Intent::Entry);
        let save = Intent::Menu(Action::Confirm);
        match timing {
            settings::Timing::Physics => vec![entry, Spec::new("Save", save), back],
            settings::Timing::Planning => {
                let (auto, custom) = self.panel.planning_labels(&self.values);
                vec![
                    Spec::new(auto, Intent::Menu(Action::AutoPlanning)),
                    entry,
                    Spec::new("− 1 tick", Intent::Menu(Action::AdjustPlanning(false))),
                    Spec::new("+ 1 tick", Intent::Menu(Action::AdjustPlanning(true))),
                    Spec::new(custom, save),
                    back,
                ]
            }
        }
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
    fn directions(
        &self,
        page: Page,
        choice: Choice,
        selection: crate::menu::Selection,
    ) -> Vec<Spec> {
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
            #[cfg(target_os = "linux")]
            if self.nearby.direct.can_admit() {
                let intent = Intent::Menu(Action::AdmitDirect);
                specs.insert(0, Spec::new("Allow one Wi-Fi Direct guest", intent));
            }
            if view.kind == nfm_net::lobby::Kind::Authoritative && view.room_key.is_some() {
                specs.push(visibility_spec(view.listed));
            }
            specs.push(Spec::new(
                if view.settings.fill_bots {
                    "Fill with bots: On"
                } else {
                    "Fill with bots: Off"
                },
                Intent::Menu(Action::Bots),
            ));
            for (label, action) in [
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
                    format!("Racer limit: {}", view.settings.capacity.get()),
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
        selection: crate::menu::Selection,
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
        for component in crate::menu::paint::Component::ALL {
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
}

pub(super) fn settings_specs(values: &settings::Values, size: UVec2) -> Vec<Spec> {
    use settings::{Preference, Row};
    let defaults = settings::Values::new(nfm_config::Settings::default());
    let label = |preference: Preference| {
        let mut label = preference.label(values, size);
        if preference.modified(values, &defaults) {
            label.push_str(" · Modified");
        }
        label
    };
    let mut specs = vec![Spec::new(
        label(Preference::Nickname),
        Intent::Menu(Action::Nickname),
    )];
    for timing in [settings::Timing::Physics, settings::Timing::Planning] {
        specs.push(Spec::new(
            label(Preference::Timing(timing)),
            Intent::Menu(Action::EditTiming(timing)),
        ));
    }
    for &row in Row::ALL {
        let caption = label(Preference::Row(row));
        if matches!(row, Row::Effects | Row::Music) {
            for (suffix, next) in [("-", false), ("+", true)] {
                specs.push(Spec::new(
                    format!("{caption} {suffix}"),
                    Intent::Setting(row, next),
                ));
            }
        } else {
            specs.push(Spec::new(caption, Intent::Setting(row, true)));
        }
    }
    specs.push(Spec::back("Back", Intent::CloseSettings));
    specs
}

fn car_paint_specs(selection: crate::menu::Selection, ready: bool) -> Vec<Spec> {
    let mut specs = Vec::new();
    for channel in [
        crate::menu::paint::Channel::Primary,
        crate::menu::paint::Channel::Secondary,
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
            spec.player = Some(crate::menu::ui::player_label(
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

#[cfg(target_os = "linux")]
fn pairing_specs(id: u64, label: &'static str) -> [Spec; 2] {
    [
        Spec::new(
            "Decline pairing",
            Intent::Menu(Action::GuestPairing(id, false)),
        ),
        Spec::new(label, Intent::Menu(Action::GuestPairing(id, true))),
    ]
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

fn pause_specs(page: crate::race::PausePage, host: bool, offline: bool) -> Vec<Spec> {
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
                Spec::new(
                    if offline && choice == PauseChoice::Restart {
                        "Restart"
                    } else {
                        choice.label()
                    },
                    Intent::Pause(choice),
                )
            }
        })
        .collect()
}

fn nearby_specs(page: Page, nearby: &crate::menu::nearby::Nearby, back: Spec) -> Vec<Spec> {
    if page == Page::Nearby {
        let mut specs: Vec<_> = nearby
            .games
            .iter()
            .map(|game| {
                Spec::new(
                    format!(
                        "{} [{}]  {}/{}{}",
                        game.info.title,
                        game.transport_label(),
                        game.info.players,
                        game.info.capacity,
                        if game.info.racing { " - racing" } else { "" }
                    ),
                    Intent::Menu(Action::SelectNearby(game.info.id)),
                )
            })
            .collect();
        specs.push(Spec::new(
            "Host a public nearby game",
            Intent::Menu(Action::ChooseNearbyHost),
        ));
        #[cfg(target_os = "linux")]
        specs.push(Spec::new(
            if nearby.direct.searching() {
                "Stop Wi-Fi Direct search"
            } else {
                "Search Wi-Fi Direct (interrupts Wi-Fi)"
            },
            Intent::Menu(Action::SearchDirect),
        ));
        specs.push(Spec::new("Refresh", Intent::Menu(Action::RefreshNearby)));
        specs.push(back);
        return specs;
    }
    if page == Page::NearbyHost {
        let mut specs = vec![Spec::new(
            "On this network (LAN)",
            Intent::Menu(Action::HostNearby),
        )];
        #[cfg(target_os = "macos")]
        specs.push(Spec::new("Apple nearby", Intent::Menu(Action::HostApple)));
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        specs.push(Spec::new("Wi-Fi Direct", Intent::Menu(Action::HostDirect)));
        specs.push(Spec::new("Bluetooth", Intent::Menu(Action::HostBluetooth)));
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        {
            specs.push(Spec::new(
                "Wi-Fi hotspot",
                Intent::Menu(Action::HostHotspot),
            ));
        }
        specs.push(back);
        return specs;
    }
    if page == Page::NearbyDetails {
        let mut join = Spec::new("Join", Intent::Menu(Action::JoinNearby(false)));
        join.enabled = nearby
            .selected
            .as_ref()
            .is_some_and(|g| !g.info.racing && g.info.players < g.info.capacity);
        let mut spectate = Spec::new("Spectate", Intent::Menu(Action::JoinNearby(true)));
        spectate.enabled = nearby.selected.is_some();
        return vec![join, spectate, back];
    }
    if page == Page::NearbyConnecting {
        if let Some((id, label)) = nearby.pairing.action() {
            return vec![
                Spec::new(label, Intent::Menu(Action::ApprovePairing(id))),
                back,
            ];
        }
        return vec![back];
    }
    unreachable!("nearby page")
}

#[cfg(test)]
mod pause_label_tests {
    use super::*;
    #[test]
    fn restart_label_matches_session_type() {
        use crate::race::{PauseChoice, PausePage};
        for (offline, expected) in [(true, "Restart"), (false, "Request restart")] {
            let specs = pause_specs(PausePage::Menu, false, offline);
            let restart = specs
                .iter()
                .find(|spec| spec.intent == Intent::Pause(PauseChoice::Restart))
                .unwrap();
            assert_eq!(restart.label, expected);
        }
    }
}
