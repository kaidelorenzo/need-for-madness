//! Reliable pre-race coordination, independent of the gameplay network policy.
//! A host shares the roster; casual sessions hand the bound UDP socket to GGRS.
mod guest;
mod host;
#[cfg(test)]
mod tests;
use crate::{Error, Result, peer::Endpoint};
type Channel = crate::control::Channel<Frame, b'L'>;
use nfm_sim::{player::PlayerSelection, roster::PlayerCount};
use serde::{Deserialize, Serialize};
use std::{
    net::{IpAddr, SocketAddr, UdpSocket},
    time::Instant,
};

pub const DEFAULT_PORT: u16 = 7000;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Authoritative,
    Casual,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub stage: u8,
    pub custom_stage: Option<String>,
    pub bots: u16,
    pub laps: Option<u8>,
    pub tick_hz: u32,
    pub capacity: PlayerCount,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            stage: 1,
            custom_stage: None,
            bots: 0,
            laps: None,
            tick_hz: 120,
            capacity: PlayerCount::new(7).expect("valid default"),
        }
    }
}
impl Settings {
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
            || !(20..=240).contains(&self.tick_hz)
            || self.laps.is_some_and(|laps| !(1..=15).contains(&laps))
            || self.capacity.get() < 2
            || humans > self.capacity.get()
            || self.capacity.get() + usize::from(self.bots) > nfm_sim::roster::MAX_PLAYERS
        {
            return Err(Error::Setup("invalid lobby settings"));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Member {
    pub id: u64,
    #[serde(with = "crate::protocol::socket_address")]
    pub address: SocketAddr,
    pub selection: PlayerSelection,
    pub ready: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct View {
    pub kind: Kind,
    pub settings: Settings,
    /// Changes to settings or membership invalidate previously advertised readiness.
    pub generation: u64,
    #[serde(deserialize_with = "members")]
    pub members: Vec<Member>,
}
fn members<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Vec<Member>, D::Error> {
    crate::protocol::Bounded::<_, 256>::deserialize(d).map(|v| v.0)
}
impl View {
    fn validate(&self, local: u64) -> Result<()> {
        self.settings.validate(self.members.len())?;
        if self.members.is_empty() || !self.members.iter().any(|m| m.id == local) {
            return Err(Error::MatchChanged);
        }
        for (i, member) in self.members.iter().enumerate() {
            member
                .selection
                .validate()
                .map_err(|_| Error::InvalidManifest)?;
            if !crate::config::reachable(member.address)
                || self.members[..i]
                    .iter()
                    .any(|old| old.id == member.id || old.address == member.address)
            {
                return Err(Error::Setup("invalid lobby member"));
            }
        }
        Ok(())
    }
    #[must_use]
    pub fn can_start(&self) -> bool {
        self.members.len() >= 2 && self.members.iter().all(|m| m.ready)
    }
    /// # Errors
    /// Rejects an externally constructed empty or oversized view.
    pub fn players(&self) -> Result<PlayerCount> {
        PlayerCount::new(self.members.len()).map_err(|_| Error::MatchChanged)
    }
}
#[derive(Serialize, Deserialize)]
pub(crate) enum Frame {
    Hello {
        endpoint: Endpoint,
        selection: PlayerSelection,
    },
    Change {
        selection: PlayerSelection,
        ready: bool,
        generation: u64,
    },
    View(View),
    Start {
        view: View,
        #[serde(deserialize_with = "manifest")]
        manifest: Vec<u8>,
    },
    Asset {
        key: String,
        source: String,
    },
    Ack(u64),
    Heartbeat,
    Return(u64),
    Endpoint(Endpoint),
}
fn manifest<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Vec<u8>, D::Error> {
    crate::protocol::Bounded::<_, { crate::protocol::MAX_MANIFEST_BYTES }>::deserialize(d)
        .map(|v| v.0)
}
enum Role {
    Host(host::Host),
    Guest(Box<guest::Guest>),
}
pub struct Lobby {
    socket: Option<UdpSocket>,
    role: Role,
    local: u64,
    host: SocketAddr,
}
/// Frozen roster and portable content, consumed exactly once at race startup.
pub struct Launch {
    pub view: View,
    pub manifest: Vec<u8>,
    pub host: SocketAddr,
    pub local: u64,
    socket: UdpSocket,
}
impl Launch {
    #[must_use]
    pub fn is_host(&self) -> bool {
        self.view
            .members
            .first()
            .is_some_and(|m| m.id == self.local)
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
    /// Retain the host's reserved UDP port for the authority runtime.
    #[must_use]
    pub fn into_socket(self) -> UdpSocket {
        self.socket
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
        settings.validate(1)?;
        selection.validate().map_err(|_| Error::InvalidManifest)?;
        let socket = UdpSocket::bind(bind)?;
        let address = socket.local_addr()?;
        let local = crate::identity::new_nonce()?;
        Ok(Self {
            socket: Some(socket),
            role: Role::Host(host::Host::new(address, kind, settings, local, selection)?),
            local,
            host: address,
        })
    }
    /// # Errors
    /// Reports invalid choices, endpoint or connection worker creation failures.
    pub fn join(host: SocketAddr, selection: PlayerSelection) -> Result<Self> {
        if !crate::config::reachable(host) {
            return Err(Error::Setup("invalid lobby address"));
        }
        selection.validate().map_err(|_| Error::InvalidManifest)?;
        let socket = UdpSocket::bind(crate::config::unspecified(host))?;
        let local = crate::identity::new_nonce()?;
        let endpoint = Endpoint {
            address: socket.local_addr()?,
            nonce: local,
        };
        Ok(Self {
            socket: Some(socket),
            role: Role::Guest(Box::new(guest::Guest::new(host, endpoint, selection)?)),
            local,
            host,
        })
    }
    #[must_use]
    pub fn local_id(&self) -> u64 {
        self.local
    }
    #[must_use]
    pub fn is_host(&self) -> bool {
        matches!(self.role, Role::Host(_))
    }
    #[must_use]
    pub fn view(&self) -> Option<&View> {
        match &self.role {
            Role::Host(h) => Some(&h.view),
            Role::Guest(g) => g.view.as_ref(),
        }
    }
    /// # Errors
    /// Reports bound socket inspection failures.
    pub fn local_addr(&self) -> Result<SocketAddr> {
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
            Role::Host(h) => h.settings(settings),
            Role::Guest(_) => Err(Error::MatchChanged),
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
            Role::Guest(_) => std::collections::BTreeMap::default(),
        }
    }
    /// # Errors
    /// Rejects non-host requests, incomplete readiness or oversized content.
    pub fn start(&mut self, manifest: Vec<u8>) -> Result<()> {
        match &mut self.role {
            Role::Host(h) => h.start(manifest),
            Role::Guest(_) => Err(Error::MatchChanged),
        }
    }
    /// # Errors
    /// Rejects removing the host or changing the frozen roster.
    pub fn remove(&mut self, id: u64) -> Result<()> {
        match &mut self.role {
            Role::Host(h) => h.remove(id),
            Role::Guest(_) => Err(Error::MatchChanged),
        }
    }
    /// Ask the host to bring the whole interactive session back to its lobby.
    /// # Errors
    /// Only the committed host may end the race this way.
    pub fn return_to_lobby(&mut self) -> Result<()> {
        match &mut self.role {
            Role::Host(host) => host.return_to_lobby(),
            Role::Guest(_) => Err(Error::Setup(
                "only the host can return the group to the lobby",
            )),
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
        if !self.returning() || self.socket.is_some() {
            return Err(Error::MatchChanged);
        }
        let socket = UdpSocket::bind(if self.is_host() {
            self.host
        } else {
            crate::config::unspecified(self.host)
        })?;
        let endpoint = Endpoint {
            address: socket.local_addr()?,
            nonce: self.local,
        };
        match &mut self.role {
            Role::Host(host) => host.resume(endpoint),
            Role::Guest(guest) => guest.resume(endpoint)?,
        }
        self.socket = Some(socket);
        Ok(())
    }
    /// # Errors
    /// Reports host disconnect, timeout, malformed messages or I/O failures.
    pub fn poll(&mut self) -> Result<()> {
        let now = Instant::now();
        match &mut self.role {
            Role::Host(h) => h.poll(now),
            Role::Guest(g) => g.poll(now),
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
