//! Match lifecycle and UDP boundary around the authoritative input publisher.
mod performance;
#[cfg(test)]
mod tests;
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
use nfm_runtime::UdpSocket;
use nfm_sim::{definition::RaceDefinition, race::Snapshot};
pub use performance::Performance;
use std::{
    io,
    net::SocketAddr,
    time::{Duration, Instant},
};
struct Peer {
    endpoint: crate::peer::IpEndpoint,
    ready: bool,
    selection: nfm_sim::player::PlayerSelection,
}
struct Publication {
    content: [u8; 32],
    manifest: Vec<u8>,
}
struct Loaded {
    definition: RaceDefinition,
    publication: Publication,
}
struct Running {
    publication: Publication,
    authority: Authority,
    timeline: InputTimeline,
    clock: AuthorityClock,
    has_input: bool,
    performance: performance::Monitor,
}
enum State {
    Collecting,
    Loading,
    Ready(Box<Loaded>),
    Running(Box<Running>),
}
impl State {
    fn publication(&self) -> Option<&Publication> {
        match self {
            Self::Ready(loaded) => Some(&loaded.publication),
            Self::Running(running) => Some(&running.publication),
            Self::Collecting | Self::Loading => None,
        }
    }
}
pub struct Server {
    socket: UdpSocket,
    session: u64,
    config: MatchConfig,
    peers: Vec<Peer>,
    state: State,
    last_broadcast: Option<Instant>,
    last_clock: Option<Instant>,
    bridge: Socket,
    assembler: Assembler,
    sequence: u32,
}
impl Server {
    /// Bind without loading any race content. The complete roster precedes asset loading.
    /// # Errors
    /// Returns socket bind or nonblocking configuration failures.
    pub fn bind(address: SocketAddr, session: u64, config: MatchConfig) -> Result<Self> {
        let socket = UdpSocket::bind(address)?;
        Self::with_socket(socket, session, config)
    }
    /// Retain the UDP endpoint reserved by an interactive lobby.
    /// # Errors
    /// Reports nonblocking configuration failures.
    pub fn with_socket(socket: UdpSocket, session: u64, config: MatchConfig) -> Result<Self> {
        Ok(Self {
            socket,
            session,
            config,
            peers: Vec::new(),
            state: State::Collecting,
            last_broadcast: None,
            last_clock: None,
            bridge: Socket::default(),
            assembler: Assembler::new(config.players.get()),
            sequence: 0,
        })
    }
    #[must_use]
    pub fn selections(&self) -> Option<Vec<nfm_sim::player::PlayerSelection>> {
        matches!(self.state, State::Loading).then(|| {
            self.peers
                .iter()
                .map(|peer| peer.selection.clone())
                .collect()
        })
    }
    /// Publish content built once by the application after the complete roster joined.
    /// # Errors
    /// Rejects publication outside loading, inconsistent rosters or invalid settings sizes.
    pub fn publish_content(&mut self, definition: RaceDefinition, manifest: Vec<u8>) -> Result<()> {
        if !matches!(self.state, State::Loading)
            || definition.humans() != self.config.players
            || manifest.is_empty()
            || manifest.len() > crate::protocol::MAX_MANIFEST_BYTES
        {
            return Err(Error::InvalidManifest);
        }
        let publication = Publication {
            content: definition.fingerprint(),
            manifest,
        };
        self.state = State::Ready(Box::new(Loaded {
            definition,
            publication,
        }));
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
        matches!(self.state, State::Running(_))
    }
    #[must_use]
    pub fn config(&self) -> MatchConfig {
        self.config
    }
    /// Next simulation deadline; transport arrivals wake the owner separately.
    #[must_use]
    pub fn next_wake(&self, now: Instant) -> Duration {
        if let State::Running(running) = &self.state {
            if running.timeline.next_frame() < running.clock.closed_before(now) {
                return Duration::ZERO;
            }
            return running
                .clock
                .next_tick(now)
                .map_or(Duration::from_millis(100), |tick| {
                    tick.saturating_duration_since(now)
                });
        }
        Duration::from_millis(100)
    }
    /// # Errors
    /// Process arrivals and advance fixed-tick deadlines independently of clients.
    pub fn poll(&mut self, now: Instant) -> Result<()> {
        let observed = Instant::now();
        self.advance_authority(now, now)?;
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
        // Diagnostics include time spent processing packets between batches.
        // The simulation cutoff remains the caller's original clock sample.
        self.advance_authority(now, now + observed.elapsed())?;
        self.flush()?;
        if let State::Running(running) = &self.state
            && self
                .last_clock
                .is_none_or(|last| now.saturating_duration_since(last) >= Duration::from_millis(50))
        {
            self.last_clock = Some(now);
            let (frame, digest) = running.authority.checkpoint();
            for peer in &self.peers {
                self.send(
                    &Packet::Clock {
                        session: self.session,
                        nonce: peer.endpoint.nonce,
                        live_frame: running.clock.live_frame(now),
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
        if let State::Running(running) = &mut self.state {
            running.performance.finish_poll();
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
            Packet::Join { nonce, selection } => self.join(address, nonce, selection)?,
            Packet::ManifestRequest {
                session,
                nonce,
                part,
            } if session == self.session
                && self.state.publication().is_some()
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
            } if session == self.session
                && self
                    .state
                    .publication()
                    .is_some_and(|published| content == published.content) =>
            {
                if let Some(id) = self.peer_id(address, nonce) {
                    self.peers[id].ready = true;
                    self.start_if_ready()?;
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
                && self.started()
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
                && self.started()
                && self.peer_id(address, nonce) == Some(usize::from(player)) =>
            {
                self.receive_inputs(address, player, nonce, samples, now)?;
            }
            _ => {}
        }
        Ok(())
    }
    fn start_if_ready(&mut self) -> Result<()> {
        let State::Ready(loaded) = &self.state else {
            return Ok(());
        };
        if !self.peers.iter().all(|peer| peer.ready) {
            return Ok(());
        }
        let authority = Authority::new(&loaded.definition, self.bridge.clone())?;
        let hz = loaded.definition.tick_hz();
        let State::Ready(loaded) = std::mem::replace(&mut self.state, State::Loading) else {
            unreachable!()
        };
        self.state = State::Running(Box::new(Running {
            publication: loaded.publication,
            authority,
            timeline: InputTimeline::new(
                self.config.players.get(),
                hz,
                u32::try_from(prediction_window(hz)).unwrap_or(120),
            ),
            clock: AuthorityClock::new(hz, self.config.input_window.ticks(hz)),
            has_input: false,
            performance: performance::Monitor::default(),
        }));
        self.last_broadcast = None;
        tracing::info!(
            session = self.session,
            players = self.peers.len(),
            "content agreement complete; peers may synchronize GGRS"
        );
        Ok(())
    }
    fn manifest_part(&self, address: SocketAddr, nonce: u64, part: u16) -> Result<()> {
        let session = self.session;
        if let Some(publication) = self.state.publication() {
            let bytes = &publication.manifest;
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
        let State::Running(running) = &self.state else {
            return Ok(());
        };
        let relay = !running.authority.is_finished() && self.config.routing == Routing::Relay;
        let mut accepted = Vec::new();
        for sample in samples {
            let State::Running(running) = &mut self.state else {
                unreachable!()
            };
            let receipt = running.timeline.offer(
                usize::from(player),
                sample,
                running.clock.closed_before(now),
            );
            running.has_input |= receipt == InputReceipt::Accepted;
            if relay && receipt == InputReceipt::Accepted {
                accepted.push(sample);
            }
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
        if !accepted.is_empty() {
            let hints = Packet::Inputs {
                session,
                player,
                nonce,
                samples: accepted,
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
        match &self.state {
            State::Running(running) => Some(running.authority.snapshot()),
            _ => None,
        }
    }
    /// Take ten-second scheduling/work diagnostics, separate from simulation state.
    #[must_use]
    pub fn take_performance(&mut self, now: Instant) -> Option<Performance> {
        match &mut self.state {
            State::Running(running) => running.performance.report(now),
            _ => None,
        }
    }
    fn advance_authority(&mut self, now: Instant, observed: Instant) -> Result<()> {
        let batch_started = Instant::now();
        let State::Running(running) = &mut self.state else {
            return Ok(());
        };
        running.authority.poll();
        if !running.authority.running() {
            return Ok(());
        }
        if running.has_input {
            running.clock.start(now);
        }
        let closed_before = running.clock.closed_before(now);
        let before = running
            .clock
            .closed_before(observed)
            .saturating_sub(running.timeline.next_frame());
        // Bound catch-up work per poll; networking continues between batches.
        for _ in 0..8 {
            if running.timeline.next_frame() >= closed_before {
                break;
            }
            let started = Instant::now();
            let lateness = running
                .clock
                .deadline(running.timeline.next_frame())
                .map_or(Duration::ZERO, |deadline| {
                    (observed + batch_started.elapsed()).saturating_duration_since(deadline)
                });
            running.authority.publish(&running.timeline.finalize())?;
            running
                .performance
                .tick(started.elapsed(), lateness, running.clock.period());
            if running.authority.is_finished() {
                running.timeline.close();
            } else {
                running.timeline.reopen();
            }
        }
        if running.clock.live_frame(now).is_some() {
            let observed = observed + batch_started.elapsed();
            let after = running
                .clock
                .closed_before(observed)
                .saturating_sub(running.timeline.next_frame());
            running.performance.batch(now, before, after);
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
                endpoint: crate::peer::IpEndpoint { address, nonce },
                ready: false,
                selection,
            });
            self.peers.len() - 1
        } else {
            return Ok(());
        };
        if matches!(self.state, State::Collecting) && self.peers.len() == self.config.players.get()
        {
            self.state = State::Loading;
        }
        self.welcome(id)
    }
    fn peer_id(&self, address: SocketAddr, nonce: u64) -> Option<usize> {
        self.peers
            .iter()
            .position(|peer| peer.endpoint.address == address && peer.endpoint.nonce == nonce)
    }
    fn welcome(&self, id: usize) -> Result<()> {
        let peer = &self.peers[id];
        let Some(publication) = self.state.publication() else {
            return self.send(
                &Packet::Waiting {
                    nonce: peer.endpoint.nonce,
                    joined: u16::try_from(self.peers.len()).map_err(|_| Error::InvalidPeerSlot)?,
                    players: self.config.players,
                },
                peer.endpoint.address,
            );
        };
        self.send(
            &Packet::Welcome {
                session: self.session,
                nonce: peer.endpoint.nonce,
                player: u8::try_from(id).map_err(|_| Error::InvalidPeerSlot)?,
                config: self.config,
                started: self.started(),
                content: publication.content,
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

impl nfm_io::Ready for Server {
    fn poll_ready(&mut self, cx: &mut std::task::Context<'_>) -> std::task::Poll<()> {
        self.socket.poll_ready(cx)
    }
}
