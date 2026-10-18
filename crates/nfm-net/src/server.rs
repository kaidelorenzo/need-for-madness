//! Match lifecycle and UDP boundary around the authoritative input publisher.
use crate::config::prediction_window;
use crate::{
    Error, Result,
    authority::Authority,
    clock::AuthorityClock,
    config::{MatchConfig, Routing},
    inputs::InputTimeline,
    protocol::{InputReceipt, MAX_PACKET, Packet},
    transport::{Assembler, Socket, fragments},
};
use nfm_sim::{definition::RaceDefinition, race::Snapshot};
use std::{
    io,
    net::{SocketAddr, UdpSocket},
    time::{Duration, Instant},
};
struct Peer {
    endpoint: crate::peer::Endpoint,
    ready: bool,
    selection: nfm_sim::player::PlayerSelection,
}
pub struct Server {
    socket: UdpSocket,
    session: u64,
    config: MatchConfig,
    content: [u8; 32],
    peers: Vec<Peer>,
    last_broadcast: Option<Instant>,
    last_clock: Option<Instant>,
    definition: RaceDefinition,
    authority: Option<Authority>,
    timeline: InputTimeline,
    clock: AuthorityClock,
    bridge: Socket,
    assembler: Assembler,
    sequence: u32,
    has_input: bool,
    manifest: Option<Vec<u8>>,
    collecting: bool,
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
        Self::with_options(
            address,
            session,
            config,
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
        Self::with_options(
            address,
            session,
            MatchConfig {
                players: definition.humans(),
                routing,
                ..MatchConfig::default()
            },
            definition,
        )
    }
    /// # Errors
    /// Rejects inconsistent rosters or socket configuration failures.
    pub fn with_options(
        address: SocketAddr,
        session: u64,
        config: MatchConfig,
        definition: &RaceDefinition,
    ) -> Result<Self> {
        if config.players != definition.humans() {
            return Err(Error::MatchChanged);
        }
        let socket = UdpSocket::bind(address)?;
        socket.set_nonblocking(true)?;
        Ok(Self {
            socket,
            session,
            config,
            content: definition.fingerprint(),
            peers: Vec::new(),
            last_broadcast: None,
            last_clock: None,
            definition: definition.clone(),
            authority: None,
            timeline: InputTimeline::new(
                config.players.get(),
                definition.tick_hz(),
                u32::try_from(prediction_window(definition.tick_hz())).unwrap_or(120),
            ),
            clock: AuthorityClock::new(
                definition.tick_hz(),
                config.input_window.ticks(definition.tick_hz()),
            ),
            bridge: Socket::default(),
            assembler: Assembler::new(config.players.get()),
            sequence: 0,
            has_input: false,
            manifest: None,
            collecting: false,
        })
    }
    /// Host settings for clients to load before content agreement.
    /// # Errors
    /// Rejects empty/oversized settings, inconsistent rosters, or socket failures.
    pub fn with_manifest(
        address: SocketAddr,
        session: u64,
        config: MatchConfig,
        definition: &RaceDefinition,
        manifest: Vec<u8>,
    ) -> Result<Self> {
        if manifest.is_empty() || manifest.len() > crate::protocol::MAX_MANIFEST_BYTES {
            return Err(Error::InvalidManifest);
        }
        let mut server = Self::with_options(address, session, config, definition)?;
        server.manifest = Some(manifest);
        Ok(server)
    }
    /// Collect per-player choices before publishing the final shared settings.
    pub fn collect_selections(&mut self) {
        self.collecting = true;
    }
    #[must_use]
    pub fn selections(&self) -> Option<Vec<nfm_sim::player::PlayerSelection>> {
        (self.collecting && self.peers.len() == self.config.players.get()).then(|| {
            self.peers
                .iter()
                .map(|peer| peer.selection.clone())
                .collect()
        })
    }
    /// Publish content built by the application after the complete roster joined.
    /// # Errors
    /// Rejects unexpected changes to the roster, rate or settings transfer bounds.
    pub fn publish_content(&mut self, definition: RaceDefinition, manifest: Vec<u8>) -> Result<()> {
        if self.selections().is_none()
            || definition.humans() != self.config.players
            || definition.tick_hz() != self.definition.tick_hz()
            || manifest.is_empty()
            || manifest.len() > crate::protocol::MAX_MANIFEST_BYTES
        {
            return Err(Error::InvalidManifest);
        }
        self.content = definition.fingerprint();
        self.definition = definition;
        self.manifest = Some(manifest);
        self.collecting = false;
        self.last_broadcast = None;
        Ok(())
    }
    /// # Errors
    /// Returns socket address errors.
    pub fn local_addr(&self) -> Result<SocketAddr> {
        Ok(self.socket.local_addr()?)
    }
    #[must_use]
    pub fn started(&self) -> bool {
        self.authority.is_some()
    }
    #[must_use]
    pub fn config(&self) -> MatchConfig {
        self.config
    }
    /// # Errors
    /// Process arrivals and advance fixed-tick deadlines independently of clients.
    pub fn poll(&mut self, now: Instant) -> Result<()> {
        self.advance_authority(now)?;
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
            self.receive(packet, address, now, &mut discovery_budget)?;
        }
        self.advance_authority(now)?;
        self.flush()?;
        if let Some(authority) = &self.authority
            && self
                .last_clock
                .is_none_or(|last| now.saturating_duration_since(last) >= Duration::from_millis(50))
        {
            self.last_clock = Some(now);
            let (frame, digest) = authority.checkpoint();
            for peer in &self.peers {
                self.send(
                    &Packet::Clock {
                        session: self.session,
                        nonce: peer.endpoint.nonce,
                        live_frame: self.clock.live_frame(now),
                        frame,
                        digest,
                    },
                    peer.endpoint.address,
                )?;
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
    fn receive(
        &mut self,
        packet: Packet,
        address: SocketAddr,
        now: Instant,
        discovery_budget: &mut usize,
    ) -> Result<()> {
        match packet {
            Packet::Hello { nonce } => {
                self.join(address, nonce, nfm_sim::player::PlayerSelection::default())?;
            }
            Packet::Join { nonce, selection } => self.join(address, nonce, selection)?,
            Packet::ManifestRequest {
                session,
                nonce,
                part,
            } if session == self.session
                && !self.collecting
                && self.peer_id(address, nonce).is_some()
                && *discovery_budget > 0 =>
            {
                self.manifest_part(address, nonce, part)?;
                *discovery_budget -= 1;
            }
            Packet::Ready {
                session,
                nonce,
                content,
            } if !self.collecting && session == self.session && content == self.content => {
                if let Some(id) = self.peer_id(address, nonce) {
                    self.peers[id].ready = true;
                    if self.authority.is_none()
                        && self.peers.len() == self.config.players.get()
                        && self.peers.iter().all(|peer| peer.ready)
                    {
                        self.authority =
                            Some(Authority::new(&self.definition, self.bridge.clone())?);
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
                    if *discovery_budget == 0 {
                        break;
                    }
                    if let Some(peer) = self.peers.get(usize::from(player)) {
                        self.send(
                            &Packet::PeerInfo {
                                session,
                                player,
                                nonce: peer.endpoint.nonce,
                                address: peer.endpoint.address,
                            },
                            address,
                        )?;
                        *discovery_budget -= 1;
                    }
                }
            }
            Packet::Ggrs {
                session,
                player,
                nonce,
                message,
                part,
                parts,
                payload,
            } if session == self.session
                && self.authority.is_some()
                && self.peer_id(address, nonce) == Some(usize::from(player)) =>
            {
                if let Some(message) = self
                    .assembler
                    .message(player, message, part, parts, payload)
                {
                    self.bridge.receive(player, message);
                }
            }
            Packet::Inputs {
                session,
                player,
                nonce,
                samples,
            } if session == self.session
                && self.authority.is_some()
                && self.peer_id(address, nonce) == Some(usize::from(player)) =>
            {
                self.receive_inputs(address, player, nonce, samples, now)?;
            }
            _ => {}
        }
        Ok(())
    }
    fn manifest_part(&self, address: SocketAddr, nonce: u64, part: u16) -> Result<()> {
        let session = self.session;
        if let Some(bytes) = &self.manifest {
            let parts = bytes.len().div_ceil(crate::protocol::PAYLOAD_BYTES);
            if usize::from(part) < parts {
                let start = usize::from(part) * crate::protocol::PAYLOAD_BYTES;
                let end = (start + crate::protocol::PAYLOAD_BYTES).min(bytes.len());
                self.send(
                    &Packet::ManifestPart {
                        session,
                        nonce,
                        part,
                        parts: u16::try_from(parts).map_err(|_| Error::InvalidManifest)?,
                        payload: bytes[start..end].to_vec(),
                    },
                    address,
                )?;
            }
        }
        Ok(())
    }
    fn receive_inputs(
        &mut self,
        address: SocketAddr,
        player: u8,
        nonce: u64,
        samples: Vec<crate::protocol::InputSample>,
        now: Instant,
    ) -> Result<()> {
        let session = self.session;
        let finished = self.authority.as_ref().is_some_and(Authority::is_finished);
        for &sample in &samples {
            let receipt =
                self.timeline
                    .offer(usize::from(player), sample, self.clock.closed_before(now));
            self.has_input |= receipt == InputReceipt::Accepted;
            self.send(
                &Packet::Receipt {
                    session,
                    nonce,
                    frame: sample.frame,
                    receipt,
                },
                address,
            )?;
        }
        if !finished && self.config.routing == Routing::Relay {
            let hints = Packet::Inputs {
                session,
                player,
                nonce,
                samples,
            };
            for peer in &self.peers {
                if peer.endpoint.address != address {
                    self.send(&hints, peer.endpoint.address)?;
                }
            }
        }
        Ok(())
    }
    /// Latest finalized server state, including official race outcomes.
    #[must_use]
    pub fn snapshot(&self) -> Option<Snapshot> {
        self.authority.as_ref().map(Authority::snapshot)
    }
    fn advance_authority(&mut self, now: Instant) -> Result<()> {
        let Some(authority) = &mut self.authority else {
            return Ok(());
        };
        authority.poll();
        if !authority.running() {
            return Ok(());
        }
        if self.has_input {
            self.clock.start(now);
        }
        let closed_before = self.clock.closed_before(now);
        // Bound catch-up work per poll; networking continues between batches.
        for _ in 0..8 {
            if self.timeline.next_frame() >= closed_before {
                break;
            }
            authority.publish(&self.timeline.finalize())?;
            if authority.is_finished() {
                self.timeline.close();
            } else {
                self.timeline.reopen();
            }
        }
        Ok(())
    }
    fn flush(&mut self) -> Result<()> {
        for (player, message) in self.bridge.outgoing() {
            self.sequence = self.sequence.wrapping_add(1);
            let peer = &self.peers[usize::from(player)];
            for packet in fragments(
                self.session,
                player,
                peer.endpoint.nonce,
                self.sequence,
                &message,
            )? {
                self.send(&packet, peer.endpoint.address)?;
            }
        }
        Ok(())
    }
    fn join(
        &mut self,
        address: SocketAddr,
        nonce: u64,
        selection: nfm_sim::player::PlayerSelection,
    ) -> Result<()> {
        let id = if let Some(id) = self.peer_id(address, nonce) {
            id
        } else if self.peers.len() < self.config.players.get()
            && !self
                .peers
                .iter()
                .any(|peer| peer.endpoint.address == address)
        {
            tracing::info!(peer = self.peers.len(), %address, "peer joined coordinator");
            self.peers.push(Peer {
                endpoint: crate::peer::Endpoint { address, nonce },
                ready: false,
                selection,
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
            .position(|peer| peer.endpoint.address == address && peer.endpoint.nonce == nonce)
    }
    fn welcome(&self, id: usize) -> Result<()> {
        if self.collecting {
            return Ok(());
        }
        let peer = &self.peers[id];
        self.send(
            &Packet::Welcome {
                session: self.session,
                nonce: peer.endpoint.nonce,
                player: u8::try_from(id).map_err(|_| Error::InvalidPeerSlot)?,
                config: self.config,
                started: self.authority.is_some(),
                manifest: self.manifest.is_some(),
                content: self.content,
            },
            peer.endpoint.address,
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
