//! Menu intent and lobby coordination; race simulation starts only after commit.
mod cache;
mod connection;
mod content;
mod operation;
mod session;
use super::{Action, Page, PreviewStatus, Selection, preview::Scene};
use bevy::prelude::*;
use nfm_net::lobby::{Kind, Launch, Lobby, Settings};
use nfm_sim::{player::PlayerSelection, roster::PlayerCount};
pub(crate) use session::Session;
pub(super) use session::{poll_session, resume_session};
use std::net::{IpAddr, SocketAddr};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum Choice {
    #[default]
    Freeplay,
    Nfm1,
    Nfm2,
    CustomCampaign(usize),
    Server,
    JoinCasual,
    SpectateCasual,
    HostCasual,
}
impl Choice {
    pub fn options(page: Page, choice: Self) -> &'static [Self] {
        match page {
            Page::Home => &[Self::Freeplay, Self::JoinCasual],
            Page::Singleplayer => &[Self::Nfm1, Self::Nfm2, Self::Freeplay],
            Page::Multiplayer => &[Self::JoinCasual, Self::Server],
            Page::Connection if choice.kind() == Kind::Casual => {
                &[Self::JoinCasual, Self::HostCasual, Self::SpectateCasual]
            }
            _ => &[],
        }
    }
    pub fn selected(self, page: Page) -> Self {
        match page {
            Page::Home if self.single_player() => Self::Freeplay,
            Page::Home => Self::JoinCasual,
            Page::Multiplayer if self.kind() == Kind::Casual => Self::JoinCasual,
            Page::Multiplayer => Self::Server,
            _ => self,
        }
    }
    pub fn option_label(self, page: Page) -> &'static str {
        match page {
            Page::Home if self.single_player() => "Singleplayer",
            Page::Home => "Multiplayer",
            Page::Multiplayer if self.kind() == Kind::Casual => "Peer-to-peer",
            Page::Multiplayer => "Server",
            Page::Connection if self.hosting() => "Host",
            Page::Connection if self == Self::SpectateCasual => "Spectate",
            Page::Connection => "Join",
            _ => self.label(),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Freeplay => "Freeplay",
            Self::Nfm1 => "NFM 1 campaign",
            Self::Nfm2 => "NFM 2 campaign",
            Self::CustomCampaign(_) => "Custom campaign",
            Self::Server => "Join server",
            Self::JoinCasual => "Peer-to-peer / Join",
            Self::SpectateCasual => "Peer-to-peer / Spectate",
            Self::HostCasual => "Peer-to-peer / Host",
        }
    }
    pub fn edition(self) -> Option<nfm_content::campaign::Edition> {
        match self {
            Self::Nfm1 => Some(nfm_content::campaign::Edition::Nfm1),
            Self::Nfm2 => Some(nfm_content::campaign::Edition::Nfm2),
            _ => None,
        }
    }
    pub fn is_campaign(self) -> bool {
        self.edition().is_some() || matches!(self, Self::CustomCampaign(_))
    }
    pub fn single_player(self) -> bool {
        self == Self::Freeplay || self.is_campaign()
    }
    pub fn hosting(self) -> bool {
        self == Self::HostCasual
    }
    pub fn kind(self) -> Kind {
        if matches!(
            self,
            Self::JoinCasual | Self::HostCasual | Self::SpectateCasual
        ) {
            Kind::Casual
        } else {
            Kind::Authoritative
        }
    }
}
#[derive(Resource, Default)]
pub(super) struct NetworkMenu {
    pub choice: Choice,
    pub native_host: Option<nfm_net::nearby::Hub>,
    pub address: String,
    connection: connection::Connection,
    pub listed: bool,
    pub room_key: String,
    pub selected_room: Option<u64>,
    pub private_room: Option<nfm_net::rooms::Room>,
    pub nickname: String,
    pub modal_parent: Page,
    pub error: Option<String>,
    pub lobby: Option<Lobby>,
    pub directory: Option<nfm_net::rooms::Client>,
    pub launch: Option<Launch>,
    pub(super) launch_options: Option<nfm_content::RaceOptions>,
    installed: bool,
    pub(super) content_root: Option<std::path::PathBuf>,
    host_options: Option<nfm_content::RaceOptions>,
    cached_view: Option<nfm_net::lobby::View>,
    cached_manifest: Option<nfm_net::SharedContent>,
    cache: Option<cache::Pending>,
    operation: Option<operation::Pending>,
    received: Option<content::Pending>,
    receive_failed: bool,
}
impl NetworkMenu {
    #[cfg(test)]
    pub(in crate::menu) fn hold_received_for_test(
        &mut self,
    ) -> futures::channel::oneshot::Sender<content::Prepared> {
        let (pending, sender) = content::Pending::controlled();
        self.received = Some(pending);
        sender
    }
    pub(super) fn loading_content(&self) -> bool {
        self.received.is_some() || self.operation.is_some()
    }
    pub(super) fn operation_busy(&self) -> bool {
        self.operation.is_some()
    }
    pub(super) fn cancel_operation(&mut self) {
        self.operation = None;
    }
    pub(super) fn abandon_launch(&mut self) -> bool {
        if self.launch.is_none() {
            return false;
        }
        if let Some(lobby) = &mut self.lobby {
            let _ = lobby.leave();
        }
        self.clear_lobby();
        true
    }
    pub(super) fn rejoining(
        lobby: Lobby,
        target: &super::rejoin::Target,
        library: &super::library::Library,
    ) -> nfm_net::Result<Self> {
        Ok(Self {
            choice: target.choice,
            address: target
                .server
                .map_or(target.ticket.host, nfm_net::link::Route::Ip)
                .to_string(),
            directory: target
                .server
                .map(nfm_net::rooms::Client::connect)
                .transpose()?,
            lobby: Some(lobby),
            content_root: Some(library.root.clone()),
            ..Default::default()
        })
    }
}
impl NetworkMenu {
    pub fn browse_server(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.directory = Some(if let Some(stream) = self.take_connection() {
            nfm_net::rooms::Client::from_stream(stream.into_ip()?)?
        } else {
            nfm_net::rooms::Client::connect(self.join_address()?.socket()?)?
        });
        Ok(())
    }
    pub fn room(&self, id: u64) -> Option<&nfm_net::rooms::Room> {
        self.directory
            .as_ref()?
            .rooms
            .iter()
            .find(|room| room.id == id)
            .or_else(|| self.private_room.as_ref().filter(|room| room.id == id))
    }
    pub fn join_room(
        &mut self,
        id: u64,
        selection: Selection,
        player: &PlayerSelection,
        library: &super::library::Library,
        spectating: bool,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let room = self.room(id).ok_or("room no longer exists")?.clone();
        self.join_invitation(room, selection, player, library, spectating)
    }
    pub fn join_invitation(
        &mut self,
        room: nfm_net::rooms::Room,
        selection: Selection,
        player: &PlayerSelection,
        library: &super::library::Library,
        spectating: bool,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let directory = self.directory.as_ref().ok_or("not connected to server")?;
        if !spectating && (room.racing || room.players >= room.capacity) {
            return Err("room is racing or full".into());
        }
        let (player, source) = if spectating {
            (player.clone(), None)
        } else {
            library.network_player(selection, player)?
        };
        let mut lobby = if spectating {
            Lobby::spectate_as(room.address, player, directory.nonce, room.key)?
        } else {
            Lobby::join_as(room.address, player, directory.nonce, room.key)?
        };
        lobby.set_directory(room.server);
        self.address = room.server.to_string();
        if let Some(directory) = self.directory.as_mut() {
            directory.redirect_to(room.server)?;
        }
        if let Some(source) = source {
            lobby.share_car(source)?;
        }
        self.content_root = Some(library.root.clone());
        self.host_options = None;
        self.cached_view = None;
        self.cached_manifest = None;
        self.cache = None;
        self.operation = None;
        self.received = None;
        self.receive_failed = false;
        self.lobby = Some(lobby);
        self.error = None;
        Ok(())
    }
    pub fn cycle(&mut self, page: Page, next: bool) {
        let options = Choice::options(page, self.choice);
        let index = options
            .iter()
            .position(|c| *c == self.choice.selected(page))
            .unwrap_or(0);
        self.choice = options[(index + if next { 1 } else { options.len() - 1 }) % options.len()];
    }
    pub fn connect(
        &mut self,
        selection: &Selection,
        player: &PlayerSelection,
        defaults: &nfm_content::RaceOptions,
        library: &super::library::Library,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if self.choice == Choice::Server {
            return Err(
                "Dedicated servers use the authoritative connection, not a peer lobby".into(),
            );
        }
        let (player, source) = if self.choice == Choice::SpectateCasual {
            (player.clone(), None)
        } else {
            library.network_player(*selection, player)?
        };
        let mut lobby = if self.choice.hosting() {
            let bind = if self.address.trim().is_empty() {
                SocketAddr::from(([0, 0, 0, 0], nfm_net::lobby::DEFAULT_PORT))
            } else {
                self.address.trim().parse::<SocketAddr>().or_else(|_| {
                    self.address
                        .trim()
                        .parse::<IpAddr>()
                        .map(|ip| SocketAddr::new(ip, nfm_net::lobby::DEFAULT_PORT))
                })?
            };
            let transport = self
                .native_host
                .take()
                .map_or(nfm_net::link::Network::Ip, nfm_net::link::Network::Nearby);
            let bind = match &transport {
                nfm_net::link::Network::Ip => bind.into(),
                nfm_net::link::Network::Nearby(hub) => nfm_net::NativeAddress {
                    node: hub.id(),
                    port: nfm_net::lobby::DEFAULT_PORT,
                }
                .into(),
            };
            Lobby::host_on(
                transport,
                bind,
                self.choice.kind(),
                Settings {
                    stage: u8::try_from(selection.stage.min(31) + 1)?,
                    custom_stage: (selection.stage >= 32)
                        .then(|| library.stages[selection.stage].key.clone()),
                    tick_hz: defaults.tick_hz,
                    experimental_scaling: defaults.experimental_scaling,
                    contact_history: defaults.contact_history,
                    scheduled_roughness: defaults.scheduled_roughness,
                    ai_planning_interval_ticks: defaults.ai_planning_interval_ticks,
                    java_bug_fixes: defaults.java_bug_fixes,
                    laps: defaults.laps,
                    ..Default::default()
                },
                player,
            )?
        } else if let Some(stream) = self.take_connection() {
            Lobby::from_stream(stream, player, self.choice == Choice::SpectateCasual)?
        } else if self.choice == Choice::SpectateCasual {
            Lobby::spectate(self.join_address()?, player)?
        } else {
            Lobby::join(self.join_address()?, player)?
        };
        if self.choice.hosting() {
            lobby.set_listed(self.listed)?;
        }
        if let Some(source) = source {
            lobby.share_car(source)?;
        }
        self.content_root = Some(library.root.clone());
        self.host_options = None;
        self.cached_view = None;
        self.cached_manifest = None;
        self.cache = None;
        self.operation = None;
        self.received = None;
        self.receive_failed = false;
        self.installed = false;
        self.lobby = Some(lobby);
        self.error = None;
        Ok(())
    }
    pub fn select(
        &mut self,
        selection: &Selection,
        player: &PlayerSelection,
        ready: bool,
        library: &super::library::Library,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let Some(lobby) = self.lobby.as_mut() else {
            return Ok(());
        };
        let (player, source) = library.network_player(*selection, player)?;
        if let Some(source) = source {
            lobby.share_car(source)?;
        }
        lobby.select(player, ready)?;
        Ok(())
    }
    pub fn ready(&self) -> bool {
        self.lobby
            .as_ref()
            .and_then(|l| {
                l.view()
                    .and_then(|v| v.members.iter().find(|m| m.id == l.local_id()))
            })
            .is_some_and(|m| m.ready)
    }
    fn options_for_view(
        view: &nfm_net::lobby::View,
        host_options: Option<&nfm_content::RaceOptions>,
        content_root: Option<&std::path::PathBuf>,
        defaults: &nfm_content::RaceOptions,
    ) -> Result<nfm_content::RaceOptions, Box<dyn std::error::Error>> {
        let mut options = host_options.unwrap_or(defaults).clone();
        options.seed = defaults.seed;
        options.stage = view
            .settings
            .custom_stage
            .clone()
            .unwrap_or_else(|| view.settings.stage.to_string());
        if view.settings.custom_stage.is_some()
            || view.members.iter().any(|member| {
                member
                    .selection
                    .car
                    .as_ref()
                    .is_some_and(|key| !nfm_sim::catalog::CAR_NAMES.contains(&key.as_str()))
            })
        {
            options.directory = content_root.cloned();
        }
        options.bots = view.bot_count();
        // A previous host may have supplied one profile per bot for a different roster.
        if options.ai.len() > 1 && options.ai.len() != usize::from(options.bots) {
            options.ai.clear();
        }
        options.laps = view.settings.laps;
        options.tick_hz = view.settings.tick_hz;
        options.experimental_scaling = view.settings.experimental_scaling;
        options.contact_history = view.settings.contact_history;
        options.scheduled_roughness = view.settings.scheduled_roughness;
        options.ai_planning_interval_ticks = view.settings.ai_planning_interval_ticks;
        options.java_bug_fixes = view.settings.java_bug_fixes;
        super::opponents::finalize(&mut options)?;
        let mut opponents: Vec<_> = nfm_sim::catalog::CAR_NAMES
            .iter()
            .filter(|name| {
                !view
                    .members
                    .iter()
                    .any(|m| m.selection.car.as_deref() == Some(**name))
            })
            .copied()
            .collect();
        if opponents.is_empty() {
            opponents.extend(nfm_sim::catalog::CAR_NAMES);
        }
        fastrand::shuffle(&mut opponents);
        options.cars = std::iter::repeat_n(
            nfm_sim::catalog::CAR_NAMES[0].to_owned(),
            view.members.len(),
        )
        .chain(
            opponents
                .iter()
                .cycle()
                .take(usize::from(options.bots))
                .map(|name| (*name).to_owned()),
        )
        .collect();
        options.paint.clear();
        options.names.clear();
        options
            .with_players(
                &view
                    .members
                    .iter()
                    .map(|m| m.selection.clone())
                    .collect::<Vec<_>>(),
            )
            .map_err(Into::into)
    }
    pub fn start(
        &mut self,
        defaults: &nfm_content::RaceOptions,
    ) -> Result<(), Box<dyn std::error::Error>> {
        self.request_operation(operation::Kind::Start, defaults)?;
        Ok(())
    }
    pub fn toggle_spectating(
        &mut self,
        selection: Selection,
        player: &PlayerSelection,
        library: &super::library::Library,
        defaults: &nfm_content::RaceOptions,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let spectating = !self
            .lobby
            .as_ref()
            .ok_or("not connected to room")?
            .is_spectator();
        let (player, source) = library.network_player(selection, player)?;
        if self.lobby.as_ref().is_some_and(Lobby::is_host) {
            self.request_operation(
                operation::Kind::Role {
                    spectating,
                    player,
                    source,
                },
                defaults,
            )?;
            return Ok(());
        }
        let lobby = self.lobby.as_mut().unwrap();
        if let Some(source) = source {
            lobby.share_car(source)?;
        }
        lobby.set_spectating(spectating, player)?;
        Ok(())
    }
    pub fn transfer_host(
        &mut self,
        target: u64,
        defaults: &nfm_content::RaceOptions,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if !self.lobby.as_ref().is_some_and(Lobby::is_host) {
            return Err("only the host can transfer lobby ownership".into());
        }
        self.request_operation(operation::Kind::Transfer(target), defaults)?;
        Ok(())
    }
    fn receive_host_content(
        &mut self,
        library: &mut super::library::Library,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let Some(lobby) = self.lobby.as_mut() else {
            return Ok(());
        };
        if let Some((players, bytes)) = lobby.take_host_content() {
            self.cached_view = None;
            self.cached_manifest = None;
            self.cache = None;
            if let Some(operation) = &mut self.operation {
                operation.wait_for_content();
            }
            self.received = Some(content::Pending::start(bytes, players, library.clone()));
        }
        if let Some(result) = self.received.as_mut().and_then(content::Pending::poll) {
            self.received = None;
            let (loaded, options) = match result {
                Ok(loaded) => loaded,
                Err(error) => {
                    self.operation = None;
                    return Err(std::io::Error::other(error).into());
                }
            };
            *library = loaded;
            self.content_root.clone_from(&options.directory);
            self.host_options = Some(options);
        }
        Ok(())
    }
    fn install_launch_content(
        &mut self,
        selection: &mut Selection,
        library: &mut super::library::Library,
    ) -> Result<bool, String> {
        if self.received.is_none() {
            let launch = self.launch.as_mut().ok_or("missing committed lobby")?;
            let players = launch.view.players().map_err(|error| error.to_string())?;
            self.received = Some(content::Pending::start(
                launch.manifest.clone(),
                players,
                library.clone(),
            ));
        }
        let Some(result) = self.received.as_mut().and_then(content::Pending::poll) else {
            return Ok(false);
        };
        self.received = None;
        let (loaded, options) = result?;
        let launch = self.launch.as_ref().ok_or("missing committed lobby")?;
        let slot = launch
            .view
            .members
            .iter()
            .position(|member| member.id == launch.local)
            .or_else(|| launch.is_spectator().then_some(0))
            .ok_or("missing lobby member")?;
        let key = options
            .cars
            .get(if options.cars.len() == 1 { 0 } else { slot })
            .ok_or("missing player car")?;
        selection.car = loaded
            .cars
            .iter()
            .position(|entry| &entry.key == key)
            .unwrap_or(0);
        selection.stage = loaded
            .stages
            .iter()
            .position(|entry| entry.key == options.stage)
            .unwrap_or(0);
        *library = loaded;
        self.launch_options = Some(options);
        Ok(true)
    }
    fn sync_stage(&self, selection: &mut Selection, library: &super::library::Library) {
        if let Some(view) = self.lobby.as_ref().and_then(Lobby::view) {
            let stage = if let Some(key) = &view.settings.custom_stage {
                let Some(stage) = library.stages.iter().position(|entry| &entry.key == key) else {
                    return;
                };
                stage
            } else {
                usize::from(view.settings.stage - 1)
            };
            if selection.stage != stage {
                selection.stage = stage;
            }
        }
    }
    pub fn select_stage(
        &mut self,
        index: usize,
        library: &super::library::Library,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let Some(lobby) = self.lobby.as_mut().filter(|lobby| lobby.is_host()) else {
            return Ok(());
        };
        let mut settings = lobby.view().ok_or("missing lobby view")?.settings.clone();
        let stage = u8::try_from(index.min(31) + 1)?;
        let custom_stage = (index >= 32).then(|| library.stages[index].key.clone());
        if settings.stage != stage || settings.custom_stage != custom_stage {
            settings.laps = None;
        }
        settings.stage = stage;
        settings.custom_stage = custom_stage;
        lobby.settings(settings)?;
        if library.stages[index]
            .path
            .as_ref()
            .is_some_and(|path| path.source() != &bevy::asset::io::AssetSourceId::from("received"))
        {
            self.content_root = Some(library.root.clone());
            self.host_options = None;
            self.cached_view = None;
            self.cache = None;
        }
        Ok(())
    }
    pub fn edit_settings(&mut self, action: Action) -> Result<(), Box<dyn std::error::Error>> {
        let Some(lobby) = self.lobby.as_mut().filter(|l| l.is_host()) else {
            return Ok(());
        };
        let view = lobby.view().unwrap();
        let mut settings = view.settings.clone();
        match action {
            Action::Bots => {
                let limit = view.bot_limit();
                if limit == 0 {
                    return Ok(());
                }
                settings.bots = if settings.fills_bots() {
                    0
                } else if settings.bots >= limit {
                    nfm_net::lobby::FILL_BOTS
                } else {
                    settings.bots + 1
                };
            }
            Action::Laps => {
                settings.laps = match settings.laps {
                    None => Some(1),
                    Some(15) => None,
                    Some(n) => Some(n + 1),
                }
            }
            Action::Capacity => {
                let next = if settings.capacity.get() == nfm_net::lobby::MAX_DRIVERS {
                    view.members.len().max(*nfm_net::lobby::CAPACITIES.start())
                } else {
                    settings.capacity.get() + 1
                };
                settings.capacity = PlayerCount::new(next)?;
            }
            _ => return Ok(()),
        }
        lobby.settings(settings)?;
        Ok(())
    }
    fn poll_directory(&mut self) {
        if let Some(directory) = self.directory.as_mut() {
            match directory.poll() {
                Ok(()) => {
                    if self.choice == Choice::Server {
                        self.address = directory.address.to_string();
                    }
                    if let Some(error) = directory.error.take() {
                        self.error = Some(error);
                    }
                }
                Err(error) => {
                    self.error = Some(error.to_string());
                    self.directory = None;
                }
            }
        }
    }
    fn poll_invitation(
        &mut self,
        page: &mut Page,
        selection: Selection,
        player: &PlayerSelection,
        library: &super::library::Library,
    ) {
        let invitation = self
            .directory
            .as_mut()
            .and_then(nfm_net::rooms::Client::take_invitation);
        let Some((room, spectating)) = invitation else {
            return;
        };
        if *page == Page::RoomKey {
            self.selected_room = Some(room.id);
            self.private_room = Some(room);
            *page = Page::RoomDetails;
        } else if *page == Page::HostRoom {
            match self.join_invitation(room, selection, player, library, spectating) {
                Ok(()) => *page = Page::Lobby,
                Err(error) => self.error = Some(error.to_string()),
            }
        }
    }
    fn poll_loading_lobby(&mut self, page: &mut Page) {
        // Keep the reliable control channel alive while any player is loading.
        // A race can also return to its lobby before a slow client finishes.
        if self.launch.is_some() && self.lobby.is_some() {
            let result = (|| -> nfm_net::Result<bool> {
                let lobby = self.lobby.as_mut().ok_or(nfm_net::Error::MatchChanged)?;
                lobby.poll()?;
                Ok(lobby.returning())
            })();
            match result {
                Ok(true) => {
                    // The launch owns the UDP handle; drop it before the lobby
                    // resumes its receiver on the same reserved endpoint.
                    self.launch = None;
                    self.launch_options = None;
                    self.received = None;
                    self.receive_failed = false;
                    self.installed = false;
                    match self.lobby.as_mut().unwrap().resume() {
                        Ok(()) => *page = Page::Lobby,
                        Err(error) => {
                            self.clear_lobby();
                            self.error = Some(error.to_string());
                            *page = Page::Lobby;
                        }
                    }
                }
                Ok(false) => {}
                Err(error) => {
                    self.clear_lobby();
                    self.error = Some(error.to_string());
                    *page = Page::Lobby;
                }
            }
        }
    }
    pub fn leave(
        &mut self,
        defaults: &nfm_content::RaceOptions,
    ) -> Result<bool, Box<dyn std::error::Error>> {
        if self
            .operation
            .as_ref()
            .is_some_and(operation::Pending::leaving)
        {
            return Ok(false);
        }
        // Back cancels an uncommitted start or transfer.
        self.operation = None;
        if self.lobby.as_ref().is_some_and(Lobby::is_host) {
            return self.request_operation(operation::Kind::Leave, defaults);
        }
        if let Some(lobby) = &mut self.lobby {
            let _ = lobby.leave();
        }
        self.clear_lobby();
        Ok(true)
    }
    fn clear_lobby(&mut self) {
        self.lobby = None;
        self.installed = false;
        self.launch = None;
        self.launch_options = None;
        self.host_options = None;
        self.cached_view = None;
        self.cached_manifest = None;
        self.cache = None;
        self.operation = None;
        self.received = None;
        self.receive_failed = false;
        self.error = None;
    }
}
pub(super) fn poll(
    mut network: ResMut<NetworkMenu>,
    mut selection: ResMut<Selection>,
    mut actions: MessageWriter<Action>,
    mut page: ResMut<Page>,
    preview: (
        Res<PreviewStatus>,
        Option<Res<Scene>>,
        Res<crate::race::LocalPlayer>,
        Res<super::Defaults>,
    ),
    mut library: ResMut<super::library::Library>,
) {
    let (status, scene, player, defaults) = preview;
    network.poll_connection(*page, &mut actions);
    network.poll_directory();
    network.poll_invitation(&mut page, *selection, &player.0, &library);
    network.poll_loading_lobby(&mut page);
    if network.launch.is_some() {
        if !network.installed {
            if network.receive_failed {
                return;
            }
            match network.install_launch_content(&mut selection, &mut library) {
                Ok(true) => network.installed = true,
                Ok(false) => return,
                Err(error) => {
                    network.error = Some(error);
                    network.receive_failed = true;
                    return;
                }
            }
        }
        if *page != Page::Starting
            && matches!(*status, PreviewStatus::Ready)
            && scene
                .as_ref()
                .is_some_and(|scene| scene.selection == *selection)
        {
            actions.write(Action::NetworkStart);
        }
        return;
    }
    let Some(lobby) = network.lobby.as_mut() else {
        network.received = None;
        network.operation = None;
        return;
    };
    if let Err(error) = lobby.poll() {
        network.clear_lobby();
        network.error = Some(error.to_string());
        *page = Page::Lobby;
        return;
    }
    if let Some(address) = network.lobby.as_ref().and_then(Lobby::directory) {
        network.address = address.to_string();
        if let Some(directory) = network.directory.as_mut() {
            let _ = directory.redirect_to(address);
        }
    }
    if let Err(error) = network.receive_host_content(&mut library) {
        network.error = Some(error.to_string());
        return;
    }
    match network.poll_operation() {
        Ok(true) => {
            actions.write(Action::Back);
            return;
        }
        Ok(false) => {}
        Err(error) => network.error = Some(error.to_string()),
    }
    if let Err(error) = network.cache_options(&defaults.race) {
        debug!(%error, "waiting for succession content");
    }
    let lobby = network.lobby.as_mut().unwrap();
    if let Some(notice) = lobby.take_notice() {
        network.error = Some(notice);
    }
    network.sync_stage(&mut selection, &library);
    let result = network.lobby.as_mut().unwrap().take_launch();
    match result {
        Ok(Some(launch)) => {
            network.installed = false;
            network.operation = None;
            network.received = None;
            network.receive_failed = false;
            network.launch_options = None;
            network.launch = Some(launch);
        }
        Ok(None) => {}
        Err(error) => {
            network.clear_lobby();
            network.error = Some(error.to_string());
            *page = Page::Lobby;
        }
    }
}
/// Keep the launch socket out of configuration; only the committed lobby owns it.
#[derive(Resource)]
pub(crate) struct PreparedLobby(pub Option<(Launch, nfm_content::RaceOptions)>);
pub(super) fn launch(
    launch: Launch,
    options: nfm_content::RaceOptions,
    commands: &mut Commands,
    plugin: &mut crate::race::RacePlugin,
) -> nfm_net::Result<()> {
    if !launch.is_spectator() && launch.view.kind == Kind::Authoritative {
        plugin.launch = nfm_config::LaunchMode::AuthoritativeJoin {
            server: launch.host.socket()?,
        };
    } else {
        // A committed lobby is a complete launch source. Keep the explicit-file
        // launch defaults separate; native peers do not need a dummy IP config.
        commands.insert_resource(PreparedLobby(Some((launch, options))));
    }
    Ok(())
}

/// Drop any unconsumed peer launch socket before another menu session.
pub(super) fn cleanup(mut commands: Commands) {
    commands.remove_resource::<PreparedLobby>();
}
