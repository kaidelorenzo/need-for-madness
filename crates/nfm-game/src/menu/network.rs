//! Menu intent and lobby coordination; race simulation starts only after commit.
mod authority;
use super::{Action, Page, PreviewStatus, Selection, preview::Scene};
use bevy::prelude::*;
use nfm_net::lobby::{Kind, Launch, Lobby, Settings};
use nfm_sim::{player::PlayerSelection, roster::PlayerCount};
use std::net::{IpAddr, SocketAddr};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Choice {
    #[default]
    SinglePlayer,
    JoinNormal,
    HostNormal,
    JoinCasual,
    HostCasual,
}
impl Choice {
    pub const ALL: [Self; 5] = [
        Self::SinglePlayer,
        Self::JoinNormal,
        Self::HostNormal,
        Self::JoinCasual,
        Self::HostCasual,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::SinglePlayer => "Single player",
            Self::JoinNormal => "Join normal lobby",
            Self::HostNormal => "Create normal lobby",
            Self::JoinCasual => "Join casual P2P lobby",
            Self::HostCasual => "Create casual P2P lobby",
        }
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
    pub nickname_parent: Page,
    pub error: Option<String>,
    pub lobby: Option<Lobby>,
    pub launch: Option<Launch>,
}
impl NetworkMenu {
    pub fn cycle(&mut self, next: bool) {
        let index = Choice::ALL.iter().position(|c| *c == self.choice).unwrap();
        self.choice = Choice::ALL[(index + if next { 1 } else { 4 }) % 5];
    }
    pub fn connect(
        &mut self,
        selection: &Selection,
        player: &PlayerSelection,
        defaults: &nfm_content::RaceOptions,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let player = selection.player(player);
        let lobby = if self.choice.hosting() {
            let bind = if self.address.trim().is_empty() {
                "0.0.0.0:7000".parse()?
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
                    stage: u8::try_from(selection.stage + 1)?,
                    tick_hz: defaults.tick_hz,
                    laps: defaults.laps,
                    ..Default::default()
                },
                player,
            )?
        } else {
            Lobby::join(nfm_net::lobby::parse_address(&self.address)?, player)?
        };
        self.lobby = Some(lobby);
        self.error = None;
        Ok(())
    }
    pub fn select(
        &mut self,
        selection: &Selection,
        player: &PlayerSelection,
        ready: bool,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let Some(lobby) = self.lobby.as_mut() else {
            return Ok(());
        };
        let player = selection.player(player);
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
        options.stage = view.settings.stage.to_string();
        options.bots = view.settings.bots;
        options.laps = view.settings.laps;
        options.tick_hz = view.settings.tick_hz;
        if options.bots == 0 {
            options.ai.clear();
        }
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
        let manifest = nfm_content::manifest::Manifest::from_options(
            &options,
            lobby.view().unwrap().players()?,
        )?
        .encode()?;
        lobby.start(manifest)?;
        Ok(())
    }
    pub fn edit_settings(&mut self, action: Action) -> Result<(), Box<dyn std::error::Error>> {
        let Some(lobby) = self.lobby.as_mut().filter(|l| l.is_host()) else {
            return Ok(());
        };
        let view = lobby.view().unwrap();
        let mut settings = view.settings;
        match action {
            Action::Previous => {
                settings.stage = if settings.stage == 1 {
                    32
                } else {
                    settings.stage - 1
                }
            }
            Action::Next => settings.stage = settings.stage % 32 + 1,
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
) {
    if network.launch.is_some() {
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
            let stage = usize::from(view.settings.stage - 1);
            if selection.stage != stage {
                selection.stage = stage;
            }
        }
        lobby.take_launch()
    })();
    match result {
        Ok(Some(launch)) => {
            network.launch = Some(launch);
            network.lobby = None;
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
