//! Reliable pre-race coordination, independent of the gameplay network policy.
//! A host shares the roster; casual sessions hand the bound UDP socket to GGRS.
use crate::link::{Datagram as UdpSocket, Network, Route, Stream};
mod guest;
mod host;
mod migration;
mod modes;
mod recovery;
mod rejoin;
mod relocation;
pub mod transfer;
pub use rejoin::Ticket;
#[cfg(test)]
mod tests;
use crate::{Error, Result, peer::Endpoint};
type Channel = crate::control::Channel<Frame, b'L'>;
use nfm_sim::{player::PlayerSelection, roster::PlayerCount};
use serde::{Deserialize, Serialize};
use std::{
    net::{IpAddr, SocketAddr},
    time::Instant,
};

pub const DEFAULT_PORT: u16 = 7000;
/// Racing slots. Spectators have their own limit.
pub const MAX_DRIVERS: usize = 7;
pub const CAPACITIES: std::ops::RangeInclusive<usize> = 2..=MAX_DRIVERS;
/// Bot count for a full grid with a single human driver.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the lobby roster caps out at seven"
)]
pub const FILL_BOTS: u16 = (MAX_DRIVERS - 1) as u16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Authoritative,
    Casual,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Independent synchronized physics options, not mutually exclusive states"
)]
pub struct Settings {
    pub stage: u8,
    pub custom_stage: Option<String>,
    /// Fill all vacant racing slots after the humans have joined.
    pub fill_bots: bool,
    pub laps: Option<u8>,
    pub tick_hz: u32,
    /// Shared slow-loop period; omitted targets approximately 20 Hz.
    pub ai_planning_interval_ticks: Option<u16>,
    pub experimental_scaling: bool,
    pub contact_history: bool,
    pub scheduled_roughness: bool,
    pub java_bug_fixes: bool,
    pub capacity: PlayerCount,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            stage: 1,
            custom_stage: None,
            fill_bots: true,
            laps: None,
            tick_hz: nfm_sim::race::TICK_HZ,
            ai_planning_interval_ticks: None,
            experimental_scaling: true,
            contact_history: true,
            scheduled_roughness: true,
            java_bug_fixes: true,
            capacity: PlayerCount::new(MAX_DRIVERS).expect("valid default"),
        }
    }
}
impl Settings {
    fn validate_change(&self, view: &View) -> Result<()> {
        self.validate(view.members.len())?;
        if view.kind == Kind::Authoritative
            && (self.tick_hz != view.settings.tick_hz
                || self.ai_planning_interval_ticks != view.settings.ai_planning_interval_ticks)
        {
            return Err(Error::Setup(
                "simulation rates are fixed by the dedicated server",
            ));
        }
        if view.kind == Kind::Authoritative
            && (self.contact_history != view.settings.contact_history
                || self.experimental_scaling != view.settings.experimental_scaling
                || self.scheduled_roughness != view.settings.scheduled_roughness
                || self.java_bug_fixes != view.settings.java_bug_fixes)
        {
            return Err(Error::Setup(
                "physics rules are fixed by the dedicated server",
            ));
        }
        Ok(())
    }
    fn validate(&self, humans: usize) -> Result<()> {
        if let Some(key) = &self.custom_stage {
            PlayerSelection {
                car: Some(key.clone()),
                ..Default::default()
            }
            .validate()
            .map_err(|_| Error::InvalidManifest)?;
            if std::path::Path::new(key)
                .extension()
                .is_none_or(|extension| extension != "txt")
            {
                return Err(Error::InvalidManifest);
            }
        }
        if !(1..=32).contains(&self.stage)
            || self
                .ai_planning_interval_ticks
                .is_some_and(|n| !(1..=240).contains(&n))
            || !(20..=240).contains(&self.tick_hz)
            || self.laps.is_some_and(|laps| !(1..=15).contains(&laps))
            || !CAPACITIES.contains(&self.capacity.get())
            || humans > self.capacity.get()
        {
            return Err(Error::Setup("invalid lobby settings"));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub id: u64,
    pub address: Route,
    pub selection: PlayerSelection,
    pub ready: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct View {
    pub kind: Kind,
    pub owner: u64,
    #[serde(deserialize_with = "departed")]
    pub departed: Vec<u64>,
    pub room_key: Option<String>,
    pub listed: bool,
    pub visibility_revision: u64,
    pub settings: Settings,
    /// Changes to settings or membership invalidate previously advertised readiness.
    pub generation: u64,
    /// Acknowledges owner edits independently of roster/readiness changes.
    pub settings_revision: u64,
    #[serde(deserialize_with = "members")]
    pub members: Vec<Member>,
    #[serde(deserialize_with = "spectators")]
    pub spectators: Vec<u64>,
}
fn departed<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Vec<u64>, D::Error> {
    crate::protocol::Bounded::<_, 256>::deserialize(d).map(|v| v.0)
}
fn members<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Vec<Member>, D::Error> {
    crate::protocol::Bounded::<_, 256>::deserialize(d).map(|v| v.0)
}
fn spectators<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Vec<u64>, D::Error> {
    crate::protocol::Bounded::<_, 32>::deserialize(d).map(|v| v.0)
}
impl View {
    fn validate(&self, local: u64) -> Result<()> {
        self.settings.validate(self.members.len())?;
        if !self.members.iter().any(|m| m.id == local) && !self.spectators.contains(&local) {
            return Err(Error::MatchChanged);
        }
        for (i, id) in self.spectators.iter().enumerate() {
            if self.spectators[..i].contains(id) || self.members.iter().any(|m| m.id == *id) {
                return Err(Error::InvalidManifest);
            }
        }
        for (i, member) in self.members.iter().enumerate() {
            member
                .selection
                .validate()
                .map_err(|_| Error::InvalidManifest)?;
            if !member.address.reachable()
                || self.members[..i]
                    .iter()
                    .any(|old| old.id == member.id || old.address == member.address)
            {
                return Err(Error::Setup("invalid lobby member"));
            }
        }
        Ok(())
    }
    /// Fill the grid up to capacity, excluding spectators from the racer count.
    #[must_use]
    pub fn bot_count(&self) -> u16 {
        if self.settings.fill_bots {
            u16::try_from(
                self.settings
                    .capacity
                    .get()
                    .saturating_sub(self.members.len()),
            )
            .unwrap_or_default()
        } else {
            0
        }
    }

    #[must_use]
    pub fn can_start(&self) -> bool {
        !self.members.is_empty()
            && (self.kind == Kind::Authoritative || self.members.len() >= 2)
            && self.members.iter().all(|m| m.ready)
    }
    /// # Errors
    /// Rejects an externally constructed empty or oversized view.
    pub fn players(&self) -> Result<PlayerCount> {
        PlayerCount::new(self.members.len()).map_err(|_| Error::MatchChanged)
    }
}
#[derive(Serialize, Deserialize)]
pub(crate) enum Frame {
    Settings {
        revision: u64,
        settings: Settings,
    },
    RequestStart {
        #[serde(
            deserialize_with = "crate::shared_content::deserialize",
            serialize_with = "crate::protocol::serialize_bytes"
        )]
        manifest: crate::SharedContent,
    },
    RequestReturn,
    ReplicaPrepare(Box<recovery::Replica>),
    ReplicaAck([u8; 32]),
    ReplicaCommit([u8; 32]),
    ElectionRequest(recovery::Request),
    ElectionVote {
        base: [u8; 32],
        term: u64,
        voter: u64,
        credential: String,
        granted: bool,
    },
    ElectionCommit(recovery::Certificate),

    Mode {
        endpoint: Endpoint,
        selection: PlayerSelection,
        spectating: bool,
    },
    Notice(String),
    CacheContent {
        players: PlayerCount,
        #[serde(
            deserialize_with = "crate::shared_content::deserialize",
            serialize_with = "crate::protocol::serialize_bytes"
        )]
        manifest: crate::SharedContent,
    },
    Nominate {
        base: [u8; 32],
        term: u64,
        candidate: Endpoint,
        credential: Option<String>,
    },
    TransferHost {
        target: u64,
        players: PlayerCount,
        #[serde(
            deserialize_with = "crate::shared_content::deserialize",
            serialize_with = "crate::protocol::serialize_bytes"
        )]
        manifest: crate::SharedContent,
    },
    HostContent {
        // Joins may change the live roster while this bundle is in transit.
        players: PlayerCount,
        #[serde(
            deserialize_with = "crate::shared_content::deserialize",
            serialize_with = "crate::protocol::serialize_bytes"
        )]
        manifest: crate::SharedContent,
    },
    ServerRedirect {
        destination: transfer::Destination,
        rejoining: bool,
    },
    Leave,
    Visibility {
        revision: u64,
        listed: bool,
    },
    Hello {
        endpoint: Endpoint,
        selection: PlayerSelection,
        spectating: bool,
        key: Option<String>,
        credential: String,
        rejoining: bool,
    },
    SpectatorState {
        #[serde(
            deserialize_with = "manifest",
            serialize_with = "crate::protocol::serialize_bytes"
        )]
        state: Vec<u8>,
    },
    Change {
        selection: PlayerSelection,
        ready: bool,
        generation: u64,
    },
    View(View),
    Start {
        view: View,
        #[serde(
            deserialize_with = "crate::shared_content::deserialize",
            serialize_with = "crate::protocol::serialize_bytes"
        )]
        manifest: crate::SharedContent,
    },
    Asset {
        key: String,
        source: String,
    },
    Ack(u64),
    Heartbeat,
    Rejected(String),
    Return(u64),
    Endpoint(Endpoint),
}
impl Frame {
    fn payload_size(&self) -> usize {
        match self {
            Self::RequestStart { manifest }
            | Self::CacheContent { manifest, .. }
            | Self::TransferHost { manifest, .. }
            | Self::HostContent { manifest, .. }
            | Self::Start { manifest, .. } => manifest.len(),
            Self::SpectatorState { state } => state.len(),
            Self::Asset { source, .. } => source.len(),
            Self::ReplicaPrepare(replica) => replica.payload.as_ref().map_or(0, |p| p.bytes.len()),
            _ => 0,
        }
    }
}
fn manifest<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Vec<u8>, D::Error> {
    crate::protocol::bounded_bytes::<_, { crate::protocol::MAX_MANIFEST_BYTES }>(d)
}
enum Role {
    Host(Box<host::Host>),
    Guest(Box<guest::Guest>),
}
pub struct Lobby {
    socket: Option<UdpSocket>,
    // Keep the endpoint reserved while a race owns its receive/send handle.
    reserved_socket: UdpSocket,
    role: Role,
    local: u64,
    host: Route,
}
/// Frozen roster and portable content, consumed exactly once at race startup.
pub struct Launch {
    pub view: View,
    pub manifest: crate::SharedContent,
    pub host: Route,
    pub local: u64,
    socket: UdpSocket,
}
impl Launch {
    #[must_use]
    pub fn is_spectator(&self) -> bool {
        self.view.spectators.contains(&self.local)
    }
    /// # Errors
    /// Rejects non-casual handoffs or a definition with a different human roster.
    pub fn into_casual(
        self,
        definition: &nfm_sim::definition::RaceDefinition,
    ) -> Result<crate::connection::Connection> {
        if self.view.kind != Kind::Casual || definition.humans() != self.view.players()? {
            return Err(Error::MatchChanged);
        }
        self.view.validate(self.local)?;
        let player = self
            .view
            .members
            .iter()
            .position(|m| m.id == self.local)
            .ok_or(Error::InvalidPeerSlot)?;
        let config = crate::casual::MeshConfig {
            bind: self.socket.local_addr()?,
            player: u8::try_from(player).map_err(|_| Error::InvalidPeerSlot)?,
            match_id: self.view.members[0]
                .id
                .wrapping_add(self.view.generation.rotate_left(32)),
            peers: self
                .view
                .members
                .iter()
                .map(|m| Endpoint {
                    address: m.address,
                    nonce: m.id,
                })
                .collect(),
        };
        Ok(crate::casual::Peer::with_socket(config, definition, self.local, self.socket)?.into())
    }
}
impl Lobby {
    /// # Errors
    /// Reports invalid choices or unavailable TCP/UDP endpoints.
    pub fn host(
        bind: SocketAddr,
        kind: Kind,
        settings: Settings,
        selection: PlayerSelection,
    ) -> Result<Self> {
        Self::host_on(Network::Ip, bind.into(), kind, settings, selection)
    }
    /// # Errors
    /// Reports invalid room settings or failure to bind the selected transport.
    #[allow(
        clippy::needless_pass_by_value,
        reason = "Own the supplied room choices while retrying an ephemeral TCP/UDP bind"
    )]
    pub fn host_on(
        network: Network,
        bind: Route,
        kind: Kind,
        settings: Settings,
        selection: PlayerSelection,
    ) -> Result<Self> {
        if bind.native() && kind != Kind::Casual {
            return Err(Error::Setup("Native nearby rooms use casual networking"));
        }
        settings.validate(1)?;
        selection.validate().map_err(|_| Error::InvalidManifest)?;
        let local = crate::identity::new_nonce()?;
        crate::control::bind_host_on(&network, bind, |socket| {
            let address = socket.local_addr()?;
            Ok(Self {
                reserved_socket: socket.clone(),
                socket: Some(socket),
                role: Role::Host(Box::new(host::Host::new_on(
                    network.clone(),
                    address,
                    kind,
                    settings.clone(),
                    local,
                    selection.clone(),
                )?)),
                local,
                host: address,
            })
        })
    }

    /// A dedicated room has no local player; its creator owns the controls.
    /// # Errors
    /// Reports unavailable TCP/UDP endpoints or invalid room settings.
    pub fn dedicated(
        bind: SocketAddr,
        settings: Settings,
        owner: u64,
        key: String,
        listed: bool,
    ) -> Result<Self> {
        settings.validate(0)?;
        crate::control::bind_host(bind, move |socket| {
            let host = socket.local_addr()?.into();
            let socket: UdpSocket = socket.into();
            Ok(Self {
                reserved_socket: socket.clone(),
                socket: Some(socket),
                role: Role::Host(Box::new(host::Host::dedicated(
                    host,
                    settings.clone(),
                    owner,
                    key.clone(),
                    listed,
                )?)),
                local: owner,
                host,
            })
        })
    }
    /// # Errors
    /// Reports invalid choices or unavailable setup endpoints.
    pub fn join_as(
        host: impl Into<Route>,
        selection: PlayerSelection,
        local: u64,
        key: String,
    ) -> Result<Self> {
        Self::join_inner(
            Network::Ip,
            host.into(),
            selection,
            local,
            false,
            Some(key),
            None,
        )
    }
    /// # Errors
    /// Reports unavailable endpoints or invalid selections.
    pub fn spectate_as(
        host: impl Into<Route>,
        selection: PlayerSelection,
        local: u64,
        key: String,
    ) -> Result<Self> {
        Self::join_inner(
            Network::Ip,
            host.into(),
            selection,
            local,
            true,
            Some(key),
            None,
        )
    }
    /// # Errors
    /// Reports invalid choices, endpoint or connection worker creation failures.
    pub fn join(host: impl Into<Route>, selection: PlayerSelection) -> Result<Self> {
        Self::join_inner(
            Network::Ip,
            host.into(),
            selection,
            crate::identity::new_nonce()?,
            false,
            None,
            None,
        )
    }
    /// Watch a casual host without joining its rollback roster.
    /// # Errors
    /// Reports invalid addresses or unavailable setup endpoints.
    pub fn spectate(host: impl Into<Route>, selection: PlayerSelection) -> Result<Self> {
        Self::join_inner(
            Network::Ip,
            host.into(),
            selection,
            crate::identity::new_nonce()?,
            true,
            None,
            None,
        )
    }
    /// Join or spectate over an already connected control channel.
    /// # Errors
    /// Reports invalid selections or endpoint/socket failures.
    pub fn from_stream(
        stream: impl Into<Stream>,
        selection: PlayerSelection,
        spectating: bool,
    ) -> Result<Self> {
        let stream = stream.into();
        Self::join_inner(
            stream.network(),
            stream.peer_addr()?,
            selection,
            crate::identity::new_nonce()?,
            spectating,
            None,
            Some(stream),
        )
    }
    /// Restore a previously issued lobby identity. Driving resumes only before a race.
    /// # Errors
    /// Reports an invalid ticket or unavailable endpoints.
    pub fn rejoin(ticket: &Ticket) -> Result<Self> {
        Self::rejoin_on(Network::Ip, ticket)
    }
    /// # Errors
    /// Reports a stale ticket or failure to reconnect through the selected transport.
    pub fn rejoin_on(network: Network, ticket: &Ticket) -> Result<Self> {
        let mut lobby = Self::join_inner(
            network,
            ticket.host,
            ticket.selection.clone(),
            ticket.local,
            ticket.spectating,
            ticket.key.clone(),
            None,
        )?;
        if let Role::Guest(guest) = &mut lobby.role {
            guest.identity = guest::Identity::Rejoin(ticket.credential.clone());
        }
        Ok(lobby)
    }
    /// The local listen host cannot reconnect without migrating its room.
    #[must_use]
    pub fn rejoin_ticket(&self) -> Option<Ticket> {
        let Role::Guest(guest) = &self.role else {
            return None;
        };
        let view = guest.view.as_ref()?;
        Some(Ticket {
            host: self.host,
            local: self.local,
            credential: guest.identity.credential().to_owned(),
            key: view.room_key.clone(),
            spectating: self.is_spectator(),
            selection: view
                .members
                .iter()
                .find(|m| m.id == self.local)
                .map_or_else(PlayerSelection::default, |m| m.selection.clone()),
        })
    }
    #[must_use]
    pub fn has_rejoin_slots(&self) -> bool {
        matches!(&self.role, Role::Host(h) if !h.reservations.is_empty())
    }
    // Retain owned parameters across ephemeral TCP/UDP allocation retries.
    #[allow(clippy::needless_pass_by_value)]
    fn join_inner(
        network: Network,
        host: Route,
        selection: PlayerSelection,
        local: u64,
        spectating: bool,
        key: Option<String>,
        mut stream: Option<Stream>,
    ) -> Result<Self> {
        if !host.reachable() {
            return Err(Error::Setup("invalid lobby address"));
        }
        selection.validate().map_err(|_| Error::InvalidManifest)?;
        crate::control::bind_host_on(&network, network.unspecified(host)?, |socket| {
            let endpoint = Endpoint {
                address: socket.local_addr()?,
                nonce: local,
            };
            Ok(Self {
                reserved_socket: socket.clone(),
                socket: Some(socket),
                role: Role::Guest(Box::new(guest::Guest::new(
                    network.clone(),
                    host,
                    endpoint,
                    selection.clone(),
                    spectating,
                    key.clone(),
                    &mut stream,
                )?)),
                local,
                host,
            })
        })
    }

    /// Leave deliberately instead of reserving a reconnect slot.
    /// # Errors
    /// Reports an unavailable control channel.
    pub fn leave(&mut self) -> Result<()> {
        match &mut self.role {
            Role::Guest(guest) => guest.leave(),
            Role::Host(host) if host.listener.network().uses_relay() => Ok(()),
            Role::Host(host) => host.depart(),
        }
    }
    #[must_use]
    pub fn network(&self) -> Network {
        self.reserved_socket.network()
    }
    #[must_use]
    pub fn host_addr(&self) -> Route {
        self.host
    }
    #[must_use]
    pub fn local_id(&self) -> u64 {
        self.local
    }
    #[must_use]
    pub fn is_host(&self) -> bool {
        self.view().is_some_and(|view| view.owner == self.local)
    }
    #[must_use]
    pub fn view(&self) -> Option<&View> {
        match &self.role {
            Role::Host(h) => Some(&h.view),
            Role::Guest(g) => g.view.as_ref(),
        }
    }
    /// The physical reliable listener, independent of the room-controls owner.
    /// This remains available when gameplay owns the UDP socket.
    #[must_use]
    pub fn listener_addr(&self) -> Option<Route> {
        matches!(self.role, Role::Host(_)).then_some(self.host)
    }
    /// # Errors
    /// Reports bound socket inspection failures.
    pub fn local_addr(&self) -> Result<Route> {
        Ok(self
            .socket
            .as_ref()
            .ok_or(Error::MatchChanged)?
            .local_addr()?)
    }
    /// # Errors
    /// Rejects changes after start or invalid selections.
    pub fn select(&mut self, selection: PlayerSelection, ready: bool) -> Result<()> {
        selection.validate().map_err(|_| Error::InvalidManifest)?;
        match &mut self.role {
            Role::Host(h) => h.select(selection, ready),
            Role::Guest(g) => g.select(selection, ready),
        }
    }
    /// # Errors
    /// Rejects non-host changes, invalid capacity and edits after starting.
    pub fn settings(&mut self, settings: Settings) -> Result<()> {
        match &mut self.role {
            Role::Host(h) if h.owns_controls() => h.settings(settings),
            Role::Host(_) => Err(Error::MatchChanged),
            Role::Guest(g) => g.settings(settings),
        }
    }
    /// Transfer lobby controls to another connected driver without moving the listener.
    /// The content bundle lets the new owner retain custom track/music and race options.
    /// # Errors
    /// Rejects non-owners, absent drivers, oversized content and transfers after starting.
    pub fn transfer_host(
        &mut self,
        target: u64,
        manifest: impl Into<crate::SharedContent>,
    ) -> Result<()> {
        let manifest = manifest.into();
        let players = self.view().ok_or(Error::MatchChanged)?.players()?;
        match &mut self.role {
            Role::Host(h) if h.owns_controls() => h.transfer_host(target, players, manifest),
            Role::Guest(g) => g.transfer_host(target, manifest),
            Role::Host(_) => Err(Error::MatchChanged),
        }
    }
    /// Take the content bundle accompanying a transfer of lobby ownership.
    pub fn take_host_content(&mut self) -> Option<(PlayerCount, crate::SharedContent)> {
        match &mut self.role {
            Role::Host(h) => h.transferred_content.take(),
            Role::Guest(g) => g.host_content.take(),
        }
    }
    /// Upload one validated custom car to the host before declaring readiness.
    /// # Errors
    /// Rejects invalid/oversized models, inconsistent hashes or committed lobbies.
    pub fn share_car(&mut self, source: String) -> Result<String> {
        let key = shared_car_key(&source)?;
        match &mut self.role {
            Role::Host(host) => {
                host.share_car(key.clone(), source)?;
            }
            Role::Guest(guest) => guest.share_car(key.clone(), source)?,
        }
        Ok(key)
    }
    /// Host-received custom models to include in the final content bundle.
    #[must_use]
    pub fn shared_cars(&self) -> std::collections::BTreeMap<String, String> {
        match &self.role {
            Role::Host(host) => host.assets.clone(),
            Role::Guest(g) => g.shared_cars(),
        }
    }
    /// # Errors
    /// Rejects non-host requests, incomplete readiness or oversized content.
    pub fn start(&mut self, manifest: impl Into<crate::SharedContent>) -> Result<()> {
        let manifest = manifest.into();
        match &mut self.role {
            Role::Host(h) if h.owns_controls() => h.start(manifest),
            Role::Host(_) => Err(Error::MatchChanged),
            Role::Guest(g) => g.start(manifest),
        }
    }
    /// # Errors
    /// Rejects removing the host or changing the frozen roster.
    pub fn remove(&mut self, id: u64) -> Result<()> {
        match &mut self.role {
            Role::Host(h) if h.owns_controls() => h.remove(id),
            Role::Host(_) | Role::Guest(_) => Err(Error::MatchChanged),
        }
    }
    /// Ask the host to bring the whole interactive session back to its lobby.
    /// # Errors
    /// Only the committed host may end the race this way.
    pub fn return_to_lobby(&mut self) -> Result<()> {
        match &mut self.role {
            Role::Host(host) if host.owns_controls() => host.return_to_lobby(),
            Role::Host(_) => Err(Error::MatchChanged),
            Role::Guest(g) => g.return_to_lobby(),
        }
    }
    #[must_use]
    pub fn returning(&self) -> bool {
        match &self.role {
            Role::Host(host) => host.returning(),
            Role::Guest(guest) => guest.returning,
        }
    }
    /// Reacquire gameplay sockets only after the previous race has released them.
    /// TCP lobby membership and uploaded content remain owned by this lobby.
    /// # Errors
    /// Reports socket failures or resuming a session that has not returned.
    pub fn resume(&mut self) -> Result<()> {
        if self.is_spectator() {
            self.socket.take();
        }
        if !self.returning() || self.socket.is_some() {
            return Err(Error::MatchChanged);
        }
        // The lobby and race share a reservation, never concurrent receivers.
        // Retain the endpoint instead of racing asynchronous socket teardown
        // against rebinding the same port on the next round.
        let socket = self.reserved_socket.clone();
        socket.discard_received();
        let endpoint = Endpoint {
            address: socket.local_addr()?,
            nonce: self.local,
        };
        match &mut self.role {
            Role::Host(host) => host.resume(endpoint),
            Role::Guest(guest) => guest.resume(endpoint)?,
        }
        #[cfg(feature = "nearby")]
        if let Network::Nearby(hub) = socket.network() {
            hub.end_race();
        }
        self.socket = Some(socket);
        Ok(())
    }
    /// # Errors
    /// Reports host disconnect, timeout, malformed messages or I/O failures.
    pub fn poll(&mut self) -> Result<()> {
        let now = Instant::now();
        match &mut self.role {
            Role::Host(h) => {
                // A device-created group receives its IP (and possibly its port)
                // after the lobby opens. Resolve the complete endpoint before admission.
                if self.host.is_unspecified()
                    && let Network::Wifi(link) = self.reserved_socket.network()
                    && let address = link.route_address()?
                    && !address.ip().is_unspecified()
                {
                    self.host = address.into();
                    h.bind = self.host;
                    if let Some(member) = h.view.members.iter_mut().find(|m| m.id == self.local) {
                        member.address = self.host;
                    }
                }
                h.poll(now)?;
            }
            Role::Guest(g) => g.poll(now)?,
        }
        if let Role::Guest(g) = &mut self.role
            && let Some(address) = g.relocated.take()
        {
            self.host = address;
        }
        self.apply_recovery()
    }
    /// True while a casual room lacks a majority-certified control host.
    #[must_use]
    pub fn recovering(&self) -> bool {
        match &self.role {
            Role::Guest(g) => g.recovery.active,
            Role::Host(h) => !h.has_quorum(),
        }
    }
    #[must_use]
    pub fn spectator_source(&self) -> Option<u64> {
        let view = self.view()?;
        view.members
            .iter()
            .find(|m| !view.departed.contains(&m.id))
            .map(|m| m.id)
    }
    /// Live control connections, including spectators and pending joins. A
    /// transferred roster can contain reserved identities with no connection.
    #[must_use]
    pub fn has_control_connections(&self) -> bool {
        match &self.role {
            Role::Host(host) => host.local.is_some() || !host.guests.is_empty(),
            Role::Guest(guest) => guest.channel.is_some() || guest.connecting.is_some(),
        }
    }
    /// Number of currently connected room participants, independent of the frozen roster.
    #[must_use]
    pub fn connected_players(&self) -> usize {
        match &self.role {
            Role::Host(h) => h.connected_players(),
            Role::Guest(g) => g.view.as_ref().map_or(0, |v| v.members.len()),
        }
    }
    #[must_use]
    pub fn is_spectator(&self) -> bool {
        self.view()
            .is_some_and(|v| v.spectators.contains(&self.local))
    }
    pub fn take_spectator_state(&mut self) -> Option<Vec<u8>> {
        match &mut self.role {
            Role::Guest(g) => g.state.take(),
            Role::Host(h) => h.local_state.take(),
        }
    }
    pub fn publish_spectator_state(&mut self, frame: u32, state: Vec<u8>) {
        match &mut self.role {
            Role::Host(h) => h.publish_state(frame, state),
            Role::Guest(g) => g.publish_state(state),
        }
    }
    /// # Errors
    /// Only the room-controls owner may change listing visibility.
    pub fn set_listed(&mut self, listed: bool) -> Result<()> {
        match &mut self.role {
            Role::Guest(g) => g.set_listed(listed),
            Role::Host(h) if h.local == Some(self.local) && h.view.owner == self.local => {
                if h.view.listed != listed {
                    h.view.listed = listed;
                    h.view.visibility_revision += 1;
                    h.changed(false);
                }
                Ok(())
            }
            Role::Host(_) => Err(Error::MatchChanged),
        }
    }
    /// Consume a creator's start request on a dedicated room server.
    pub fn take_start_request(&mut self) -> Option<crate::SharedContent> {
        match &mut self.role {
            Role::Host(h) => h.start_request.take(),
            Role::Guest(_) => None,
        }
    }
    /// Report a nonfatal setup failure to the current room owner.
    /// # Errors
    /// Reports an unavailable or saturated owner control channel.
    pub fn notice_owner(&mut self, message: &str) -> Result<()> {
        match &mut self.role {
            Role::Host(host) => host.notice_owner(message),
            Role::Guest(_) => Err(Error::MatchChanged),
        }
    }
    /// # Errors
    /// Releases the dedicated room's reserved UDP socket to its authority.
    pub fn take_authority_socket(&mut self) -> Result<nfm_runtime::UdpSocket> {
        Ok(self.socket.take().ok_or(Error::MatchChanged)?.into_ip()?)
    }
    /// Mark a dedicated room committed after every client acknowledged its manifest.
    pub fn accept_dedicated_commit(&mut self) {
        if let Role::Host(h) = &mut self.role {
            h.take_commit();
        }
    }
    /// # Errors
    /// Reports an inconsistent frozen roster or a previously consumed socket.
    pub fn take_launch(&mut self) -> Result<Option<Launch>> {
        let commit = match &mut self.role {
            Role::Host(h) => h.take_commit(),
            Role::Guest(g) => g.take_commit(),
        };
        let Some((view, manifest)) = commit else {
            return Ok(None);
        };
        view.validate(self.local)?;
        #[cfg(feature = "nearby")]
        if let (Network::Nearby(hub), Route::Nearby(host)) = (self.network(), self.host) {
            hub.configure_race(host.node, &view.members);
        }
        Ok(Some(Launch {
            view,
            manifest,
            host: self.host,
            local: self.local,
            socket: self.socket.take().ok_or(Error::MatchChanged)?,
        }))
    }
}
/// Accept a bare IPv4/IPv6 address or an explicit socket address, using port 7000 by default.
/// # Errors
/// Rejects hostnames, unspecified addresses and zero ports.
pub fn parse_address(value: &str) -> Result<SocketAddr> {
    let value = value.trim();
    let address = value
        .parse::<SocketAddr>()
        .or_else(|_| {
            value
                .parse::<IpAddr>()
                .map(|ip| SocketAddr::new(ip, DEFAULT_PORT))
        })
        .map_err(|_| Error::Setup("enter an IP address, optionally with a port"))?;
    if !crate::config::reachable(address) {
        return Err(Error::Setup(
            "enter a reachable IP address and nonzero port",
        ));
    }
    Ok(address)
}

/// Content-addressed custom car key. Geometry and handling are validated together.
/// # Errors
/// Rejects oversized, malformed, or nonphysical car definitions.
pub fn shared_car_key(source: &str) -> Result<String> {
    if source.len() > 512 * 1024 {
        return Err(Error::InvalidManifest);
    }
    nfm_sim::car::CarDefinition::custom(source).map_err(|_| Error::InvalidManifest)?;
    Ok(format!(
        "cars/shared-{}.rad",
        blake3::hash(source.as_bytes()).to_hex()
    ))
}

impl nfm_io::Ready for Lobby {
    fn poll_ready(&mut self, cx: &mut std::task::Context<'_>) -> std::task::Poll<()> {
        match &mut self.role {
            Role::Host(host) => host.poll_ready(cx),
            Role::Guest(guest) => guest
                .channel
                .as_mut()
                .map_or(std::task::Poll::Pending, |c| c.poll_ready(cx)),
        }
    }
}
