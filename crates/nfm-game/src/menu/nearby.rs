//! Discovery feeds the existing casual lobby. It never supplies trusted race settings.
use super::{Page, network::NetworkMenu};
use bevy::prelude::*;
use nfm_nearby::lan::{Announcement, Discovery};
#[cfg(target_os = "linux")]
#[path = "nearby/linux_direct.rs"]
mod direct;
mod pairing;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Lan(Vec<std::net::SocketAddr>),
    Native {
        address: nfm_net::NativeAddress,
        radio: NativeKind,
    },
    Hotspot(nfm_net::NativeAddress),
    #[cfg(any(target_os = "linux", target_os = "windows"))]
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
            Target::Lan(_) => {
                "Windows, Linux and macOS on the same local network. No internet required."
            }
            Target::Native {
                radio: NativeKind::Bluetooth,
                ..
            } => bluetooth_help(),
            #[cfg(target_os = "macos")]
            Target::Native {
                radio: NativeKind::Apple,
                ..
            } => {
                "macOS only. Apple nearby connects Macs directly. Windows and Linux cannot join this mode."
            }
            Target::Hotspot(_) => {
                "Windows, macOS and Linux. Bluetooth finds the host, then the game joins its temporary Wi-Fi network. Your current Wi-Fi connection may be interrupted."
            }
            #[cfg(target_os = "linux")]
            Target::Direct { .. } => {
                "Linux only. Ask the host to allow one Wi-Fi Direct guest, then press Join."
            }
            #[cfg(target_os = "windows")]
            Target::Direct { .. } => {
                "Windows only. Connect over Wi-Fi Direct without a router or internet."
            }
        }
    }
    pub fn transport_label(&self) -> &'static str {
        match &self.target {
            Target::Lan(_) => "LAN",
            Target::Native {
                radio: NativeKind::Bluetooth,
                ..
            } => "Bluetooth",
            #[cfg(target_os = "macos")]
            Target::Native {
                radio: NativeKind::Apple,
                ..
            } => "Apple nearby",
            Target::Hotspot(_) => "Wi-Fi via Bluetooth",
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            Target::Direct { .. } => "Wi-Fi Direct",
        }
    }
    fn new(info: nfm_nearby::direct::Advertisement, target: Target) -> Self {
        Self { target, info }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum NativeKind {
    Bluetooth,
    #[cfg(target_os = "macos")]
    Apple,
}
#[derive(Clone, Copy)]
pub(super) enum WifiMode {
    Hotspot,
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    Direct,
}
#[derive(Default)]
struct Radio {
    hub: Option<nfm_net::nearby::Hub>,
    started: bool,
    advertisement: Option<(Option<nfm_nearby::direct::Advertisement>, bool)>,
}
fn bluetooth_help() -> &'static str {
    "Windows, Linux and macOS. No Wi-Fi needed. Each guest pairs with the host, who must stay connected."
}

#[derive(Resource, Default)]
pub(super) struct Nearby {
    pub pairing: pairing::Pairing,
    #[cfg(target_os = "linux")]
    pub host_pairing: pairing::Pairing,
    discovery: Option<Discovery>,
    radios: std::collections::BTreeMap<NativeKind, Radio>,
    active_radio: Option<NativeKind>,
    #[cfg(target_os = "windows")]
    bluetooth_in_use: bool,
    pub wifi_mode: Option<WifiMode>,
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    pub hotspot: hotspot::Controller,
    radio_error: Option<String>,
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    pub direct: direct::Controller,
    connection: connection::Connection,
    failed: bool,
    pub error: Option<String>,
    pub games: Vec<Game>,
    pub selected: Option<Game>,
}
impl Nearby {
    fn lobby_radio(&self, lobby: &nfm_net::lobby::Lobby) -> Option<nfm_net::nearby::Hub> {
        match lobby.network() {
            nfm_net::link::Network::Nearby(hub) => Some(hub),
            nfm_net::link::Network::Wifi(_)
                if matches!(self.wifi_mode, Some(WifiMode::Hotspot)) =>
            {
                self.radios.get(&NativeKind::Bluetooth)?.hub.clone()
            }
            _ => None,
        }
    }

    #[cfg(target_os = "linux")]
    pub fn can_confirm_guest(&self, lobby: &nfm_net::lobby::Lobby) -> bool {
        lobby.is_host()
            && self.lobby_radio(lobby).is_some_and(|hub| {
                hub.error().is_none()
                    && hub.host_pairing() == Some(nfm_nearby::radio::HostPairing::Temporary)
            })
    }

    #[cfg(target_os = "linux")]
    pub fn guest_action(&self, page: Page, network: &NetworkMenu) -> Option<(u64, &'static str)> {
        let action = self.host_pairing.action()?;
        (page == Page::Lobby && self.can_confirm_guest(network.lobby.as_ref()?)).then_some(action)
    }

    pub fn lobby_radio_notice(&self, lobby: &nfm_net::lobby::Lobby) -> Option<String> {
        let hub = self.lobby_radio(lobby)?;
        if let Some(error) = hub.error() {
            return Some(error);
        }
        #[cfg(target_os = "linux")]
        if lobby.is_host() {
            use nfm_nearby::radio::HostPairing;
            return Some(
                match hub.host_pairing()? {
                    HostPairing::Blocked => {
                        "New Bluetooth pairings are off. Check Bluetooth settings or reopen the lobby."
                    }
                    HostPairing::Temporary => {
                        "Pairing is open. Approve only expected guests and compare codes if shown."
                    }
                    HostPairing::Failed => {
                        "Bluetooth pairing interrupted. Retrying..."
                    }
                    HostPairing::Allowed => return None,
                }
                .into(),
            );
        }
        None
    }

    pub fn lobby_transport(&self, lobby: &nfm_net::lobby::Lobby) -> Option<String> {
        use nfm_net::link::Network;
        // Wi-Fi guests use an IP socket after joining the host's network.
        // The lease outlives the discovery listing that identified the mode.
        match lobby.network() {
            Network::Nearby(_) => Some(
                match self.active_radio? {
                    NativeKind::Bluetooth => "Bluetooth LE",
                    #[cfg(target_os = "macos")]
                    NativeKind::Apple => "Apple nearby",
                }
                .into(),
            ),
            Network::Ip if self.wifi_mode.is_none() => lobby
                .local_addr()
                .ok()
                .map(|a| format!("Local port {}", a.port())),
            Network::Wifi(_) | Network::Ip => Some(
                match self.wifi_mode? {
                    WifiMode::Hotspot => "Wi-Fi hotspot",
                    #[cfg(any(target_os = "linux", target_os = "windows"))]
                    WifiMode::Direct => "Wi-Fi Direct",
                }
                .into(),
            ),
        }
    }
    #[cfg(test)]
    pub(super) fn inject_radio(&mut self, kind: NativeKind, hub: nfm_net::nearby::Hub) {
        self.radios.insert(
            kind,
            Radio {
                hub: Some(hub),
                ..Default::default()
            },
        );
    }

    pub fn cancel_connect(&mut self) {
        self.pairing.cancel();
        self.connection.cancel();
        // Discovery can withdraw a listing while its connection is opening.
        // Cancellation follows the selected session owner, not the live listing.
        if let Some(hub) = self
            .active_radio
            .and_then(|kind| self.radios.get(&kind))
            .and_then(|radio| radio.hub.as_ref())
        {
            let _ = hub.command(nfm_nearby::radio::Command::Disconnect);
        }
    }
    pub fn connection_status(&self) -> &'static str {
        match self.selected.as_ref().map(|game| &game.target) {
            Some(Target::Hotspot(_)) => self
                .connection
                .stage()
                .unwrap_or(connection::Stage::ConnectingGame)
                .label(),
            Some(Target::Native {
                radio: NativeKind::Bluetooth,
                ..
            }) => "Connecting over Bluetooth...",
            #[cfg(target_os = "macos")]
            Some(Target::Native {
                radio: NativeKind::Apple,
                ..
            }) => "Connecting through Apple nearby...",
            #[cfg(any(target_os = "linux", target_os = "windows"))]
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
        #[cfg(target_os = "linux")]
        self.direct.stop_search();
        self.discovery = None;
        self.failed = false;
        self.error = None;
        self.games.clear();
        self.radios
            .retain(|_, radio| radio.hub.as_ref().is_some_and(|hub| hub.error().is_none()));
        self.radio_error = None;
    }
    pub fn network(&self, route: nfm_net::link::Route) -> nfm_net::Result<nfm_net::link::Network> {
        match route {
            nfm_net::link::Route::Ip(_) => Ok(nfm_net::link::Network::Ip),
            nfm_net::link::Route::Nearby(_) => self
                .active_radio
                .and_then(|kind| self.radios.get(&kind))
                .and_then(|radio| radio.hub.clone())
                .map(nfm_net::link::Network::Nearby)
                .ok_or(nfm_net::Error::Setup(
                    "Nearby session is no longer available",
                )),
        }
    }
    fn radio(&mut self, kind: NativeKind) -> std::io::Result<nfm_net::nearby::Hub> {
        let radio = self.radios.entry(kind).or_default();
        if let Some(hub) = &radio.hub {
            if let Some(error) = hub.error() {
                return Err(std::io::Error::other(error));
            }
            return Ok(hub.clone());
        }
        let id = (fastrand::u64(..) & ((1 << 48) - 1)).max(1);
        let node = match kind {
            NativeKind::Bluetooth => nfm_nearby::radio::bluetooth(id, nfm_net::protocol::VERSION)?,
            #[cfg(target_os = "macos")]
            NativeKind::Apple => nfm_nearby::radio::apple(id)?,
        };
        let hub = match kind {
            NativeKind::Bluetooth => {
                nfm_net::nearby::Hub::bluetooth(node, nfm_net::protocol::VERSION)?
            }
            #[cfg(target_os = "macos")]
            NativeKind::Apple => nfm_net::nearby::Hub::new(node, nfm_net::protocol::VERSION)?,
        };
        hub.command(nfm_nearby::radio::Command::Browse(true))?;
        hub.command(nfm_nearby::radio::Command::Advertise(Some(
            std::collections::BTreeMap::default(),
        )))?;
        radio.advertisement = Some((None, false));
        radio.hub = Some(hub.clone());
        Ok(hub)
    }
    pub fn select_radio(&mut self, kind: NativeKind) -> std::io::Result<nfm_net::nearby::Hub> {
        let hub = self.radio(kind)?;
        self.active_radio = Some(kind);
        Ok(hub)
    }
    #[cfg(target_os = "macos")]
    pub fn apple(&mut self) -> std::io::Result<nfm_net::nearby::Hub> {
        self.select_radio(NativeKind::Apple)
    }
    pub fn host_bluetooth(&mut self, keep: bool) -> std::io::Result<nfm_net::nearby::Hub> {
        let hub = self.bluetooth()?;
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        hub.command(nfm_nearby::radio::Command::HostPairings { keep })?;
        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        let _ = keep;
        Ok(hub)
    }
    fn bluetooth(&mut self) -> std::io::Result<nfm_net::nearby::Hub> {
        self.select_radio(NativeKind::Bluetooth)
    }
    pub fn game(&self, id: u64) -> Option<&Game> {
        self.games.iter().find(|g| g.info.id == id)
    }
    pub fn connect_hotspot(
        &mut self,
        address: nfm_net::NativeAddress,
        spectating: bool,
        keep_pairings: bool,
    ) -> std::io::Result<()> {
        let hub = self.bluetooth()?;
        self.pairing.begin(&hub, address.node, keep_pairings)?;
        self.connection.begin(
            spectating,
            connection::Stage::RequestingWifiDetails,
            nfm_nearby::radio::INVITE_TIMEOUT + std::time::Duration::from_secs(30),
            move |progress| hotspot::connect(hub, address, progress),
        )?;
        self.wifi_mode = Some(WifiMode::Hotspot);
        Ok(())
    }
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    pub fn connect_direct(
        &mut self,
        peer: nfm_nearby::direct::Peer,
        spectating: bool,
    ) -> std::io::Result<()> {
        #[cfg(target_os = "linux")]
        let session = self.direct.take_session()?;
        self.connection.begin(
            spectating,
            connection::Stage::ConnectingDirect,
            #[cfg(target_os = "linux")]
            std::time::Duration::from_secs(65),
            #[cfg(target_os = "windows")]
            std::time::Duration::from_secs(20),
            #[cfg(target_os = "linux")]
            move |_| direct::connect(session, peer),
            #[cfg(target_os = "windows")]
            move |_| direct::connect(peer),
        )?;
        self.wifi_mode = Some(WifiMode::Direct);
        Ok(())
    }
}

pub(super) fn host_help(action: super::Action) -> Option<&'static str> {
    use super::Action;
    match action {
        Action::HostNearby => Some(
            "Windows, Linux and macOS. Use a network everyone is already connected to. No internet required.",
        ),
        #[cfg(target_os = "linux")]
        Action::HostBluetooth => Some(
            "Windows, Linux and macOS. No Wi-Fi needed. Guests pair with this computer in the lobby. Stay connected to relay the race.",
        ),
        #[cfg(not(target_os = "linux"))]
        Action::HostBluetooth => Some(bluetooth_help()),
        #[cfg(target_os = "linux")]
        Action::HostHotspot => Some(
            "Windows, macOS and Linux guests can join. Hosting allows Bluetooth pairing requests in the lobby. Your Wi-Fi may be interrupted.",
        ),
        #[cfg(target_os = "windows")]
        Action::HostHotspot => Some(
            "Host on Windows or Linux. Windows, macOS and Linux players can join via Bluetooth and Wi-Fi. Your current Wi-Fi connection may be interrupted.",
        ),
        #[cfg(target_os = "macos")]
        Action::HostApple => Some(
            "macOS only. Connect nearby Macs using Apple's nearby networking. No router or internet required.",
        ),
        #[cfg(target_os = "linux")]
        Action::HostDirect => Some(
            "Linux only. Requires nfm-wifi-direct and an adapter that can run Wi-Fi and Wi-Fi Direct together. Allow each guest in the lobby.",
        ),
        #[cfg(target_os = "windows")]
        Action::HostDirect => {
            Some("Windows only. Connect over Wi-Fi Direct without a router or internet.")
        }
        _ => None,
    }
}

pub(super) fn install(app: &mut App) {
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    app.add_systems(Last, pairing::shutdown.in_set(bevy::app::OnAppExitSystems));
    #[cfg(target_os = "linux")]
    app.add_systems(
        Last,
        pairing::close_on_exit
            .before(pairing::shutdown)
            .in_set(bevy::app::OnAppExitSystems),
    );
    app.add_systems(Update, pairing::update.after(super::actions::apply));
    app.add_systems(
        Update,
        (close_failed_host, poll_ip)
            .chain()
            .before(super::network::poll),
    );
    app.init_resource::<Nearby>().add_systems(
        Update,
        update
            .after(super::network::poll)
            .after(super::network::poll_session)
            .after(super::actions::apply),
    );
}

// Handle terminal driver failures before lobby.poll can discard the transport
// and its diagnostic. Individual guest failures never set the hub error.
fn close_failed_host(
    mut nearby: ResMut<Nearby>,
    network: Option<ResMut<NetworkMenu>>,
    page: Option<ResMut<Page>>,
    last: Option<ResMut<super::rejoin::LastLobby>>,
) {
    let (Some(mut network), Some(mut page)) = (network, page) else {
        return;
    };
    if *page != Page::Lobby
        || network.launch.is_some()
        || nearby.active_radio != Some(NativeKind::Bluetooth)
    {
        return;
    }
    let Some(reason) = network
        .lobby
        .as_ref()
        .filter(|l| l.is_host())
        .and_then(|l| nearby.lobby_radio(l))
        .and_then(|hub| hub.error())
    else {
        return;
    };
    error!(%reason, "Closing lobby because the Bluetooth host failed");
    #[cfg(target_os = "linux")]
    nearby.host_pairing.cancel();
    nearby.active_radio = None;
    nearby.selected = None;
    // Release the failed driver. Refresh or hosting again starts a new one.
    if let Some(radio) = nearby.radios.get_mut(&NativeKind::Bluetooth) {
        radio.hub = None;
        radio.advertisement = None;
        radio.started = true;
    }
    if let Some(mut last) = last {
        last.clear();
    }
    network.clear_lobby();
    network.choice = super::network::Choice::Nearby;
    network.error = Some(format!("Bluetooth lobby closed. {reason}"));
    *page = Page::Nearby;
}

/// A physical lease follows the lobby into the race and back, independently of
/// which player owns the room. Leaving setup/session ownership cancels first,
/// before delivering any ready connection result to the lobby.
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
        nearby.wifi_mode = None;
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        nearby.hotspot.stop_host();
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        nearby.direct.stop_host();
    } else if let Some(network) = network.as_mut()
        && let Some(result) = nearby.connection.poll()
    {
        match result {
            Ok(joined) => {
                if let Err(error) = network.connect_discovered(
                    joined.addresses,
                    joined.spectating,
                    Some(joined.local),
                ) {
                    network.error = Some(error.to_string());
                    nearby.connection.cancel();
                }
            }
            Err(error) => network.error = Some(format!("Cannot establish nearby Wi-Fi: {error}")),
        }
    }
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    let error = nearby.hotspot.error();
    #[cfg(target_os = "windows")]
    let error = error.or_else(|| nearby.direct.error());
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    if let Some(error) = error {
        nearby.error = Some(error);
    }
}
pub(super) fn announcement(lobby: &nfm_net::lobby::Lobby, racing: bool) -> Option<Announcement> {
    let view = lobby.view()?;
    if view.kind != nfm_net::lobby::Kind::Casual || !view.listed {
        return None;
    }
    if !matches!(lobby.network(), nfm_net::link::Network::Ip) {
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
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    let (bootstrap, hosting) = (nearby.hotspot.ready(), nearby.hotspot.hosting());
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    let (bootstrap, hosting) = (false, false);
    let native_listener = bootstrap
        || active.is_some_and(|(l, _)| l.listener_addr().is_some_and(nfm_net::link::Route::native));
    nearby.poll_radio(
        browsing,
        native.clone().filter(|_| native_listener),
        native_room || hosting,
        bootstrap,
    );
    #[cfg(target_os = "linux")]
    {
        // Racing rooms can still be advertised. Only a visible host lobby
        // can present the user with a guest's confirmation request.
        let host = active
            .filter(|(lobby, racing)| {
                !racing
                    && lobby.is_host()
                    && native_listener
                    && native.is_some()
                    && page.as_deref() == Some(&Page::Lobby)
            })
            .and_then(|(lobby, _)| nearby.lobby_radio(lobby));
        if let Err(error) = nearby.host_pairing.sync_host(host.as_ref()) {
            nearby.radio_error = Some(format!("Bluetooth pairing unavailable: {error}"));
        }
    }
    #[cfg(target_os = "windows")]
    nearby.direct.update(browsing, native);
    #[cfg(target_os = "linux")]
    {
        if !matches!(page.as_deref(), Some(Page::Nearby | Page::NearbyDetails)) {
            nearby.direct.stop_search();
        }
        nearby.direct.update(native);
    }
    nearby.poll_lan(browsing, hosted);
    nearby.list_games(browsing);
}

#[cfg(all(test, target_os = "windows"))]
#[test]
fn leaving_bluetooth_room_disconnects_once_while_browsing_continues() {
    use nfm_nearby::radio::{Command, Node};
    let (commands, incoming) = async_channel::bounded(32);
    let (_events, events) = async_channel::bounded(32);
    let hub = nfm_net::nearby::Hub::bluetooth(
        Node {
            id: 42,
            commands,
            events,
        },
        nfm_net::protocol::VERSION,
    )
    .unwrap();
    let mut nearby = Nearby::default();
    nearby.inject_radio(NativeKind::Bluetooth, hub.clone());
    nearby.bluetooth().unwrap();
    nearby.poll_radio(false, None, true, false);
    nearby.poll_radio(true, None, true, false);
    hub.command(Command::Browse(false)).unwrap();
    nearby.poll_radio(true, None, false, false);
    nearby.poll_radio(true, None, false, false);
    hub.command(Command::Browse(true)).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    nfm_runtime::spawn(async move {
        while let Ok(command) = incoming.recv().await {
            if matches!(command, Command::Disconnect | Command::Browse(_)) {
                tx.send(command).unwrap();
            }
        }
    })
    .unwrap()
    .forget();
    let next = || rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
    assert!(matches!(next(), Command::Browse(false)));
    assert!(matches!(next(), Command::Disconnect));
    assert!(matches!(next(), Command::Browse(true)));
}

impl Nearby {
    #[cfg(target_os = "windows")]
    fn disconnect_bluetooth(&self) {
        if let Some(hub) = self
            .radios
            .get(&NativeKind::Bluetooth)
            .and_then(|radio| radio.hub.as_ref())
            && let Err(error) = hub.command(nfm_nearby::radio::Command::Disconnect)
        {
            warn!(%error, "Could not disconnect Bluetooth session");
        }
    }

    fn poll_radio(
        &mut self,
        browsing: bool,
        advertisement: Option<nfm_nearby::direct::Advertisement>,
        in_use: bool,
        bootstrap: bool,
    ) {
        #[cfg(target_os = "windows")]
        {
            // Returning to Nearby retains the discovery hub, which would
            // otherwise keep the previous room's GATT streams alive.
            let active = in_use && self.active_radio == Some(NativeKind::Bluetooth);
            if !active
                && (self.bluetooth_in_use
                    || (!browsing && self.active_radio == Some(NativeKind::Bluetooth)))
            {
                self.disconnect_bluetooth();
            }
            self.bluetooth_in_use = active;
        }
        if !browsing && !in_use {
            // Dropping the last hub stops scanning and unpublishes the GATT
            // server. Existing streams keep their own handles while draining.
            self.radios.clear();
            self.active_radio = None;
            self.radio_error = None;
            return;
        }
        let kinds = [
            NativeKind::Bluetooth,
            #[cfg(target_os = "macos")]
            NativeKind::Apple,
        ];
        for kind in kinds {
            if browsing && !self.radios.get(&kind).is_some_and(|r| r.started) {
                self.radios.entry(kind).or_default().started = true;
                if let Err(error) = self.radio(kind) {
                    self.radio_error = Some(format!("Nearby transport unavailable: {error}"));
                }
            }
            let active = self.active_radio == Some(kind);
            let info = advertisement.clone().filter(|_| active);
            let setup = bootstrap && active;
            if let Some(radio) = self.radios.get_mut(&kind)
                && let Some(hub) = &radio.hub
            {
                if let Some(error) = hub.error() {
                    self.radio_error = Some(format!("Nearby transport unavailable: {error}"));
                    continue;
                }
                if radio.advertisement.as_ref() != Some(&(info.clone(), setup)) {
                    let mut properties = info.as_ref().map_or_else(
                        Default::default,
                        nfm_nearby::direct::Advertisement::properties,
                    );
                    if setup {
                        properties.insert("bootstrap".into(), "1".into());
                    }
                    match hub.command(nfm_nearby::radio::Command::Advertise(Some(properties))) {
                        Ok(()) => radio.advertisement = Some((info, setup)),
                        Err(error) => {
                            self.radio_error =
                                Some(format!("Nearby transport unavailable: {error}"));
                        }
                    }
                }
            }
        }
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
            for (&kind, radio) in &self.radios {
                if let Some(hub) = &radio.hub {
                    for (address, info, hotspot) in hub.games() {
                        let target = if kind == NativeKind::Bluetooth && hotspot {
                            Target::Hotspot(address)
                        } else {
                            Target::Native {
                                address,
                                radio: kind,
                            }
                        };
                        self.games.push(Game::new(info, target));
                    }
                }
            }
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            {
                #[cfg(target_os = "linux")]
                let games = self.direct.games();
                #[cfg(target_os = "windows")]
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

mod connection;
mod hotspot;
