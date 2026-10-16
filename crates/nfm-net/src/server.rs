//! Content agreement, peer discovery, and an optional opaque GGRS relay.
use crate::{
    Error, Result,
    config::{MatchConfig, Routing},
    protocol::{MAX_PACKET, Packet},
};
use nfm_sim::definition::RaceDefinition;
use std::{
    io,
    net::{SocketAddr, UdpSocket},
    time::{Duration, Instant},
};
struct Peer {
    address: SocketAddr,
    nonce: u64,
    ready: bool,
}
pub struct Server {
    socket: UdpSocket,
    session: u64,
    config: MatchConfig,
    content: [u8; 32],
    peers: Vec<Peer>,
    started: bool,
    last_broadcast: Option<Instant>,
}
impl Server {
    /// # Errors
    /// Returns socket bind or configuration failures.
    pub fn bind(address: SocketAddr, session: u64) -> Result<Self> {
        Self::with_config(address, session, MatchConfig::default())
    }
    /// # Errors
    /// Returns socket bind or configuration failures.
    pub fn with_config(address: SocketAddr, session: u64, config: MatchConfig) -> Result<Self> {
        Self::with_definition(
            address,
            session,
            config.routing,
            &RaceDefinition::practice(config.players),
        )
    }
    /// # Errors
    /// Returns socket bind or configuration failures.
    pub fn with_definition(
        address: SocketAddr,
        session: u64,
        routing: Routing,
        definition: &RaceDefinition,
    ) -> Result<Self> {
        let socket = UdpSocket::bind(address)?;
        socket.set_nonblocking(true)?;
        Ok(Self {
            socket,
            session,
            config: MatchConfig {
                players: definition.players(),
                routing,
            },
            content: definition.fingerprint(),
            peers: Vec::new(),
            started: false,
            last_broadcast: None,
        })
    }
    /// # Errors
    /// Returns socket address errors.
    pub fn local_addr(&self) -> Result<SocketAddr> {
        Ok(self.socket.local_addr()?)
    }
    #[must_use]
    pub fn started(&self) -> bool {
        self.started
    }
    #[must_use]
    pub fn config(&self) -> MatchConfig {
        self.config
    }
    /// # Errors
    /// Returns socket failures. The coordinator never interprets GGRS messages.
    pub fn poll(&mut self, now: Instant) -> Result<()> {
        let mut buffer = [0; MAX_PACKET + 1];
        // Cover several complete rosters per poll so large lobbies do not
        // serialize discovery behind the 250 ms client retry timer.
        let mut discovery_budget = 1024;
        for _ in 0..1024 {
            let (len, address) = match self.socket.recv_from(&mut buffer) {
                Ok(value) => value,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) => return Err(error.into()),
            };
            let Ok(packet) = Packet::decode(&buffer[..len]) else {
                continue;
            };
            match packet {
                Packet::Hello { nonce } => self.join(address, nonce)?,
                Packet::Ready {
                    session,
                    nonce,
                    content,
                } if session == self.session && content == self.content => {
                    if let Some(id) = self.peer_id(address, nonce) {
                        self.peers[id].ready = true;
                        if !self.started
                            && self.peers.len() == self.config.players.get()
                            && self.peers.iter().all(|peer| peer.ready)
                        {
                            self.started = true;
                            self.last_broadcast = None;
                            tracing::info!(
                                session,
                                players = self.peers.len(),
                                "content agreement complete; peers may synchronize GGRS"
                            );
                        }
                    }
                }
                Packet::PeerQuery {
                    session,
                    nonce,
                    players,
                } if session == self.session && self.peer_id(address, nonce).is_some() => {
                    for player in players {
                        if discovery_budget == 0 {
                            break;
                        }
                        if let Some(peer) = self.peers.get(usize::from(player)) {
                            self.send(
                                &Packet::PeerInfo {
                                    session,
                                    player,
                                    nonce: peer.nonce,
                                    address: peer.address,
                                },
                                address,
                            )?;
                            discovery_budget -= 1;
                        }
                    }
                }
                ref packet @ Packet::Ggrs {
                    session,
                    source,
                    target,
                    nonce,
                    ..
                } if session == self.session
                    && self.started
                    && self.config.routing == Routing::Relay
                    && self.peer_id(address, nonce) == Some(usize::from(source))
                    && source != target =>
                {
                    if let Some(peer) = self.peers.get(usize::from(target)) {
                        self.send(packet, peer.address)?;
                    }
                }
                _ => {}
            }
        }
        if self
            .last_broadcast
            .is_none_or(|last| now.saturating_duration_since(last) >= Duration::from_millis(250))
        {
            self.last_broadcast = Some(now);
            for id in 0..self.peers.len() {
                self.welcome(id)?;
            }
        }
        Ok(())
    }
    fn join(&mut self, address: SocketAddr, nonce: u64) -> Result<()> {
        let id = if let Some(id) = self.peer_id(address, nonce) {
            id
        } else if self.peers.len() < self.config.players.get()
            && !self.peers.iter().any(|peer| peer.address == address)
        {
            tracing::info!(peer = self.peers.len(), %address, "peer joined coordinator");
            self.peers.push(Peer {
                address,
                nonce,
                ready: false,
            });
            self.peers.len() - 1
        } else {
            return Ok(());
        };
        self.welcome(id)
    }
    fn peer_id(&self, address: SocketAddr, nonce: u64) -> Option<usize> {
        self.peers
            .iter()
            .position(|peer| peer.address == address && peer.nonce == nonce)
    }
    fn welcome(&self, id: usize) -> Result<()> {
        let peer = &self.peers[id];
        self.send(
            &Packet::Welcome {
                session: self.session,
                nonce: peer.nonce,
                player: u8::try_from(id).map_err(|_| Error::InvalidPeerSlot)?,
                config: self.config,
                started: self.started,
                content: self.content,
            },
            peer.address,
        )
    }
    fn send(&self, packet: &Packet, address: SocketAddr) -> Result<()> {
        let bytes = packet.encode()?;
        match self.socket.send_to(&bytes, address) {
            Ok(_) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}
pub const SERVER_POLL_INTERVAL: Duration = Duration::from_millis(5);
