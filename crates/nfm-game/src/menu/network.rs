//! Menu intent and lobby coordination; race simulation starts only after commit.
mod authority;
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
    JoinNormal,
    HostNormal,
    JoinCasual,
    HostCasual,
}
impl Choice {
    pub fn options(page: Page, choice: Self) -> &'static [Self] {
        match page {
            Page::Home => &[Self::Freeplay, Self::JoinCasual],
            Page::Singleplayer => &[Self::Nfm1, Self::Nfm2, Self::Freeplay],
            Page::Multiplayer => &[Self::JoinCasual, Self::JoinNormal],
            Page::Connection if choice.kind() == Kind::Casual => {
                &[Self::JoinCasual, Self::HostCasual]
            }
            Page::Connection => &[Self::JoinNormal, Self::HostNormal],
            _ => &[],
        }
    }
    pub fn selected(self, page: Page) -> Self {
        match page {
            Page::Home if self.single_player() => Self::Freeplay,
            Page::Home => Self::JoinCasual,
            Page::Multiplayer if self.kind() == Kind::Casual => Self::JoinCasual,
            Page::Multiplayer => Self::JoinNormal,
            _ => self,
        }
    }
    pub fn option_label(self, page: Page) -> &'static str {
        match page {
            Page::Home if self.single_player() => "Singleplayer",
            Page::Home => "Multiplayer",
            Page::Multiplayer if self.kind() == Kind::Casual => "Peer-to-peer",
            Page::Multiplayer => "Hosted",
            Page::Connection if self.hosting() => "Host",
            Page::Connection => "Join",
            _ => self.label(),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Freeplay => "Freeplay",
            Self::Nfm1 => "NFM1 campaign",
            Self::Nfm2 => "NFM2 campaign",
            Self::JoinNormal => "Hosted / Join",
            Self::HostNormal => "Hosted / Host",
            Self::JoinCasual => "Peer-to-peer / Join",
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
    pub fn single_player(self) -> bool {
        self == Self::Freeplay || self.edition().is_some()
    }
    pub fn hosting(self) -> bool {
        matches!(self, Self::HostNormal | Self::HostCasual)
    }
    pub fn kind(self) -> Kind {
        if matches!(self, Self::JoinCasual | Self::HostCasual) {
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
    pub nickname: String,
    pub modal_parent: Page,
    pub error: Option<String>,
    pub lobby: Option<Lobby>,
    pub launch: Option<Launch>,
    installed: bool,
    content_root: Option<std::path::PathBuf>,
}
/// The reliable lobby channel outlives individual gameplay sessions.
#[derive(Resource)]
pub(crate) struct Session {
    lobby: Option<Lobby>,
    choice: Choice,
    content_root: Option<std::path::PathBuf>,
    library: super::library::Library,
    selection: Selection,
    request: bool,
    error: Option<String>,
}
impl Session {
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
    pub fn can_join(&self) -> bool {
        matches!(self.choice, Choice::JoinNormal | Choice::JoinCasual)
            && nfm_net::lobby::parse_address(&self.address).is_ok()
    }

    pub fn retain_session(
        &mut self,
        commands: &mut Commands,
        library: &super::library::Library,
        selection: Selection,
    ) {
        if let Some(lobby) = self.lobby.take() {
            commands.insert_resource(Session {
                lobby: Some(lobby),
                choice: self.choice,
                content_root: self.content_root.clone(),
                library: library.clone(),
                selection,
                request: false,
                error: None,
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
        let (player, source) = library.network_player(*selection, player)?;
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
                    laps: defaults.laps,
                    ..Default::default()
                },
                player,
            )?
        } else {
            Lobby::join(nfm_net::lobby::parse_address(&self.address)?, player)?
        };
        if let Some(source) = source {
            lobby.share_car(source)?;
        }
        self.content_root = Some(library.root.clone());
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
        let mut options = defaults.clone();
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
        let options = self.options(defaults)?;
        let lobby = self.lobby.as_mut().ok_or("lobby is not connected")?;
        let manifest = nfm_content::manifest::Manifest::pack_with_cars(
            &options,
            lobby.view().unwrap().players()?,
            options.directory.as_deref(),
            &lobby.shared_cars(),
        )?
        .encode()?;
        lobby.start(manifest)?;
        Ok(())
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
        Ok(())
    }
    pub fn edit_settings(&mut self, action: Action) -> Result<(), Box<dyn std::error::Error>> {
        let Some(lobby) = self.lobby.as_mut().filter(|l| l.is_host()) else {
            return Ok(());
        };
        let view = lobby.view().unwrap();
        let mut settings = view.settings.clone();
        match action {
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
    pub fn leave(&mut self) {
        self.lobby = None;
        self.launch = None;
        self.error = None;
    }
}
pub(super) fn poll(
    mut network: ResMut<NetworkMenu>,
    mut selection: ResMut<Selection>,
    mut actions: MessageWriter<Action>,
    mut page: ResMut<Page>,
    status: Res<PreviewStatus>,
    scene: Option<Res<Scene>>,
    mut library: ResMut<super::library::Library>,
) {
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
    let result = (|| {
        lobby.poll()?;
        if let Some(view) = lobby.view() {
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
        lobby.take_launch()
    })();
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
pub(crate) struct PreparedCasual(pub Option<Launch>);
pub(super) fn launch(
    launch: Launch,
    options: nfm_content::RaceOptions,
    commands: &mut Commands,
    plugin: &mut crate::race::RacePlugin,
) -> Result<(), Box<dyn std::error::Error>> {
    match launch.view.kind {
        Kind::Casual => {
            plugin.launch = nfm_config::LaunchMode::CasualJoin {
                host: launch.host,
                bind: None,
                advertise: None,
            };
            commands.insert_resource(PreparedCasual(Some(launch)));
        }
        Kind::Authoritative => {
            let server = if launch.is_host() {
                let port = launch.host.port();
                let players = launch.view.players()?;
                let ip = if launch.host.is_ipv4() {
                    IpAddr::V4(std::net::Ipv4Addr::LOCALHOST)
                } else {
                    IpAddr::V6(std::net::Ipv6Addr::LOCALHOST)
                };
                commands.insert_resource(authority::LocalAuthority::spawn(
                    launch.into_socket(),
                    options,
                    players,
                )?);
                SocketAddr::new(ip, port)
            } else {
                launch.host
            };
            plugin.launch = nfm_config::LaunchMode::AuthoritativeJoin { server };
        }
    }
    Ok(())
}

/// Drop sockets and stop any in-process authority before another menu session.
pub(super) fn cleanup(mut commands: Commands) {
    commands.remove_resource::<PreparedCasual>();
    commands.remove_resource::<authority::LocalAuthority>();
}

/// Poll control traffic even when GGRS owns the gameplay UDP socket.
pub(super) fn poll_session(
    mut session: Option<ResMut<Session>>,
    mut phase: ResMut<NextState<crate::race::RacePhase>>,
) {
    let Some(session) = session.as_deref_mut() else {
        return;
    };
    if session.error.is_some() {
        return;
    }
    let result = (|| -> Result<(), Box<dyn std::error::Error>> {
        let lobby = session.lobby.as_mut().ok_or("missing session lobby")?;
        if session.request {
            lobby.return_to_lobby()?;
            session.request = false;
        }
        lobby.poll()?;
        if lobby.returning() {
            phase.set_if_different(crate::race::RacePhase::Menu);
        }
        Ok(())
    })();
    if let Err(error) = result {
        warn!(%error, "lobby control channel stopped");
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
    let Some(mut lobby) = session.lobby.take().filter(Lobby::returning) else {
        return;
    };
    match lobby.resume() {
        Ok(()) => {
            *library = session.library.clone();
            *selection = session.selection;
            browser.align(*selection);
            *network = NetworkMenu {
                choice: session.choice,
                content_root: session.content_root.clone(),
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
