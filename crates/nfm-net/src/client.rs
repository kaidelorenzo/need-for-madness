//! One UDP socket supports both direct peer inputs and server-relayed inputs.
use crate::{
    Error, Result,
    config::{MatchConfig, Routing},
    protocol::{MAX_FRAMES, MAX_PACKET, Packet},
};
use nfm_sim::{definition::RaceDefinition, input::Input, race::Simulation, rollback::Session};
use std::{
    collections::VecDeque,
    io,
    net::{SocketAddr, UdpSocket},
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Clone, Copy)]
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
    started: bool,
    sent: VecDeque<(u32, Input)>,
    peers: Vec<Option<RemotePeer>>,
    last_hello: Option<Instant>,
    last_query: Option<Instant>,
    last_send: Option<Instant>,
    stats: RoutingStats,
    definition: Option<Arc<RaceDefinition>>,
}
impl Client {
    /// # Errors
    /// Returns socket creation or nonblocking configuration failures.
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
            started: false,
            sent: VecDeque::new(),
            peers: Vec::new(),
            last_hello: None,
            last_query: None,
            last_send: None,
            stats: RoutingStats::default(),
            definition: None,
        })
    }
    /// Connect using locally loaded immutable content, checked against the coordinator.
    /// # Errors
    /// Returns UDP socket configuration errors.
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
        self.started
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
    /// Returns I/O errors or invalid/inconsistent authority from the server.
    pub fn poll(&mut self) -> Result<()> {
        if !self.started && elapsed(self.last_hello) {
            self.send(&Packet::Hello { nonce: self.nonce }, self.server)?;
            self.last_hello = Some(Instant::now());
        }
        let before = self.session.as_ref().and_then(Session::confirmed_through);
        let rollbacks_before = self.session.as_ref().map_or(0, |session| session.rollbacks);
        let mut buffer = [0; MAX_PACKET + 1];
        for _ in 0..128 {
            let (len, address) = match self.socket.recv_from(&mut buffer) {
                Ok(v) => v,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e.into()),
            };
            let Ok(packet) = Packet::decode(&buffer[..len]) else {
                continue;
            };
            if address == self.server {
                self.receive_server(packet)?;
            } else if let Packet::PeerInputs {
                session,
                player,
                nonce,
                frames,
            } = packet
                && self.config.is_some_and(|c| c.routing == Routing::Direct)
                && self.session_id == Some(session)
                && self
                    .peers
                    .get(usize::from(player))
                    .and_then(|p| *p)
                    .is_some_and(|peer| peer.address == address && peer.nonce == nonce)
            {
                self.observe(player, frames);
                self.stats.direct_batches += 1;
            }
        }
        if let Some(session) = &self.session
            && session.rollbacks != rollbacks_before
        {
            tracing::debug!(player = ?self.player, frame = session.frame(), rollbacks = session.rollbacks, replayed_frames = session.replayed_frames, "reconciled remote inputs");
        }
        self.query_peers()?;
        if self.session.as_ref().and_then(Session::confirmed_through) != before
            || elapsed(self.last_send)
        {
            self.send_inputs()?;
        }
        Ok(())
    }
    fn receive_server(&mut self, packet: Packet) -> Result<()> {
        match packet {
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
                    || self.config.is_some_and(|c| c != config)
                {
                    return Err(Error::MatchChanged);
                }
                if self
                    .definition
                    .as_ref()
                    .is_some_and(|definition| definition.players() != config.players)
                {
                    let definition = self
                        .definition
                        .as_ref()
                        .expect("selection exists")
                        .for_players(config.players)?;
                    self.definition = Some(Arc::new(definition));
                }
                let definition = self
                    .definition
                    .get_or_insert_with(|| Arc::new(RaceDefinition::practice(config.players)));
                if definition.players() != config.players || definition.fingerprint() != content {
                    return Err(Error::ContentMismatch);
                }
                if self.config.is_none() {
                    self.peers = vec![None; config.players.get()];
                }
                if self.session_id.is_none() {
                    tracing::info!(session, player, players = config.players.get(), routing = ?config.routing, "joined race");
                }
                self.session_id = Some(session);
                self.player = Some(player);
                self.config = Some(config);
                if started && !self.started {
                    tracing::info!(session, player, "all peers ready; starting race");
                    self.started = true;
                    self.session = Some(Session::cooperative(
                        Simulation::from_definition(
                            self.definition.as_ref().expect("content checked"),
                        ),
                        usize::from(player),
                    ));
                }
                self.send(
                    &Packet::Ready {
                        session,
                        nonce: self.nonce,
                        content,
                    },
                    self.server,
                )?;
            }
            Packet::Authority { session, frames } if self.session_id == Some(session) => {
                if let Some(state) = &mut self.session {
                    for (frame, inputs) in frames {
                        state.confirm(frame, inputs)?;
                    }
                }
            }
            Packet::PeerInfo {
                session,
                player,
                nonce,
                address,
            } if self.session_id == Some(session) && self.player != Some(player) => {
                if let Some(peer) = self.peers.get_mut(usize::from(player)) {
                    *peer = Some(RemotePeer { address, nonce });
                }
            }
            Packet::PeerInputs {
                session,
                player,
                frames,
                ..
            } if self.session_id == Some(session)
                && self.config.is_some_and(|c| c.routing == Routing::Relay) =>
            {
                self.observe(player, frames);
                self.stats.relayed_batches += 1;
            }
            _ => {}
        }
        Ok(())
    }
    fn observe(&mut self, player: u8, frames: Vec<(u32, Input)>) {
        if let Some(session) = &mut self.session {
            for (frame, input) in frames {
                // Remote inputs reconcile prediction and confirm complete frames.
                // Ignore packets outside the bounded retention window.
                if let Err(error) = session.observe_remote(usize::from(player), frame, input) {
                    tracing::debug!(player, frame, %error, "ignored remote input");
                }
            }
        }
    }
    fn query_peers(&mut self) -> Result<()> {
        if self.config.is_none_or(|c| c.routing != Routing::Direct) || !elapsed(self.last_query) {
            return Ok(());
        }
        if let (Some(session), Some(player)) = (self.session_id, self.player) {
            let players = self
                .peers
                .iter()
                .enumerate()
                .filter(|(id, p)| *id != usize::from(player) && p.is_none())
                .filter_map(|(id, _)| u8::try_from(id).ok())
                .take(MAX_FRAMES)
                .collect::<Vec<_>>();
            if !players.is_empty() {
                self.send(
                    &Packet::PeerQuery {
                        session,
                        nonce: self.nonce,
                        players,
                    },
                    self.server,
                )?;
            }
            self.last_query = Some(Instant::now());
        }
        Ok(())
    }
    /// # Errors
    /// Returns history exhaustion or I/O errors while sending inputs to authority.
    pub fn advance(&mut self, input: Input) -> Result<()> {
        if let Some(session) = &mut self.session {
            let frame = session.frame();
            session.advance(input)?;
            self.sent.push_back((frame, input));
            while self.sent.len() > session.history_limit() {
                self.sent.pop_front();
            }
            self.send_inputs()?;
        }
        Ok(())
    }
    fn send_inputs(&mut self) -> Result<()> {
        if let (Some(session), Some(state), Some(player)) =
            (self.session_id, &self.session, self.player)
        {
            let retained = self.sent.iter().copied().collect::<Vec<_>>();
            for chunk in retained.chunks(MAX_FRAMES) {
                let frames = chunk.to_vec();
                self.send(
                    &Packet::Inputs {
                        session,
                        nonce: self.nonce,
                        ack: state.confirmed_through(),
                        frames: frames.clone(),
                    },
                    self.server,
                )?;
                if self.config.is_some_and(|c| c.routing == Routing::Direct) {
                    let packet = Packet::PeerInputs {
                        session,
                        player,
                        nonce: self.nonce,
                        frames,
                    };
                    for peer in self.peers.iter().flatten() {
                        // The collector also retransmits complete peer input frames.
                        let _ = self.send(&packet, peer.address);
                    }
                }
            }
        }
        self.last_send = Some(Instant::now());
        Ok(())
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
fn elapsed(time: Option<Instant>) -> bool {
    time.is_none_or(|last| last.elapsed() >= Duration::from_millis(250))
}
