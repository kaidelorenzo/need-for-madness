//! Discovery feeds the existing casual lobby. It never supplies trusted race settings.
use super::{Page, network::NetworkMenu};
use bevy::prelude::*;
use nfm_nearby::lan::{Announcement, Discovery};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Lan(Vec<std::net::SocketAddr>),
    Native(nfm_net::NativeAddress),
    #[cfg(target_os = "linux")]
    Hotspot(nfm_net::NativeAddress),
    #[cfg(target_os = "windows")]
    Direct {
        device: String,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Game {
    pub target: Target,
    pub info: nfm_nearby::direct::Advertisement,
}
impl Game {
    pub fn description(&self) -> &'static str {
        match self.target {
            Target::Lan(_) => "Play over your existing local network. No internet required.",
            #[cfg(target_os = "linux")]
            Target::Native(_) => {
                "Play directly over Bluetooth. Keep devices nearby; no Wi-Fi needed."
            }
            #[cfg(not(target_os = "linux"))]
            Target::Native(_) => {
                "Apple devices connect directly over their available nearby radios."
            }
            #[cfg(target_os = "linux")]
            Target::Hotspot(_) => {
                "Bluetooth finds the host, then the game joins its temporary Wi-Fi network. Your current Wi-Fi connection may be interrupted."
            }
            #[cfg(target_os = "windows")]
            Target::Direct { .. } => {
                "Connect directly over Wi-Fi Direct. No router or internet required."
            }
        }
    }
    pub fn transport_label(&self) -> &'static str {
        match &self.target {
            Target::Lan(_) => "LAN",
            #[cfg(target_os = "linux")]
            Target::Native(_) => "Bluetooth",
            #[cfg(target_os = "macos")]
            Target::Native(_) => "Apple nearby",
            #[cfg(not(any(target_os = "linux", target_os = "macos")))]
            Target::Native(_) => "Nearby",
            #[cfg(target_os = "linux")]
            Target::Hotspot(_) => "Wi-Fi via Bluetooth",
            #[cfg(target_os = "windows")]
            Target::Direct { .. } => "Wi-Fi Direct",
        }
    }
    fn new(info: nfm_nearby::direct::Advertisement, target: Target) -> Self {
        Self { target, info }
    }
}
#[derive(Resource, Default)]
pub(super) struct Nearby {
    discovery: Option<Discovery>,
    pub hub: Option<nfm_net::nearby::Hub>,
    #[cfg(target_os = "macos")]
    apple_started: bool,
    #[cfg(target_os = "linux")]
    bluetooth_started: bool,
    #[cfg(target_os = "linux")]
    pub hotspot: hotspot::Controller,
    radio_advertisement: Option<(Option<nfm_nearby::direct::Advertisement>, bool)>,
    radio_error: Option<String>,
    native_room: bool,
    #[cfg(target_os = "windows")]
    pub direct: direct::Controller,
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    connection: connection::Connection,
    failed: bool,
    pub error: Option<String>,
    pub games: Vec<Game>,
    pub selected: Option<Game>,
}
impl Nearby {
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    pub fn cancel_connect(&mut self) {
        self.connection.cancel();
    }
    pub fn connection_status(&self) -> &'static str {
        match self.selected.as_ref().map(|game| &game.target) {
            #[cfg(target_os = "linux")]
            Some(Target::Hotspot(_)) => self
                .connection
                .stage()
                .unwrap_or(connection::Stage::ConnectingGame)
                .label(),
            #[cfg(target_os = "linux")]
            Some(Target::Native(_)) => "Connecting over Bluetooth...",
            #[cfg(not(target_os = "linux"))]
            Some(Target::Native(_)) => "Connecting through Apple nearby...",
            #[cfg(target_os = "windows")]
            Some(Target::Direct { .. }) => self
                .connection
                .stage()
                .unwrap_or(connection::Stage::ConnectingDirect)
                .label(),
            _ => "Connecting over the local network...",
        }
    }
    pub fn retry(&mut self) {
        #[cfg(target_os = "windows")]
        self.direct.refresh();
        self.discovery = None;
        self.failed = false;
        self.error = None;
        self.games.clear();
        if self.hub.as_ref().is_some_and(|hub| hub.error().is_some()) {
            self.hub = None;
            self.radio_advertisement = None;
            self.radio_error = None;
            #[cfg(target_os = "macos")]
            {
                self.apple_started = false;
            }
            #[cfg(target_os = "linux")]
            {
                self.bluetooth_started = false;
            }
        }
    }
    pub fn network(&self, route: nfm_net::link::Route) -> nfm_net::Result<nfm_net::link::Network> {
        match route {
            nfm_net::link::Route::Ip(_) => Ok(nfm_net::link::Network::Ip),
            nfm_net::link::Route::Nearby(_) => self
                .hub
                .clone()
                .map(nfm_net::link::Network::Nearby)
                .ok_or(nfm_net::Error::Setup(
                    "Nearby session is no longer available",
                )),
        }
    }
    #[cfg(target_os = "macos")]
    pub fn apple(&mut self) -> std::io::Result<nfm_net::nearby::Hub> {
        if let Some(hub) = &self.hub {
            return Ok(hub.clone());
        }
        let id = fastrand::u64(..).max(1);
        let hub =
            nfm_net::nearby::Hub::new(nfm_nearby::radio::apple(id)?, nfm_net::protocol::VERSION)?;
        hub.command(nfm_nearby::radio::Command::Browse(true))?;
        // All participants advertise presence so the mesh can connect directly.
        // Only a public lobby's metadata makes it appear in the game list.
        hub.command(nfm_nearby::radio::Command::Advertise(Some(
            std::collections::BTreeMap::default(),
        )))?;
        self.hub = Some(hub.clone());
        Ok(hub)
    }
    #[cfg(target_os = "linux")]
    pub fn bluetooth(&mut self) -> std::io::Result<nfm_net::nearby::Hub> {
        if let Some(hub) = &self.hub {
            if let Some(error) = hub.error() {
                return Err(std::io::Error::other(error));
            }
            return Ok(hub.clone());
        }
        let id = (fastrand::u64(..) & ((1 << 48) - 1)).max(1);
        let hub = nfm_net::nearby::Hub::new(
            nfm_nearby::radio::bluetooth(id, nfm_net::protocol::VERSION)?,
            nfm_net::protocol::VERSION,
        )?;
        hub.command(nfm_nearby::radio::Command::Browse(true))?;
        hub.command(nfm_nearby::radio::Command::Advertise(Some(
            std::collections::BTreeMap::default(),
        )))?;
        self.hub = Some(hub.clone());
        Ok(hub)
    }
    pub fn game(&self, id: u64) -> Option<&Game> {
        self.games.iter().find(|g| g.info.id == id)
    }
    #[cfg(target_os = "linux")]
    pub fn connect_hotspot(
        &mut self,
        address: nfm_net::NativeAddress,
        spectating: bool,
    ) -> std::io::Result<()> {
        let hub = self.bluetooth()?;
        self.connection.begin(
            spectating,
            connection::Stage::RequestingWifiDetails,
            std::time::Duration::from_secs(30),
            move |progress| hotspot::connect(hub, address, progress),
        )
    }
    #[cfg(target_os = "windows")]
    pub fn connect_direct(
        &mut self,
        peer: nfm_nearby::direct::Peer,
        spectating: bool,
    ) -> std::io::Result<()> {
        self.connection.begin(
            spectating,
            connection::Stage::ConnectingDirect,
            std::time::Duration::from_secs(20),
            move |_| direct::connect(peer),
        )
    }
}

pub(super) fn host_help(action: super::Action) -> Option<&'static str> {
    use super::Action;
    match action {
        Action::HostNearby => {
            Some("Use a network everyone is already connected to. No internet required.")
        }
        #[cfg(target_os = "linux")]
        Action::HostBluetooth => {
            Some("Connect nearby Linux devices directly over Bluetooth. No Wi-Fi or router needed.")
        }
        #[cfg(target_os = "linux")]
        Action::HostHotspot => Some(
            "Create temporary Wi-Fi for nearby Linux devices. Bluetooth handles discovery and joining. Your current Wi-Fi connection may be interrupted.",
        ),
        #[cfg(target_os = "macos")]
        Action::HostApple => Some(
            "Connect nearby Macs using Apple's nearby networking. No router or internet required.",
        ),
        #[cfg(target_os = "windows")]
        Action::HostDirect => Some(
            "Connect nearby Windows devices over Wi-Fi Direct. No router or internet required.",
        ),
        _ => None,
    }
}

pub(super) fn install(app: &mut App) {
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    app.add_systems(Update, poll_ip.before(super::network::poll));
    app.init_resource::<Nearby>().add_systems(
        Update,
        update
            .after(super::network::poll)
            .after(super::network::poll_session)
            .after(super::actions::apply),
    );
}

/// A physical lease follows the lobby into the race and back, independently of
/// which player owns the room. Leaving setup/session ownership cancels first,
/// before delivering any ready connection result to the lobby.
#[cfg(any(target_os = "linux", target_os = "windows"))]
fn poll_ip(
    mut nearby: ResMut<Nearby>,
    mut network: Option<ResMut<NetworkMenu>>,
    page: Option<Res<Page>>,
    session: Option<Res<super::LobbySession>>,
) {
    let in_room = page.as_deref() == Some(&Page::Lobby)
        || network.as_ref().is_some_and(|n| n.lobby.is_some())
        || session
            .as_ref()
            .is_some_and(|s| s.rejoin_context().is_some());
    if page.as_deref() != Some(&Page::NearbyConnecting) && !in_room {
        nearby.connection.cancel();
        #[cfg(target_os = "linux")]
        nearby.hotspot.stop_host();
        #[cfg(target_os = "windows")]
        nearby.direct.stop_host();
    } else if let Some(network) = network.as_mut()
        && let Some(result) = nearby.connection.poll()
    {
        match result {
            Ok(joined) => {
                if let Err(error) = network.connect_discovered(joined.addresses, joined.spectating)
                {
                    network.error = Some(error.to_string());
                    nearby.connection.cancel();
                }
            }
            Err(error) => network.error = Some(format!("Cannot establish nearby Wi-Fi: {error}")),
        }
    }
    #[cfg(target_os = "linux")]
    let error = nearby.hotspot.error();
    #[cfg(target_os = "windows")]
    let error = nearby.direct.error();
    if let Some(error) = error {
        nearby.error = Some(error);
    }
}
pub(super) fn announcement(lobby: &nfm_net::lobby::Lobby, racing: bool) -> Option<Announcement> {
    let view = lobby.view()?;
    if view.kind != nfm_net::lobby::Kind::Casual || !view.listed {
        return None;
    }
    let bind = lobby.listener_addr()?.socket().ok()?;
    let name = view
        .members
        .iter()
        .find(|m| m.id == view.owner)
        .and_then(|m| m.selection.nickname.as_deref())
        .filter(|n| !n.trim().is_empty());
    Some(Announcement {
        id: lobby.local_id(),
        protocol: nfm_net::protocol::VERSION,
        title: name.map_or_else(|| "Nearby race".into(), |name| format!("{name}'s game")),
        bind,
        players: u8::try_from(view.members.len()).ok()?,
        capacity: u8::try_from(view.settings.capacity.get()).ok()?,
        racing,
    })
}
fn update(
    mut nearby: ResMut<Nearby>,
    page: Option<Res<Page>>,
    network: Option<Res<NetworkMenu>>,
    session: Option<Res<super::LobbySession>>,
) {
    let browsing = page.as_deref().is_some_and(|p| {
        matches!(
            p,
            Page::Nearby | Page::NearbyHost | Page::NearbyDetails | Page::NearbyConnecting
        )
    });
    let active = network
        .as_ref()
        .and_then(|n| n.lobby.as_ref().map(|l| (l, n.launch.is_some())))
        .or_else(|| {
            session
                .as_ref()?
                .rejoin_context()
                .map(|(l, _, _)| (l, true))
        });
    let hosted = active.and_then(|(l, racing)| announcement(l, racing));
    let native = active.and_then(|(l, racing)| metadata(l, racing));
    let native_room = active.is_some_and(|(l, _)| l.host_addr().native());
    #[cfg(target_os = "linux")]
    let bootstrap = nearby.hotspot.ready();
    #[cfg(not(target_os = "linux"))]
    let bootstrap = false;
    let native_listener = bootstrap
        || active.is_some_and(|(l, _)| l.listener_addr().is_some_and(nfm_net::link::Route::native));
    nearby.poll_radio(
        browsing,
        native.clone().filter(|_| native_listener),
        native_room,
        bootstrap,
    );
    #[cfg(target_os = "windows")]
    nearby.direct.update(browsing, native);
    nearby.poll_lan(browsing, hosted);
    nearby.list_games(browsing);
}

impl Nearby {
    fn poll_radio(
        &mut self,
        browsing: bool,
        advertisement: Option<nfm_nearby::direct::Advertisement>,
        native_room: bool,
        bootstrap: bool,
    ) {
        #[cfg(target_os = "linux")]
        if browsing && !self.bluetooth_started {
            self.bluetooth_started = true;
            if let Err(error) = self.bluetooth() {
                self.radio_error = Some(format!("Bluetooth unavailable: {error}"));
            }
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        let _ = browsing;
        #[cfg(target_os = "macos")]
        if browsing && !self.apple_started {
            self.apple_started = true;
            if let Err(error) = self.apple() {
                self.radio_error = Some(format!("Nearby transport unavailable: {error}"));
            }
        }
        if let Some(hub) = self.hub.clone() {
            if let Some(error) = hub.error() {
                self.radio_error = Some(format!("Nearby transport unavailable: {error}"));
            }
            if self.radio_advertisement.as_ref() != Some(&(advertisement.clone(), bootstrap)) {
                let mut properties = advertisement.as_ref().map_or_else(
                    Default::default,
                    nfm_nearby::direct::Advertisement::properties,
                );
                if bootstrap {
                    properties.insert("bootstrap".into(), "1".into());
                }
                match hub.command(nfm_nearby::radio::Command::Advertise(Some(properties))) {
                    Ok(()) => {
                        self.radio_advertisement = Some((advertisement, bootstrap));
                    }
                    Err(error) => {
                        self.radio_error = Some(format!("Nearby transport unavailable: {error}"));
                    }
                }
            }
        }
        if self.native_room && !native_room {
            // Final control streams retain their hub while draining. Releasing the
            // menu's owner lets the old native session close afterwards, freeing its
            // physical peer slots instead of retaining every previously joined game.
            self.hub = None;
            self.radio_advertisement = None;
            #[cfg(target_os = "macos")]
            {
                self.apple_started = false;
            }
            #[cfg(target_os = "linux")]
            {
                self.bluetooth_started = false;
            }
        }
        self.native_room = native_room;
    }
    fn poll_lan(&mut self, browsing: bool, hosted: Option<Announcement>) {
        if !browsing && hosted.is_none() {
            self.discovery = None;
            self.games.clear();
            self.failed = false;
            self.error = None;
        }
        self.games.clear();
        let result = (|| -> Result<(), nfm_nearby::lan::Error> {
            if self.failed || (!browsing && hosted.is_none()) {
                return Ok(());
            }
            if self.discovery.is_none() {
                self.discovery = Some(Discovery::new(nfm_net::protocol::VERSION)?);
            }
            let discovery = self.discovery.as_mut().unwrap();
            discovery.browse(browsing)?;
            discovery.announce(hosted)?;
            discovery.poll()?;
            self.games = discovery
                .games()
                .map(|game| {
                    let info = nfm_nearby::direct::Advertisement {
                        id: game.id,
                        protocol: nfm_net::protocol::VERSION,
                        title: game.title.clone(),
                        port: game.addresses.first().map_or(0, std::net::SocketAddr::port),
                        players: game.players,
                        capacity: game.capacity,
                        racing: game.racing,
                    };
                    Game::new(info, Target::Lan(game.addresses.clone()))
                })
                .collect();
            Ok(())
        })();
        if let Err(error) = result {
            self.error = Some(format!("LAN discovery unavailable: {error}"));
            self.failed = true;
            self.discovery = None;
            self.games.clear();
        }
    }
    fn list_games(&mut self, browsing: bool) {
        if browsing {
            if let Some(hub) = &self.hub {
                let games = hub.games();
                self.games.extend(games.into_iter().map(|(a, info)| {
                    Game::new(
                        info,
                        if hub.is_hotspot(a.node) {
                            hotspot_target(a)
                        } else {
                            Target::Native(a)
                        },
                    )
                }));
            }
            #[cfg(target_os = "windows")]
            {
                let games = self.direct.games.clone();
                for peer in games {
                    if !self
                        .games
                        .iter()
                        .any(|g| g.info.id == peer.advertisement.id)
                    {
                        self.games.push(Game::new(
                            peer.advertisement,
                            Target::Direct {
                                device: peer.device,
                            },
                        ));
                    }
                }
            }
            self.games.sort_by(|a, b| {
                a.info
                    .title
                    .cmp(&b.info.title)
                    .then(a.info.id.cmp(&b.info.id))
            });
            if let Some(selected) = &self.selected {
                self.selected = self.game(selected.info.id).cloned();
            }
        }
        if self.error.is_none() {
            self.error.clone_from(&self.radio_error);
        }
    }
}

/// Shared public metadata; transport-specific endpoints stay outside this record.
fn metadata(
    lobby: &nfm_net::lobby::Lobby,
    racing: bool,
) -> Option<nfm_nearby::direct::Advertisement> {
    let view = lobby.view()?;
    if view.kind != nfm_net::lobby::Kind::Casual || !view.listed {
        return None;
    }
    let bind = lobby.listener_addr()?;
    let name = view
        .members
        .iter()
        .find(|m| m.id == view.owner)
        .and_then(|m| m.selection.nickname.as_deref())
        .filter(|n| !n.trim().is_empty());
    Some(nfm_nearby::direct::Advertisement {
        id: lobby.local_id(),
        protocol: nfm_net::protocol::VERSION,
        title: name.map_or_else(|| "Nearby race".into(), |n| format!("{n}'s game")),
        port: bind.port(),
        players: u8::try_from(view.members.len()).ok()?,
        capacity: u8::try_from(view.settings.capacity.get()).ok()?,
        racing,
    })
}
#[cfg(target_os = "windows")]
mod direct;

fn hotspot_target(address: nfm_net::NativeAddress) -> Target {
    #[cfg(target_os = "linux")]
    {
        Target::Hotspot(address)
    }
    #[cfg(not(target_os = "linux"))]
    {
        Target::Native(address)
    }
}
#[cfg(any(target_os = "linux", target_os = "windows"))]
mod connection;
#[cfg(target_os = "linux")]
mod hotspot;
