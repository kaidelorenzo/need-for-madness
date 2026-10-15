//! Cooperative input collection and relay; missing inputs never become final.
use crate::{
    Error, Result,
    config::{MatchConfig, Routing},
    protocol::{MAX_PACKET, Packet, authority_batch_size},
};
use nfm_sim::definition::RaceDefinition;
use nfm_sim::{input::Input, rollback::HISTORY_SECONDS};
use std::{
    collections::BTreeMap,
    io,
    net::{SocketAddr, UdpSocket},
    time::{Duration, Instant},
};
const MAX_DATAGRAMS_PER_POLL: usize = 128;
struct Peer {
    address: SocketAddr,
    nonce: u64,
    ack: Option<u32>,
    pending: BTreeMap<u32, Input>,
    ready: bool,
}
pub struct Server {
    socket: UdpSocket,
    session: u64,
    config: MatchConfig,
    content: [u8; 32],
    broadcast_interval: Duration,
    history_limit: u32,
    peers: Vec<Peer>,
    finalized: BTreeMap<u32, Vec<Input>>,
    frame: u32,
    started: Option<Instant>,
    last_broadcast: Option<Instant>,
}
impl Server {
    /// # Errors
    /// Returns socket bind or nonblocking configuration failures.
    pub fn bind(address: SocketAddr, session: u64) -> Result<Self> {
        Self::with_config(address, session, MatchConfig::default())
    }
    /// # Errors
    /// Returns socket bind or nonblocking configuration failures.
    pub fn with_config(address: SocketAddr, session: u64, config: MatchConfig) -> Result<Self> {
        let definition = RaceDefinition::practice(config.players);
        Self::with_definition(address, session, config.routing, &definition)
    }
    /// Bind a coordinator to a specific immutable race. Each peer must acknowledge
    /// this content fingerprint before any simulation starts.
    /// # Errors
    /// Returns socket bind/nonblocking configuration failures.
    pub fn with_definition(
        address: SocketAddr,
        session: u64,
        routing: Routing,
        definition: &RaceDefinition,
    ) -> Result<Self> {
        let config = MatchConfig {
            players: definition.players(),
            routing,
        };
        let socket = UdpSocket::bind(address)?;
        socket.set_nonblocking(true)?;
        Ok(Self {
            socket,
            session,
            config,
            content: definition.fingerprint(),
            history_limit: definition.tick_hz() * HISTORY_SECONDS,
            broadcast_interval: Duration::from_secs_f64(1.0 / f64::from(definition.tick_hz())),
            peers: Vec::new(),
            finalized: BTreeMap::new(),
            frame: 0,
            started: None,
            last_broadcast: None,
        })
    }
    /// # Errors
    /// Returns a socket address lookup failure.
    pub fn local_addr(&self) -> Result<SocketAddr> {
        Ok(self.socket.local_addr()?)
    }
    #[must_use]
    pub fn frame(&self) -> u32 {
        self.frame
    }
    #[must_use]
    pub fn started(&self) -> bool {
        self.started.is_some()
    }
    #[must_use]
    pub fn config(&self) -> MatchConfig {
        self.config
    }
    /// # Errors
    /// Returns I/O errors or a timeout when a peer exceeds the replay window.
    pub fn poll(&mut self, now: Instant) -> Result<()> {
        self.receive(now)?;
        if self.started.is_none() {
            return Ok(());
        }
        let before = self.frame;
        for _ in 0..8 {
            if !self
                .peers
                .iter()
                .all(|peer| peer.pending.contains_key(&self.frame))
            {
                break;
            }
            let inputs = self
                .peers
                .iter_mut()
                .map(|peer| {
                    peer.pending
                        .remove(&self.frame)
                        .ok_or(Error::IncompleteFrame)
                })
                .collect::<Result<Vec<_>>>()?;
            self.finalized.insert(self.frame, inputs);
            self.frame += 1;
        }
        let advanced = self.frame > before;
        if !advanced
            && self
                .last_broadcast
                .is_some_and(|last| now.saturating_duration_since(last) < self.broadcast_interval)
        {
            return Ok(());
        }
        self.last_broadcast = Some(now);
        self.broadcast()
    }
    fn receive(&mut self, now: Instant) -> Result<()> {
        let mut buffer = [0; MAX_PACKET + 1];
        let mut roster_budget = 128;
        for _ in 0..MAX_DATAGRAMS_PER_POLL {
            let (len, address) = match self.socket.recv_from(&mut buffer) {
                Ok(v) => v,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e.into()),
            };
            let Ok(packet) = Packet::decode(&buffer[..len]) else {
                continue;
            };
            match packet {
                Packet::Hello { nonce } => self.join(address, nonce, now)?,
                Packet::Ready {
                    session,
                    nonce,
                    content,
                } if session == self.session && content == self.content => {
                    if let Some(id) = self.peer_id(address, nonce) {
                        self.peers[id].ready = true;
                        if self.started.is_none()
                            && self.peers.len() == self.config.players.get()
                            && self.peers.iter().all(|peer| peer.ready)
                        {
                            tracing::info!(
                                session = self.session,
                                players = self.peers.len(),
                                "all peers acknowledged race content"
                            );
                            self.started = Some(now);
                            self.last_broadcast = None;
                        }
                    }
                }
                Packet::Inputs {
                    session,
                    nonce,
                    ack,
                    frames,
                } if session == self.session => {
                    if let Some(id) = self.peer_id(address, nonce) {
                        self.inputs(id, ack, frames)?;
                    }
                }
                Packet::PeerQuery {
                    session,
                    nonce,
                    players,
                } if session == self.session && self.config.routing == Routing::Direct => {
                    if self.peer_id(address, nonce).is_none() {
                        continue;
                    }
                    for player in players {
                        if roster_budget == 0 {
                            break;
                        }
                        if let Some(peer) = self.peers.get(usize::from(player)) {
                            self.send(
                                &Packet::PeerInfo {
                                    session: self.session,
                                    player,
                                    nonce: peer.nonce,
                                    address: peer.address,
                                },
                                address,
                            )?;
                            roster_budget -= 1;
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
    fn peer_id(&self, address: SocketAddr, nonce: u64) -> Option<usize> {
        self.peers
            .iter()
            .position(|p| p.address == address && p.nonce == nonce)
    }
    fn join(&mut self, address: SocketAddr, nonce: u64, _now: Instant) -> Result<()> {
        let id = if let Some(id) = self.peer_id(address, nonce) {
            id
        } else if self.peers.len() < self.config.players.get()
            && !self.peers.iter().any(|p| p.address == address)
        {
            tracing::info!(peer = self.peers.len(), %address, "peer joined coordinator");
            self.peers.push(Peer {
                address,
                nonce,
                ack: None,
                pending: BTreeMap::new(),
                ready: false,
            });
            self.peers.len() - 1
        } else {
            return Ok(());
        };
        self.send_welcome(id)
    }
    fn inputs(&mut self, id: usize, ack: Option<u32>, frames: Vec<(u32, Input)>) -> Result<()> {
        let peer = &mut self.peers[id];
        if let Some(ack) = ack.filter(|&n| n < self.frame) {
            peer.ack = Some(peer.ack.map_or(ack, |old| old.max(ack)));
        }
        let mut accepted = Vec::with_capacity(frames.len());
        for (frame, input) in frames {
            if frame >= self.frame
                && u64::from(frame) < u64::from(self.frame) + u64::from(self.history_limit)
            {
                let first = *peer.pending.entry(frame).or_insert(input);
                accepted.push((frame, first));
            }
        }
        if self.config.routing == Routing::Relay && !accepted.is_empty() {
            let packet = Packet::PeerInputs {
                session: self.session,
                player: peer_slot(id)?,
                nonce: peer.nonce,
                frames: accepted,
            };
            for (other, target) in self.peers.iter().enumerate() {
                if other != id {
                    self.send(&packet, target.address)?;
                }
            }
        }
        Ok(())
    }
    fn broadcast(&mut self) -> Result<()> {
        for (id, peer) in self.peers.iter().enumerate() {
            self.send_welcome(id)?;
            let from = peer.ack.map_or(0, |n| n + 1);
            if self.frame.saturating_sub(from) > self.history_limit {
                return Err(Error::HistoryExpired);
            }
            let frames = self
                .finalized
                .range(from..)
                .take(authority_batch_size(self.config.players))
                .map(|(&n, v)| (n, v.clone()))
                .collect::<Vec<_>>();
            if !frames.is_empty() {
                self.send(
                    &Packet::Authority {
                        session: self.session,
                        frames,
                    },
                    peer.address,
                )?;
            }
        }
        let oldest = self
            .peers
            .iter()
            .map(|p| p.ack.map_or(0, |n| n.saturating_sub(1)))
            .min()
            .unwrap_or(0);
        self.finalized.retain(|&n, _| n >= oldest);
        Ok(())
    }
    fn send_welcome(&self, id: usize) -> Result<()> {
        let peer = &self.peers[id];
        self.send(
            &Packet::Welcome {
                session: self.session,
                nonce: peer.nonce,
                player: peer_slot(id)?,
                config: self.config,
                started: self.started.is_some(),
                content: self.content,
            },
            peer.address,
        )
    }
    fn send(&self, packet: &Packet, address: SocketAddr) -> Result<()> {
        let bytes = packet.encode()?;
        match self.socket.send_to(&bytes, address) {
            Ok(_) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}
fn peer_slot(id: usize) -> Result<u8> {
    u8::try_from(id).map_err(|_| Error::InvalidPeerSlot)
}
pub const SERVER_POLL_INTERVAL: Duration = Duration::from_millis(5);
