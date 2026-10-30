//! Menu intent and lobby coordination; race simulation starts only after commit.
mod cache;
use super::{Action, Page, PreviewStatus, Selection, preview::Scene};
use bevy::prelude::*;
use nfm_net::lobby::{Kind, Launch, Lobby, Settings};
use nfm_sim::{player::PlayerSelection, roster::PlayerCount};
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
    pub address: String,
    connecting: Option<PendingConnection>,
    connected: Option<(String, Choice, nfm_runtime::TcpStream)>,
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
    installed: bool,
    pub(super) content_root: Option<std::path::PathBuf>,
    host_options: Option<nfm_content::RaceOptions>,
    cached_generation: Option<(u64, u64)>,
    cache: Option<cache::Pending>,
}
struct PendingConnection {
    input: String,
    choice: Choice,
    attempt: nfm_net::address::Connecting,
}
/// The reliable lobby channel outlives individual gameplay sessions.
#[derive(Resource)]
pub(crate) struct Session {
    lobby: Option<Lobby>,
    server: Option<SocketAddr>,
    choice: Choice,
    content_root: Option<std::path::PathBuf>,
    host_options: Option<nfm_content::RaceOptions>,
    library: super::library::Library,
    selection: Selection,
    request: bool,
    error: Option<String>,
    last_spectator_update: Option<std::time::Instant>,
}
impl Drop for Session {
    fn drop(&mut self) {
        if let Some(lobby) = &mut self.lobby {
            let _ = lobby.leave();
        }
    }
}
impl Session {
    #[cfg(test)]
    pub(super) fn crash_control(&mut self) {
        // Simulate process loss, bypassing graceful departure in Drop.
        drop(self.lobby.take());
    }
    pub(super) fn rejoin_context(&self) -> Option<(&Lobby, Choice, Option<SocketAddr>)> {
        self.lobby
            .as_ref()
            .map(|lobby| (lobby, self.choice, self.server))
    }
    pub(crate) fn recovering(&self) -> bool {
        self.lobby.as_ref().is_some_and(Lobby::recovering)
    }
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
    pub fn is_host(&self) -> bool {
        self.lobby.as_ref().is_some_and(Lobby::is_host)
    }
    pub fn request_return(&mut self) {
        if self.is_host() {
            self.request = true;
        }
    }
}
impl NetworkMenu {
    pub(super) fn rejoining(
        lobby: Lobby,
        target: &super::rejoin::Target,
        library: &super::library::Library,
    ) -> nfm_net::Result<Self> {
        Ok(Self {
            choice: target.choice,
            address: target.server.unwrap_or(target.ticket.host).to_string(),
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
    fn endpoint(&self) -> nfm_net::Result<nfm_net::address::Address> {
        let port = if self.choice == Choice::Server {
            nfm_config::Server::default().bind.port()
        } else {
            nfm_net::lobby::DEFAULT_PORT
        };
        nfm_net::address::Address::parse(&self.address, port)
    }
    pub fn can_join(&self) -> bool {
        matches!(
            self.choice,
            Choice::Server | Choice::JoinCasual | Choice::SpectateCasual
        ) && self.connecting.is_none()
            && self.endpoint().is_ok()
    }
    pub fn connecting(&self) -> bool {
        self.connecting.is_some()
    }
    pub fn cancel_connection(&mut self) {
        self.connecting = None;
        self.connected = None;
    }
    pub fn join_address(&self) -> nfm_net::Result<SocketAddr> {
        if let nfm_net::address::Address::Socket(address) = self.endpoint()? {
            return Ok(address);
        }
        self.connected_address()
            .ok_or(nfm_net::Error::Setup("hostname has not been connected"))
    }
    pub fn connected_address(&self) -> Option<SocketAddr> {
        self.connected
            .as_ref()
            .filter(|(input, choice, _)| input == &self.address && *choice == self.choice)
            .and_then(|(_, _, stream)| stream.peer_addr().ok())
    }
    /// Return true once the entered endpoint is ready for connection.
    pub fn prepare_connection(&mut self) -> nfm_net::Result<bool> {
        if self.join_address().is_ok() {
            return Ok(true);
        }
        if self.connecting.is_none() {
            self.connecting = Some(PendingConnection {
                input: self.address.clone(),
                choice: self.choice,
                attempt: self.endpoint()?.connect()?,
            });
        }
        Ok(false)
    }
    fn poll_connection(&mut self, page: Page, actions: &mut MessageWriter<Action>) {
        let Some(pending) = self.connecting.as_mut() else {
            return;
        };
        if page != Page::Address || pending.input != self.address || pending.choice != self.choice {
            self.cancel_connection();
            return;
        }
        let Some(result) = pending.attempt.poll() else {
            return;
        };
        let pending = self.connecting.take().unwrap();
        match result {
            Ok(stream) => {
                self.connected = Some((pending.input, pending.choice, stream));
                actions.write(Action::Connected);
            }
            Err(error) => self.error = Some(format!("Cannot connect: {error}")),
        }
    }

    fn take_connection(&mut self) -> Option<nfm_runtime::TcpStream> {
        self.connected_address()?;
        self.connected.take().map(|(_, _, stream)| stream)
    }
    pub fn browse_server(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.directory = Some(if let Some(stream) = self.take_connection() {
            nfm_net::rooms::Client::from_stream(stream)?
        } else {
            nfm_net::rooms::Client::connect(self.join_address()?)?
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
        self.cached_generation = None;
        self.cache = None;
        self.lobby = Some(lobby);
        self.error = None;
        Ok(())
    }
    pub fn retain_session(
        &mut self,
        commands: &mut Commands,
        library: &super::library::Library,
        selection: Selection,
    ) {
        if let Some(lobby) = self.lobby.take() {
            let server = (self.choice == Choice::Server)
                .then(|| lobby.directory().or_else(|| self.join_address().ok()))
                .flatten();
            commands.insert_resource(Session {
                lobby: Some(lobby),
                server,
                choice: self.choice,
                content_root: self.content_root.clone(),
                host_options: self.host_options.clone(),
                library: library.clone(),
                selection,
                request: false,
                error: None,
                last_spectator_update: None,
            });
        }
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
            Lobby::host(
                bind,
                self.choice.kind(),
                Settings {
                    stage: u8::try_from(selection.stage.min(31) + 1)?,
                    custom_stage: (selection.stage >= 32)
                        .then(|| library.stages[selection.stage].key.clone()),
                    tick_hz: defaults.tick_hz,
                    experimental_scaling: defaults.experimental_scaling,
                    scheduled_roughness: defaults.scheduled_roughness,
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
        if let Some(source) = source {
            lobby.share_car(source)?;
        }
        self.content_root = Some(library.root.clone());
        self.host_options = None;
        self.cached_generation = None;
        self.cache = None;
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
    pub fn options(
        &self,
        defaults: &nfm_content::RaceOptions,
    ) -> Result<nfm_content::RaceOptions, Box<dyn std::error::Error>> {
        let view = self
            .lobby
            .as_ref()
            .and_then(Lobby::view)
            .ok_or("lobby is still connecting")?;
        let mut options = self.host_options.as_ref().unwrap_or(defaults).clone();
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
            options.directory.clone_from(&self.content_root);
        }
        options.bots = view.settings.bots;
        options.laps = view.settings.laps;
        options.tick_hz = view.settings.tick_hz;
        options.experimental_scaling = view.settings.experimental_scaling;
        options.scheduled_roughness = view.settings.scheduled_roughness;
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
        let manifest = self.pack(defaults)?;
        self.lobby
            .as_mut()
            .ok_or("lobby is not connected")?
            .start(manifest)?;
        Ok(())
    }
    pub fn prepare_succession(
        &mut self,
        defaults: &nfm_content::RaceOptions,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if self.lobby.as_ref().is_some_and(Lobby::is_host) {
            let bytes = self.pack(defaults)?;
            self.lobby.as_mut().unwrap().cache_content(bytes)?;
        }
        Ok(())
    }
    pub fn toggle_spectating(
        &mut self,
        selection: Selection,
        player: &PlayerSelection,
        library: &super::library::Library,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let spectating = !self
            .lobby
            .as_ref()
            .ok_or("not connected to room")?
            .is_spectator();
        let (player, source) = library.network_player(selection, player)?;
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
        let manifest = self.pack(defaults)?;
        self.lobby
            .as_mut()
            .unwrap()
            .transfer_host(target, manifest)?;
        Ok(())
    }
    fn pack(
        &self,
        defaults: &nfm_content::RaceOptions,
    ) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let options = self.options(defaults)?;
        let lobby = self.lobby.as_ref().ok_or("lobby is not connected")?;
        Ok(nfm_content::manifest::Manifest::pack_with_cars(
            &options,
            lobby.view().ok_or("missing lobby view")?.players()?,
            options.directory.as_deref(),
            &lobby.shared_cars(),
        )?
        .encode()?)
    }
    fn receive_host_content(
        &mut self,
        library: &mut super::library::Library,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let Some(lobby) = self.lobby.as_mut() else {
            return Ok(());
        };
        let Some((players, bytes)) = lobby.take_host_content() else {
            return Ok(());
        };
        let options = nfm_content::manifest::Manifest::decode(&bytes, players)?.local_options()?;
        library.install_received(&options)?;
        self.content_root.clone_from(&options.directory);
        self.host_options = Some(options);
        Ok(())
    }
    fn sync_stage(&self, selection: &mut Selection, library: &super::library::Library) {
        if let Some(view) = self.lobby.as_ref().and_then(Lobby::view) {
            let stage = view
                .settings
                .custom_stage
                .as_ref()
                .and_then(|key| library.stages.iter().position(|entry| &entry.key == key))
                .unwrap_or_else(|| usize::from(view.settings.stage - 1));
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
        settings.stage = u8::try_from(index.min(31) + 1)?;
        settings.custom_stage = (index >= 32).then(|| library.stages[index].key.clone());
        lobby.settings(settings)?;
        if library.stages[index]
            .path
            .as_ref()
            .is_some_and(|path| path.source() != &bevy::asset::io::AssetSourceId::from("received"))
        {
            self.content_root = Some(library.root.clone());
            self.host_options = None;
            self.cached_generation = None;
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
            Action::TickRate(next) if view.kind == Kind::Casual => {
                settings.tick_hz = settings
                    .tick_hz
                    .saturating_add_signed(if next { 1 } else { -1 })
                    .clamp(20, 240);
            }
            Action::Bots => settings.bots = (settings.bots + 1) % 7,
            Action::Laps => {
                settings.laps = match settings.laps {
                    None => Some(1),
                    Some(15) => None,
                    Some(n) => Some(n + 1),
                }
            }
            Action::Capacity => {
                let capacities: Vec<_> = [2, 3, 4, 5, 6, 7, 8, 12, 16, 24, 32, 64, 128, 256]
                    .into_iter()
                    .filter(|n| {
                        *n >= view.members.len()
                            && *n + usize::from(settings.bots) <= nfm_sim::roster::MAX_PLAYERS
                    })
                    .collect();
                let next = capacities
                    .iter()
                    .copied()
                    .find(|n| *n > settings.capacity.get())
                    .or_else(|| capacities.first().copied())
                    .ok_or("no available lobby capacity")?;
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
    fn poll_loading_spectator(&mut self, page: &mut Page) {
        // A watcher may still be loading when the players return to the lobby.
        // Keep polling the reliable channel throughout that transition.
        if self.launch.is_some() && self.lobby.as_ref().is_some_and(Lobby::is_spectator) {
            let result = (|| -> nfm_net::Result<bool> {
                let lobby = self.lobby.as_mut().ok_or(nfm_net::Error::MatchChanged)?;
                lobby.poll()?;
                if lobby.returning() {
                    lobby.resume()?;
                    return Ok(true);
                }
                Ok(false)
            })();
            match result {
                Ok(true) => {
                    self.launch = None;
                    self.installed = false;
                    *page = Page::Lobby;
                }
                Ok(false) => {}
                Err(error) => {
                    self.error = Some(error.to_string());
                    self.launch = None;
                    self.lobby = None;
                    *page = Page::Lobby;
                }
            }
        }
    }
    pub fn leave(&mut self, defaults: &nfm_content::RaceOptions) {
        if self.lobby.as_ref().is_some_and(Lobby::is_host)
            && let Ok(manifest) = self.pack(defaults)
        {
            let _ = self.lobby.as_mut().unwrap().cache_content(manifest);
        }
        if let Some(lobby) = &mut self.lobby {
            let _ = lobby.leave();
        }
        self.lobby = None;
        self.launch = None;
        self.host_options = None;
        self.cached_generation = None;
        self.cache = None;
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
    network.poll_loading_spectator(&mut page);
    if network.launch.is_some() {
        if !network.installed {
            let result = (|| -> Result<(), Box<dyn std::error::Error>> {
                let launch = network.launch.as_ref().unwrap();
                let options = nfm_content::manifest::Manifest::decode(
                    &launch.manifest,
                    launch.view.players()?,
                )?
                .local_options()?;
                library.install_received(&options)?;
                selection.stage = library
                    .stages
                    .iter()
                    .position(|entry| entry.key == options.stage)
                    .unwrap_or(0);
                let slot = launch
                    .view
                    .members
                    .iter()
                    .position(|member| member.id == launch.local)
                    .or_else(|| launch.is_spectator().then_some(0))
                    .ok_or("missing lobby member")?;
                let key = &options.cars[if options.cars.len() == 1 { 0 } else { slot }];
                selection.car = library
                    .cars
                    .iter()
                    .position(|entry| &entry.key == key)
                    .unwrap_or(0);
                Ok(())
            })();
            match result {
                Ok(()) => network.installed = true,
                Err(error) => {
                    network.error = Some(error.to_string());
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
        return;
    };
    if let Err(error) = lobby.poll() {
        network.error = Some(error.to_string());
        network.lobby = None;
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
            network.launch = Some(launch);
        }
        Ok(None) => {}
        Err(error) => {
            network.error = Some(error.to_string());
            network.lobby = None;
            *page = Page::Lobby;
        }
    }
}
/// Keep the launch socket out of configuration; only the committed lobby owns it.
#[derive(Resource)]
pub(crate) struct PreparedLobby(pub Option<Launch>);
pub(super) fn launch(
    launch: Launch,
    commands: &mut Commands,
    plugin: &mut crate::race::RacePlugin,
) {
    if launch.is_spectator() {
        commands.insert_resource(PreparedLobby(Some(launch)));
        return;
    }
    if launch.view.kind == Kind::Authoritative {
        plugin.launch = nfm_config::LaunchMode::AuthoritativeJoin {
            server: launch.host,
        };
        return;
    }
    plugin.launch = nfm_config::LaunchMode::CasualJoin {
        host: launch.host,
        bind: None,
        advertise: None,
    };
    commands.insert_resource(PreparedLobby(Some(launch)));
}

/// Drop any unconsumed peer launch socket before another menu session.
pub(super) fn cleanup(mut commands: Commands) {
    commands.remove_resource::<PreparedLobby>();
}

/// Poll control traffic even when GGRS owns the gameplay UDP socket.
pub(super) fn poll_session(
    mut session: Option<ResMut<Session>>,
    mut phase: ResMut<NextState<crate::race::RacePhase>>,
    mut race: Option<ResMut<crate::race::Race>>,
) {
    let Some(session) = session.as_deref_mut() else {
        return;
    };
    if session.error.is_some() {
        return;
    }
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        let lobby = session.lobby.as_mut().ok_or("missing session lobby")?;
        if session.request && !lobby.recovering() {
            lobby.return_to_lobby()?;
            session.request = false;
        }
        lobby.poll()?;
        if let Some(address) = lobby.directory() {
            session.server = Some(address);
        }
        if !lobby.recovering()
            && let Some(view) = lobby.view().filter(|v| v.kind == Kind::Casual)
            && let Some(race) = race.as_deref_mut()
            && let crate::race::Mode::Network(connection) = &mut race.mode
        {
            for id in &view.departed {
                if let Some(slot) = view.members.iter().position(|m| m.id == *id) {
                    connection.disconnect_player(u8::try_from(slot).expect("bounded roster"))?;
                }
            }
        }
        let now = std::time::Instant::now();
        if lobby.view().is_some_and(|v| {
            v.kind == Kind::Casual && lobby.spectator_source() == Some(lobby.local_id())
        }) && session
            .last_spectator_update
            .is_none_or(|last| now.duration_since(last) >= std::time::Duration::from_millis(50))
            && lobby.view().is_some_and(|v| !v.spectators.is_empty())
            && let Some(snapshot) = race.as_ref().and_then(|r| r.official_snapshot())
        {
            lobby.publish_spectator_state(
                snapshot.frame,
                nfm_net::spectator::State::capture(snapshot).encode()?,
            );
            session.last_spectator_update = Some(now);
        }
        if let Some(race) = race.as_deref_mut().filter(|r| r.is_spectator())
            && let Some(bytes) = lobby.take_spectator_state()
        {
            race.receive_spectator(&bytes)?;
        }
        if lobby.returning() {
            phase.set_if_different(crate::race::RacePhase::Menu);
        }
        Ok(())
    })();
    if let Err(error) = result {
        warn!(%error, "lobby control channel stopped");
        if let Some(race) = race.as_deref_mut().filter(|r| r.is_spectator()) {
            race.error = Some(error.to_string());
        }
        session.error = Some(error.to_string());
    }
}
/// Race and authority cleanup release UDP ports before the lobby reacquires them.
pub(super) fn resume_session(
    mut commands: Commands,
    mut session: Option<ResMut<Session>>,
    mut network: ResMut<NetworkMenu>,
    mut page: ResMut<Page>,
    mut library: ResMut<super::library::Library>,
    mut selection: ResMut<Selection>,
    mut browser: ResMut<super::browse::Browser>,
) {
    let Some(session) = session.as_deref_mut() else {
        return;
    };
    commands.remove_resource::<Session>();
    let Some(mut lobby) = session.lobby.take() else {
        return;
    };
    if !lobby.returning() {
        if let Err(error) = lobby.leave() {
            warn!(%error, "could not deliver room departure");
        }
        return;
    }
    match lobby.resume() {
        Ok(()) => {
            *library = session.library.clone();
            *selection = session.selection;
            browser.align(*selection);
            *network = NetworkMenu {
                choice: session.choice,
                directory: session
                    .server
                    .and_then(|address| nfm_net::rooms::Client::connect(address).ok()),
                address: session.server.map_or_else(String::new, |s| s.to_string()),
                content_root: session.content_root.clone(),
                host_options: session.host_options.clone(),
                lobby: Some(lobby),
                ..Default::default()
            };
        }
        Err(error) => {
            network.error = Some(error.to_string());
        }
    }
    *page = Page::Lobby;
}
