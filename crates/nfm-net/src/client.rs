//! UDP boundary for authoritative streams, proposal receipts, and provisional peer hints.
use crate::peer::Endpoint as RemotePeer;
use crate::{
    Error, Result,
    config::{MatchConfig, Routing},
    inputs::ProposalOutbox,
    protocol::{MAX_INPUT_SAMPLES, MAX_PACKET, MAX_PEERS_PER_QUERY, Packet},
    session::Session,
    transport::{Assembler, Socket, fragments},
};
use nfm_sim::{definition::RaceDefinition, input::Input};
use std::{
    io,
    net::{SocketAddr, UdpSocket},
    sync::Arc,
    time::{Duration, Instant},
};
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
    proposals: ProposalOutbox,
    last_inputs: Option<Instant>,
    remote_clock: Option<(u32, Instant)>,
    checkpoint: Option<(u32, u64)>,
    expected_content: Option<[u8; 32]>,
    manifest: Option<crate::manifest::Download>,
    require_manifest: bool,
    selection: Option<nfm_sim::player::PlayerSelection>,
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
            proposals: ProposalOutbox::default(),
            last_inputs: None,
            remote_clock: None,
            checkpoint: None,
            expected_content: None,
            manifest: None,
            require_manifest: false,
            selection: None,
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
    /// Connect without local race selections. The host must publish settings.
    /// # Errors
    /// Reports socket configuration failures.
    pub fn join(server: SocketAddr, nonce: u64) -> Result<Self> {
        let mut client = Self::connect(server, nonce)?;
        client.require_manifest = true;
        Ok(client)
    }
    /// Join with a locally chosen identity and car, finalized before content agreement.
    /// # Errors
    /// Reports invalid selections or socket configuration failures.
    pub fn join_with_selection(
        server: SocketAddr,
        nonce: u64,
        selection: nfm_sim::player::PlayerSelection,
    ) -> Result<Self> {
        selection.validate().map_err(|_| Error::InvalidManifest)?;
        let mut client = Self::join(server, nonce)?;
        client.selection = Some(selection);
        Ok(client)
    }
    #[must_use]
    pub fn manifest(&self) -> Option<&[u8]> {
        self.manifest
            .as_ref()
            .and_then(crate::manifest::Download::bytes)
    }
    /// Supply assets loaded from the host's settings; readiness follows hash agreement.
    /// # Errors
    /// Rejects a missing welcome, inconsistent roster or differing content.
    pub fn provide_definition(&mut self, definition: Arc<RaceDefinition>) -> Result<()> {
        let config = self.config.ok_or(Error::MatchChanged)?;
        if definition.humans() != config.players
            || Some(definition.fingerprint()) != self.expected_content
        {
            return Err(Error::ContentMismatch);
        }
        self.definition = Some(definition);
        self.manifest = None;
        self.send_ready()
    }
    fn send_ready(&self) -> Result<()> {
        if let (Some(session), Some(content), Some(_)) =
            (self.session_id, self.expected_content, &self.definition)
        {
            self.send(
                &Packet::Ready {
                    session,
                    nonce: self.nonce,
                    content,
                },
                self.server,
            )?;
        }
        Ok(())
    }
    #[must_use]
    pub fn session(&self) -> Option<&Session> {
        self.session.as_ref()
    }
    /// # Errors
    /// Reports failures reading the bound UDP address.
    pub fn local_addr(&self) -> crate::Result<std::net::SocketAddr> {
        Ok(self.socket.local_addr()?)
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
    /// Connection diagnostics include proposal decisions owned by this client,
    /// in addition to the GGRS session's transport and replay measurements.
    #[must_use]
    pub fn diagnostics(&self) -> Option<crate::diagnostics::Diagnostics> {
        use crate::session::SessionView;
        self.session.as_ref().map(|session| {
            let mut diagnostics = session.diagnostics();
            diagnostics.dropped_ticks = Some(self.rejected_inputs());
            diagnostics
        })
    }
    /// # Errors
    /// Reports I/O, content mismatches, disconnects, and GGRS desyncs.
    pub fn poll(&mut self) -> Result<()> {
        self.poll_at(Instant::now())
    }
    /// Poll using an explicit monotonic clock, useful for simulation drivers.
    /// # Errors
    /// Reports the same transport and validation failures as `poll`.
    pub fn poll_at(&mut self, now: Instant) -> Result<()> {
        if !self.server_ready && elapsed(self.last_hello, now) {
            let hello =
                self.selection
                    .as_ref()
                    .map_or(Packet::Hello { nonce: self.nonce }, |selection| {
                        Packet::Join {
                            nonce: self.nonce,
                            selection: selection.clone(),
                        }
                    });
            self.send(&hello, self.server)?;
            self.last_hello = Some(now);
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
            match packet {
                packet @ Packet::Ggrs { .. } => self.receive_message(packet, address),
                packet @ Packet::Inputs { .. } => self.receive_hints(packet, address),
                _ if address == self.server => self.receive_server(&packet, now)?,
                _ => {}
            }
        }
        if let (Some(session), Some(download)) = (self.session_id, &mut self.manifest) {
            let requests = download.requests(now);
            for part in requests {
                self.send(
                    &Packet::ManifestRequest {
                        session,
                        nonce: self.nonce,
                        part,
                    },
                    self.server,
                )?;
            }
        }
        self.query_peers(now)?;
        if self.session.is_none() && self.server_ready && self.definition.is_some() {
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
        self.verify_checkpoint()?;
        self.flush()?;
        self.flush_inputs(false, now)
    }
    fn receive_server(&mut self, packet: &Packet, now: Instant) -> Result<()> {
        match *packet {
            Packet::Welcome {
                session,
                nonce,
                player,
                config,
                started,
                content,
                manifest,
            } if nonce == self.nonce => {
                self.welcome(session, player, config, started, content, manifest)?;
            }
            Packet::ManifestPart {
                session,
                nonce,
                part,
                parts,
                ref payload,
            } if self.session_id == Some(session) && nonce == self.nonce => {
                if let Some(download) = &mut self.manifest {
                    download.receive(part, parts, payload)?;
                }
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
            Packet::Receipt {
                session,
                nonce,
                frame,
                receipt,
            } if self.session_id == Some(session) && nonce == self.nonce => {
                self.proposals.receipt(frame, receipt);
            }
            Packet::Clock {
                session,
                nonce,
                live_frame,
                frame,
                digest,
            } if self.session_id == Some(session) && nonce == self.nonce => {
                if let Some(live) = live_frame
                    && self.remote_clock.is_none_or(|(old, _)| live > old)
                {
                    self.remote_clock = Some((live, now));
                }
                if self.checkpoint.is_none_or(|(old, _)| frame >= old) {
                    self.checkpoint = Some((frame, digest));
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn welcome(
        &mut self,
        session: u64,
        player: u8,
        config: MatchConfig,
        started: bool,
        content: [u8; 32],
        manifest: bool,
    ) -> Result<()> {
        if self.session_id.is_some_and(|id| id != session)
            || self.player.is_some_and(|id| id != player)
            || self.config.is_some_and(|old| old != config)
            || self.expected_content.is_some_and(|old| old != content)
        {
            return Err(Error::MatchChanged);
        }
        if self.config.is_none() {
            self.peers = vec![None; config.players.get()];
            self.assembler = Assembler::new(1);
            if self.definition.is_none() {
                if manifest {
                    self.manifest = Some(crate::manifest::Download::default());
                } else if self.require_manifest {
                    return Err(Error::InvalidManifest);
                } else {
                    self.definition = Some(Arc::new(RaceDefinition::practice(config.players)));
                }
            }
            tracing::info!(
                session,
                player,
                players = config.players.get(),
                "joined race"
            );
        }
        if let Some(definition) = &self.definition {
            if definition.humans() != config.players {
                self.definition = Some(Arc::new(definition.for_humans(config.players)?));
            }
            if self
                .definition
                .as_ref()
                .is_none_or(|definition| definition.fingerprint() != content)
            {
                return Err(Error::ContentMismatch);
            }
        }
        self.session_id = Some(session);
        self.player = Some(player);
        self.config = Some(config);
        self.expected_content = Some(content);
        self.server_ready |= started;
        self.send_ready()
    }
    fn receive_message(&mut self, packet: Packet, address: SocketAddr) {
        let Packet::Ggrs {
            session,
            player,
            nonce,
            message,
            part,
            parts,
            payload,
        } = packet
        else {
            return;
        };
        if address != self.server
            || self.session_id != Some(session)
            || self.player != Some(player)
            || nonce != self.nonce
        {
            return;
        }
        if let Some(message) = self.assembler.message(0, message, part, parts, payload) {
            self.bridge.receive(0, message);
        }
    }
    fn receive_hints(&mut self, packet: Packet, address: SocketAddr) {
        let Packet::Inputs {
            session,
            player,
            nonce,
            samples,
        } = packet
        else {
            return;
        };
        if self.session_id != Some(session) || self.player == Some(player) {
            return;
        }
        let Some(peer) = self.peers.get(usize::from(player)).and_then(|peer| *peer) else {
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
        if let Some(session) = &mut self.session {
            for sample in samples {
                session.hint(player, sample);
            }
        }
        match self.config.map(|config| config.routing) {
            Some(Routing::Direct) => self.stats.direct_batches += 1,
            Some(Routing::Relay) => self.stats.relayed_batches += 1,
            None => {}
        }
    }
    fn query_peers(&mut self, now: Instant) -> Result<()> {
        if !elapsed(self.last_query, now) {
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
            self.last_query = Some(now);
        }
        Ok(())
    }
    /// Predict one tick, or catch up a bounded number of authoritative ticks.
    /// The first sample for a waiting tick remains unchanged.
    /// # Errors
    /// Reports transport, authority, or simulation reconciliation failures.
    pub fn advance(&mut self, input: Input) -> Result<bool> {
        self.advance_at(input, Instant::now())
    }
    /// Advance using the same explicit clock as `poll_at`.
    /// # Errors
    /// Reports the same transport and reconciliation failures as `advance`.
    pub fn advance_at(&mut self, input: Input, now: Instant) -> Result<bool> {
        let live = if let Some((frame, observed)) = self.remote_clock {
            let hz = self
                .definition
                .as_ref()
                .ok_or(Error::MatchChanged)?
                .tick_hz();
            frame.saturating_add(crate::clock::ticks(
                now.saturating_duration_since(observed),
                hz,
            ))
        } else {
            0
        };
        let mut advanced = false;
        let mut proposed = false;
        if let Some(session) = &mut self.session {
            for _ in 0..8 {
                if let Some(sample) = session.propose(input, live) {
                    self.proposals.push(sample);
                    proposed = true;
                }
                let stepped = session.advance()?;
                advanced |= stepped;
                if !stepped || session.frame() >= live {
                    break;
                }
            }
            if let Some(confirmed) = session.confirmed_through() {
                self.proposals.prune(confirmed);
            }
        }
        self.verify_checkpoint()?;
        self.flush()?;
        self.flush_inputs(proposed, now)?;
        Ok(advanced)
    }
    #[must_use]
    pub fn rejected_inputs(&self) -> u64 {
        self.proposals.rejected()
    }
    fn verify_checkpoint(&mut self) -> Result<()> {
        if let (Some(session), Some((frame, digest))) = (&mut self.session, self.checkpoint) {
            session.verify(frame, digest)?;
        }
        Ok(())
    }
    fn flush(&mut self) -> Result<()> {
        let (Some(session), Some(player)) = (self.session_id, self.player) else {
            return Ok(());
        };
        for (_, message) in self.bridge.outgoing() {
            self.sequence = self.sequence.wrapping_add(1);
            for packet in fragments(session, player, self.nonce, self.sequence, &message)? {
                self.send(&packet, self.server)?;
            }
        }
        Ok(())
    }
    fn flush_inputs(&mut self, force: bool, now: Instant) -> Result<()> {
        if self.session.as_ref().is_some_and(Session::is_finished) && !self.proposals.has_restart()
        {
            self.proposals.finish();
            return Ok(());
        }
        if !force
            && self
                .last_inputs
                .is_some_and(|last| now.saturating_duration_since(last) < Duration::from_millis(25))
        {
            return Ok(());
        }
        let (Some(session), Some(player), Some(config)) =
            (self.session_id, self.player, self.config)
        else {
            return Ok(());
        };
        let samples = self.proposals.samples();
        for samples in samples.chunks(MAX_INPUT_SAMPLES) {
            let packet = Packet::Inputs {
                session,
                player,
                nonce: self.nonce,
                samples: samples.to_vec(),
            };
            self.send(&packet, self.server)?;
            if config.routing == Routing::Direct {
                for peer in self.peers.iter().flatten() {
                    self.send(&packet, peer.address)?;
                }
            }
        }
        self.last_inputs = Some(now);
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
fn elapsed(time: Option<Instant>, now: Instant) -> bool {
    time.is_none_or(|last| now.saturating_duration_since(last) >= Duration::from_millis(250))
}
