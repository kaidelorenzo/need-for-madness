//! Host-owned setup over TCP, followed by a direct GGRS UDP mesh.
//! Only an agreed roster can construct a gameplay peer. No setup sockets survive handoff.
mod guest;
mod host;
mod wire;
use super::{MeshConfig, Peer};
use crate::{
    Error, Result,
    config::{Casual, reachable, unspecified},
    protocol::MAX_MANIFEST_BYTES,
};
use nfm_sim::{definition::RaceDefinition, roster::PlayerCount};
use std::{
    net::{SocketAddr, UdpSocket},
    sync::Arc,
    time::Instant,
};
use wire::Endpoint;
enum Role {
    Host(host::Host),
    Guest(guest::Guest),
    Complete,
}
pub struct Setup {
    socket: Option<UdpSocket>,
    role: Role,
    definition: Option<Arc<RaceDefinition>>,
    nonce: u64,
}
impl Setup {
    /// Host listens for setup TCP and gameplay UDP on the same numeric port.
    /// # Errors
    /// Rejects invalid settings, rosters, endpoints and unavailable ports.
    pub fn host(
        bind: SocketAddr,
        advertise: Option<SocketAddr>,
        definition: Arc<RaceDefinition>,
        manifest: Vec<u8>,
        nonce: u64,
    ) -> Result<Self> {
        Self::host_with_socket(
            UdpSocket::bind(bind)?,
            advertise,
            definition,
            manifest,
            nonce,
        )
    }
    /// Use an already-bound UDP socket, including explicit forwarding endpoints.
    /// # Errors
    /// Same validation and TCP bind failures as `host`.
    pub fn host_with_socket(
        socket: UdpSocket,
        advertise: Option<SocketAddr>,
        definition: Arc<RaceDefinition>,
        manifest: Vec<u8>,
        nonce: u64,
    ) -> Result<Self> {
        let bind = socket.local_addr()?;
        Casual::Host {
            bind,
            advertise,
            players: definition.humans(),
        }
        .validate()
        .map_err(Error::InvalidCasual)?;
        if manifest.is_empty() || manifest.len() > MAX_MANIFEST_BYTES {
            return Err(Error::InvalidManifest);
        }
        let role = Role::Host(host::Host::new(
            bind,
            advertise,
            definition.humans(),
            definition.fingerprint(),
            manifest,
            nonce,
        )?);
        Ok(Self {
            socket: Some(socket),
            role,
            definition: Some(definition),
            nonce,
        })
    }
    /// Wait for player selections before the application loads final content.
    /// # Errors
    /// Rejects invalid selections, endpoints and unavailable TCP/UDP ports.
    pub fn selecting_host(
        bind: SocketAddr,
        advertise: Option<SocketAddr>,
        players: PlayerCount,
        nonce: u64,
        selection: nfm_sim::player::PlayerSelection,
    ) -> Result<Self> {
        selection.validate().map_err(|_| Error::InvalidManifest)?;
        let socket = UdpSocket::bind(bind)?;
        let bind = socket.local_addr()?;
        Casual::Host {
            bind,
            advertise,
            players,
        }
        .validate()
        .map_err(Error::InvalidCasual)?;
        Ok(Self {
            socket: Some(socket),
            role: Role::Host(host::Host::selecting(
                bind, advertise, players, nonce, selection,
            )?),
            definition: None,
            nonce,
        })
    }
    #[must_use]
    pub fn selections(&self) -> Option<Vec<nfm_sim::player::PlayerSelection>> {
        match &self.role {
            Role::Host(host) => host.selections(),
            _ => None,
        }
    }
    /// # Errors
    /// Rejects publication before all selections arrived or after settings were sent.
    pub fn publish_content(&mut self, content: [u8; 32], manifest: Vec<u8>) -> Result<()> {
        match &mut self.role {
            Role::Host(host) => host.publish(content, manifest),
            _ => Err(Error::MatchChanged),
        }
    }
    /// # Errors
    /// Rejects an invalid selection or selection after joining started.
    pub fn select(&mut self, selection: nfm_sim::player::PlayerSelection) -> Result<()> {
        selection.validate().map_err(|_| Error::InvalidManifest)?;
        match &mut self.role {
            Role::Guest(guest) if !guest.connected() => {
                guest.select(selection);
                Ok(())
            }
            _ => Err(Error::MatchChanged),
        }
    }
    /// Connect in a bounded worker; subsequent setup I/O is nonblocking.
    /// # Errors
    /// Rejects incompatible endpoints, UDP bind failures or thread creation failures.
    pub fn join(
        host: SocketAddr,
        bind: Option<SocketAddr>,
        advertise: Option<SocketAddr>,
        nonce: u64,
    ) -> Result<Self> {
        Self::join_with_socket(
            host,
            UdpSocket::bind(bind.unwrap_or_else(|| unspecified(host)))?,
            advertise,
            nonce,
        )
    }
    /// # Errors
    /// Same endpoint validation and connection worker failures as `join`.
    pub fn join_with_socket(
        host: SocketAddr,
        socket: UdpSocket,
        advertise: Option<SocketAddr>,
        nonce: u64,
    ) -> Result<Self> {
        let bind = socket.local_addr()?;
        Casual::Join {
            host,
            bind: Some(bind),
            advertise,
        }
        .validate()
        .map_err(Error::InvalidCasual)?;
        Ok(Self {
            socket: Some(socket),
            role: Role::Guest(guest::Guest::new(host, bind, advertise, nonce)?),
            definition: None,
            nonce,
        })
    }
    /// # Errors
    /// Reports socket address failures or an already completed handoff.
    pub fn local_addr(&self) -> Result<SocketAddr> {
        Ok(self
            .socket
            .as_ref()
            .ok_or(Error::MatchChanged)?
            .local_addr()?)
    }
    #[must_use]
    pub fn connected(&self) -> bool {
        match &self.role {
            Role::Host(_) => true,
            Role::Guest(g) => g.connected(),
            Role::Complete => false,
        }
    }
    #[must_use]
    pub fn player(&self) -> Option<u8> {
        match &self.role {
            Role::Host(_) => Some(0),
            Role::Guest(g) => g.player(),
            Role::Complete => None,
        }
    }
    #[must_use]
    pub fn players(&self) -> Option<PlayerCount> {
        match &self.role {
            Role::Host(h) => Some(h.players()),
            Role::Guest(g) => g.players(),
            Role::Complete => None,
        }
    }
    #[must_use]
    pub fn manifest(&self) -> Option<&[u8]> {
        match &self.role {
            Role::Host(host) => host.manifest(),
            Role::Complete => None,
            Role::Guest(g) => g.manifest(),
        }
    }
    /// # Errors
    /// Rejects local content that differs from the host's selections.
    pub fn provide_definition(&mut self, definition: Arc<RaceDefinition>) -> Result<()> {
        match &mut self.role {
            Role::Guest(guest) => guest.provide(&definition)?,
            Role::Host(host) if host.content() != Some(definition.fingerprint()) => {
                return Err(Error::ContentMismatch);
            }
            Role::Host(_) => {}
            Role::Complete => return Err(Error::MatchChanged),
        }
        self.definition = Some(definition);
        Ok(())
    }
    /// # Errors
    /// Reports malformed setup messages, disconnects, timeouts and socket failures.
    pub fn poll(&mut self) -> Result<()> {
        self.poll_at(Instant::now())
    }
    /// # Errors
    /// Same failures as `poll`, with an explicit deadline clock.
    pub fn poll_at(&mut self, now: Instant) -> Result<()> {
        match &mut self.role {
            Role::Host(h) => h.poll(now),
            Role::Guest(g) => g.poll(now),
            Role::Complete => Ok(()),
        }
    }
    /// Transfer the original UDP socket after every participant loaded content and received the roster.
    /// # Errors
    /// Rejects inconsistent agreed state or UDP configuration failures.
    pub fn take_peer(&mut self) -> Result<Option<Peer>> {
        let config = match &self.role {
            Role::Host(h) => h.config(),
            Role::Guest(g) => g.config(),
            Role::Complete => None,
        };
        let Some(config) = config else {
            return Ok(None);
        };
        let Some(socket) = self.socket.take() else {
            return Ok(None);
        };
        let definition = self.definition.take().ok_or(Error::MatchChanged)?;
        let peer = Peer::with_socket(config, &definition, self.nonce, socket)?;
        self.role = Role::Complete; // Drop TCP connections/listener even if the caller keeps Setup.
        Ok(Some(peer))
    }
}
fn validate_roster(peers: &[Endpoint], players: PlayerCount) -> Result<()> {
    if peers.len() != players.get() || players.get() < 2 {
        return Err(Error::Setup("invalid roster size"));
    }
    for (slot, peer) in peers.iter().enumerate() {
        if !reachable(peer.address)
            || peer.address.is_ipv4() != peers[0].address.is_ipv4()
            || peers[..slot]
                .iter()
                .any(|old| old.address == peer.address || old.nonce == peer.nonce)
        {
            return Err(Error::Setup(
                "duplicate or unreachable peer endpoint/identity",
            ));
        }
    }
    Ok(())
}
fn mesh(bind: SocketAddr, player: u8, match_id: u64, peers: &[Endpoint]) -> MeshConfig {
    MeshConfig {
        bind,
        player,
        match_id,
        peers: peers.to_vec(),
    }
}
