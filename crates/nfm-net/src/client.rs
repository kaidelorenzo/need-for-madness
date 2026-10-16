//! One UDP socket carries discovery and GGRS traffic over direct or relayed paths.
use crate::{
    Error, Result,
    config::{MatchConfig, Routing},
    protocol::{MAX_MESSAGE, MAX_PACKET, MAX_PEERS_PER_QUERY, PAYLOAD_BYTES, Packet},
    session::Session,
    transport::{Assembler, Socket},
};
use nfm_sim::{definition::RaceDefinition, input::Input};
use std::{
    io,
    net::{SocketAddr, UdpSocket},
    sync::Arc,
    time::{Duration, Instant},
};
#[derive(Clone, Copy, PartialEq, Eq)]
struct RemotePeer {
    address: SocketAddr,
    nonce: u64,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct RoutingStats {
    pub direct_batches: u64,
    pub relayed_batches: u64,
}
pub struct Client {
    socket: UdpSocket,
    server: SocketAddr,
    nonce: u64,
    session_id: Option<u64>,
    config: Option<MatchConfig>,
    session: Option<Session>,
    player: Option<u8>,
    server_ready: bool,
    peers: Vec<Option<RemotePeer>>,
    last_hello: Option<Instant>,
    last_query: Option<Instant>,
    stats: RoutingStats,
    definition: Option<Arc<RaceDefinition>>,
    bridge: Socket,
    assembler: Assembler,
    sequence: u32,
}
impl Client {
    /// # Errors
    /// Reports socket creation or nonblocking configuration failures.
    pub fn connect(server: SocketAddr, nonce: u64) -> Result<Self> {
        let socket = UdpSocket::bind(if server.is_ipv4() {
            "0.0.0.0:0"
        } else {
            "[::]:0"
        })?;
        socket.set_nonblocking(true)?;
        Ok(Self {
            socket,
            server,
            nonce,
            session_id: None,
            config: None,
            session: None,
            player: None,
            server_ready: false,
            peers: Vec::new(),
            last_hello: None,
            last_query: None,
            stats: RoutingStats::default(),
            definition: None,
            bridge: Socket::default(),
            assembler: Assembler::new(0),
            sequence: 0,
        })
    }
    /// # Errors
    /// Reports socket configuration failures. Content is checked before GGRS starts.
    pub fn with_definition(
        server: SocketAddr,
        nonce: u64,
        definition: Arc<RaceDefinition>,
    ) -> Result<Self> {
        let mut client = Self::connect(server, nonce)?;
        client.definition = Some(definition);
        Ok(client)
    }
    #[must_use]
    pub fn session(&self) -> Option<&Session> {
        self.session.as_ref()
    }
    #[must_use]
    pub fn player(&self) -> Option<u8> {
        self.player
    }
    #[must_use]
    pub fn started(&self) -> bool {
        self.session.as_ref().is_some_and(Session::running)
    }
    #[must_use]
    pub fn config(&self) -> Option<MatchConfig> {
        self.config
    }
    #[must_use]
    pub fn routing_stats(&self) -> RoutingStats {
        self.stats
    }
    /// # Errors
    /// Reports I/O, content mismatches, disconnects, and GGRS desyncs.
    pub fn poll(&mut self) -> Result<()> {
        if !self.server_ready && elapsed(self.last_hello) {
            self.send(&Packet::Hello { nonce: self.nonce }, self.server)?;
            self.last_hello = Some(Instant::now());
        }
        let mut buffer = [0; MAX_PACKET + 1];
        for _ in 0..512 {
            let (len, address) = match self.socket.recv_from(&mut buffer) {
                Ok(value) => value,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) => return Err(error.into()),
            };
            let Ok(packet) = Packet::decode(&buffer[..len]) else {
                continue;
            };
            if let Packet::Ggrs { .. } = packet {
                self.receive_message(packet, address);
            } else if address == self.server {
                self.receive_server(&packet)?;
            }
        }
        self.query_peers()?;
        if self.session.is_none()
            && self.server_ready
            && self
                .peers
                .iter()
                .enumerate()
                .all(|(id, peer)| Some(id) == self.player.map(usize::from) || peer.is_some())
        {
            let definition = self.definition.as_ref().ok_or(Error::MatchChanged)?;
            self.session = Some(Session::new(
                definition,
                self.player.ok_or(Error::MatchChanged)?,
                self.bridge.clone(),
            )?);
        }
        if let Some(session) = &mut self.session {
            session.poll()?;
        }
        self.flush()
    }
    fn receive_server(&mut self, packet: &Packet) -> Result<()> {
        match *packet {
            Packet::Welcome {
                session,
                nonce,
                player,
                config,
                started,
                content,
            } if nonce == self.nonce => {
                if self.session_id.is_some_and(|id| id != session)
                    || self.player.is_some_and(|id| id != player)
                    || self.config.is_some_and(|old| old != config)
                {
                    return Err(Error::MatchChanged);
                }
                if let Some(definition) = &self.definition
                    && definition.players() != config.players
                {
                    self.definition = Some(Arc::new(definition.for_players(config.players)?));
                }
                let definition = self
                    .definition
                    .get_or_insert_with(|| Arc::new(RaceDefinition::practice(config.players)));
                if definition.fingerprint() != content {
                    return Err(Error::ContentMismatch);
                }
                if self.config.is_none() {
                    self.peers = vec![None; config.players.get()];
                    self.assembler = Assembler::new(config.players.get());
                    tracing::info!(session, player, players = config.players.get(), routing = ?config.routing, "joined race");
                }
                self.session_id = Some(session);
                self.player = Some(player);
                self.config = Some(config);
                self.server_ready |= started;
                self.send(
                    &Packet::Ready {
                        session,
                        nonce: self.nonce,
                        content,
                    },
                    self.server,
                )?;
            }
            Packet::PeerInfo {
                session,
                player,
                nonce,
                address,
            } if self.session_id == Some(session) && self.player != Some(player) => {
                if let Some(peer) = self.peers.get_mut(usize::from(player)) {
                    let value = RemotePeer { address, nonce };
                    if peer.is_some_and(|old| old != value) {
                        return Err(Error::MatchChanged);
                    }
                    *peer = Some(value);
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn receive_message(&mut self, packet: Packet, address: SocketAddr) {
        let Packet::Ggrs {
            session,
            source,
            target,
            nonce,
            message,
            part,
            parts,
            payload,
        } = packet
        else {
            return;
        };
        if self.session_id != Some(session) || self.player != Some(target) || source == target {
            return;
        }
        let Some(peer) = self.peers.get(usize::from(source)).and_then(|peer| *peer) else {
            return;
        };
        let valid = match self.config.map(|config| config.routing) {
            Some(Routing::Direct) => address == peer.address,
            Some(Routing::Relay) => address == self.server,
            None => false,
        };
        if !valid || nonce != peer.nonce {
            return;
        }
        if let Some(bytes) = self
            .assembler
            .receive(source, message, part, parts, payload)
            && let Ok((message, rest)) = postcard::take_from_bytes::<ggrs::Message>(&bytes)
            && rest.is_empty()
        {
            self.bridge.receive(source, message);
            match self.config.map(|config| config.routing) {
                Some(Routing::Direct) => self.stats.direct_batches += 1,
                Some(Routing::Relay) => self.stats.relayed_batches += 1,
                None => {}
            }
        }
    }
    fn query_peers(&mut self) -> Result<()> {
        if !elapsed(self.last_query) {
            return Ok(());
        }
        if let (Some(session), Some(local)) = (self.session_id, self.player) {
            let missing = self
                .peers
                .iter()
                .enumerate()
                .filter(|(id, peer)| *id != usize::from(local) && peer.is_none())
                .map(|(id, _)| u8::try_from(id).map_err(|_| Error::InvalidPeerSlot))
                .collect::<Result<Vec<_>>>()?;
            for players in missing.chunks(MAX_PEERS_PER_QUERY) {
                self.send(
                    &Packet::PeerQuery {
                        session,
                        nonce: self.nonce,
                        players: players.to_vec(),
                    },
                    self.server,
                )?;
            }
            self.last_query = Some(Instant::now());
        }
        Ok(())
    }
    /// One fixed-tick attempt. False means synchronization or prediction is waiting.
    /// The first submitted input for a waiting frame is retained unchanged.
    /// # Errors
    /// Reports socket, GGRS, disconnect, or snapshot failures.
    pub fn advance(&mut self, input: Input) -> Result<bool> {
        let advanced = if let Some(session) = &mut self.session {
            session.advance(input)?
        } else {
            false
        };
        self.flush()?;
        Ok(advanced)
    }
    fn flush(&mut self) -> Result<()> {
        let (Some(session), Some(source), Some(config)) =
            (self.session_id, self.player, self.config)
        else {
            return Ok(());
        };
        for (target, message) in self.bridge.outgoing() {
            let bytes = postcard::to_allocvec(&message).map_err(|_| Error::MessageTooLarge)?;
            if bytes.len() > MAX_MESSAGE {
                return Err(Error::MessageTooLarge);
            }
            let parts = u8::try_from(bytes.len().div_ceil(PAYLOAD_BYTES))
                .map_err(|_| Error::MessageTooLarge)?;
            let address = match config.routing {
                Routing::Relay => self.server,
                Routing::Direct => {
                    self.peers
                        .get(usize::from(target))
                        .and_then(|peer| *peer)
                        .ok_or(Error::MatchChanged)?
                        .address
                }
            };
            self.sequence = self.sequence.wrapping_add(1);
            for (part, payload) in bytes.chunks(PAYLOAD_BYTES).enumerate() {
                self.send(
                    &Packet::Ggrs {
                        session,
                        source,
                        target,
                        nonce: self.nonce,
                        message: self.sequence,
                        part: u8::try_from(part).map_err(|_| Error::MessageTooLarge)?,
                        parts,
                        payload: payload.to_vec(),
                    },
                    address,
                )?;
            }
        }
        Ok(())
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
fn elapsed(time: Option<Instant>) -> bool {
    time.is_none_or(|last| last.elapsed() >= Duration::from_millis(250))
}
