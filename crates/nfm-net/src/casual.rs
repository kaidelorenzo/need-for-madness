//! Serverless full-mesh GGRS. Each peer owns one immutable input stream.
//! Content agreement precedes GGRS synchronization; physics and replay stay shared.
use crate::link::{Datagram as UdpSocket, Route};
use crate::{
    Error, Result,
    config::prediction_window,
    protocol::{MAX_PACKET, Packet},
    session::SessionView,
    transport::{Assembler, Socket, fragments},
};
use ggrs::{
    DesyncDetection, GgrsError, GgrsEvent, P2PSession, PlayerType, SessionBuilder, SessionState,
};
use nfm_sim::{
    definition::RaceDefinition,
    input::Input,
    race::{Simulation, Snapshot},
    rollback::{RaceConfig, RollbackState},
};
use std::{
    io,
    time::{Duration, Instant},
};

pub mod setup;

const HELLO_INTERVAL: Duration = Duration::from_millis(100);
const RECEIVE_BUDGET: usize = 512;

#[derive(Clone, Copy, Default)]
struct Remote {
    nonce: Option<u64>,
    ready: bool,
}

pub(crate) struct MeshConfig {
    pub(crate) bind: Route,
    pub(crate) player: u8,
    pub(crate) peers: Vec<crate::peer::Endpoint>,
    pub(crate) match_id: u64,
}

pub struct Peer {
    config: MeshConfig,
    socket: UdpSocket,
    nonce: u64,
    content: [u8; 32],
    remotes: Vec<Remote>,
    bridge: Socket,
    assembler: Assembler,
    sequence: u32,
    hello_at: Option<Instant>,
    inner: Option<P2PSession<RaceConfig>>,
    state: RollbackState,
    hz: u32,
    pending: Option<Input>,
    confirmed: Option<u32>,
    official: Option<Snapshot>,
    skip: u32,
    stalled: bool,
    interrupted: std::collections::BTreeSet<u8>,
    disconnected: std::collections::BTreeSet<u8>,
}

impl Peer {
    // Only an agreed setup/lobby roster can construct a gameplay mesh.
    pub(crate) fn with_socket(
        config: MeshConfig,
        definition: &RaceDefinition,
        nonce: u64,
        socket: impl Into<UdpSocket>,
    ) -> Result<Self> {
        let socket = socket.into();
        let players = definition.humans();
        if config.peers.len() != players.get() || socket.local_addr()? != config.bind {
            return Err(Error::InvalidCasual(
                "socket or roster differs from agreed setup",
            ));
        }
        Ok(Self {
            remotes: vec![Remote::default(); players.get()],
            assembler: Assembler::new(players.get()),
            content: definition.fingerprint(),
            state: RollbackState::new(Simulation::from_definition(definition)),
            hz: definition.tick_hz(),
            config,
            socket,
            nonce,
            bridge: Socket::default(),
            sequence: 0,
            hello_at: None,
            inner: None,
            pending: None,
            confirmed: None,
            official: None,
            skip: 0,
            stalled: false,
            interrupted: std::collections::BTreeSet::new(),
            disconnected: std::collections::BTreeSet::new(),
        })
    }

    /// # Errors
    /// Reports failures reading the bound UDP address.
    pub fn local_addr(&self) -> crate::Result<Route> {
        Ok(self.socket.local_addr()?)
    }
    #[must_use]
    pub fn player(&self) -> u8 {
        self.config.player
    }
    #[must_use]
    pub fn frame(&self) -> u32 {
        self.state.frame()
    }
    #[must_use]
    pub fn rollbacks(&self) -> u32 {
        self.state.rollbacks
    }
    #[must_use]
    pub fn started(&self) -> bool {
        self.inner
            .as_ref()
            .is_some_and(|session| session.current_state() == SessionState::Running)
    }

    fn agreed(&self) -> bool {
        self.remotes
            .iter()
            .enumerate()
            .all(|(slot, peer)| slot == usize::from(self.player()) || peer.nonce.is_some())
    }

    /// Keep calling even while waiting, prediction stalls, or a race has ended.
    /// # Errors
    /// Reports content mismatches, changed match identities, disconnects and desyncs.
    pub fn poll(&mut self) -> Result<()> {
        self.poll_at(Instant::now())
    }

    /// Like [`Self::poll`], with an explicit clock for network-condition tests.
    ///
    /// # Errors
    /// Returns the same errors as [`Self::poll`].
    ///
    /// # Panics
    /// Panics if a slot in the validated roster no longer fits in a player ID (`u8`).
    pub fn poll_at(&mut self, now: Instant) -> Result<()> {
        let mut buffer = [0; MAX_PACKET + 1];
        for _ in 0..RECEIVE_BUDGET {
            let (length, address) = match self.socket.recv_from(&mut buffer) {
                Ok(packet) => packet,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                // Winsock reports a previous UDP send to a closed port on
                // receive. The shared socket still serves the other peers.
                // Let room membership and GGRS decide who disconnected.
                #[cfg(windows)]
                Err(error)
                    if matches!(self.config.bind, Route::Ip(_))
                        && error.kind() == io::ErrorKind::ConnectionReset =>
                {
                    continue;
                }
                Err(error) => return Err(error.into()),
            };
            let Some(slot) = self
                .config
                .peers
                .iter()
                .position(|peer| peer.address == address)
            else {
                continue;
            };
            if slot == usize::from(self.player()) {
                continue;
            }
            if let Ok(packet) = Packet::decode(&buffer[..length]) {
                self.receive(slot, packet)?;
            }
        }
        if self.inner.is_none()
            && self.agreed()
            && self
                .remotes
                .iter()
                .enumerate()
                .all(|(slot, peer)| slot == usize::from(self.player()) || peer.ready)
        {
            self.synchronize()?;
        }
        if self
            .hello_at
            .is_none_or(|last| now.saturating_duration_since(last) >= HELLO_INTERVAL)
        {
            self.hello_at = Some(now);
            let hello = Packet::CasualHello {
                session: self.config.match_id,
                player: self.player(),
                nonce: self.nonce,
                content: self.content,
                ready: self.agreed(),
            };
            for slot in 0..self.config.peers.len() {
                let player = u8::try_from(slot).expect("validated roster");
                if player != self.player() && !self.disconnected.contains(&player) {
                    self.send(slot, &hello)?;
                }
            }
        }
        if let Some(session) = &mut self.inner {
            session.poll_remote_clients();
            for event in session.events() {
                match event {
                    GgrsEvent::Disconnected { addr } => {
                        self.disconnected.insert(addr);
                        self.interrupted.remove(&addr);
                        tracing::info!(
                            player = addr,
                            "casual player disconnected; continuing with neutral controls"
                        );
                    }
                    GgrsEvent::DesyncDetected { frame, .. } => return Err(Error::Desync(frame)),
                    GgrsEvent::WaitRecommendation { skip_frames } => {
                        self.skip = self.skip.max(skip_frames);
                    }
                    GgrsEvent::NetworkInterrupted { addr, .. } => {
                        self.interrupted.insert(addr);
                        tracing::warn!("casual peer connection interrupted");
                    }
                    GgrsEvent::NetworkResumed { addr } => {
                        self.interrupted.remove(&addr);
                        tracing::info!("casual peer connection resumed");
                    }
                    _ => {}
                }
            }
        }
        self.flush()
    }

    /// Retire a remote input stream after room membership agrees it departed.
    /// GGRS propagates and reconciles its final input boundary; slots never move.
    /// # Errors
    /// Rejects the local slot or an invalid player, or an unsynchronized mesh.
    pub fn disconnect(&mut self, player: u8) -> Result<()> {
        if player == self.player() || usize::from(player) >= self.config.peers.len() {
            return Err(Error::InvalidPeerSlot);
        }
        if self.disconnected.contains(&player) {
            return Ok(());
        }
        let session = self.inner.as_mut().ok_or(Error::MatchChanged)?;
        match session.disconnect_player(usize::from(player)) {
            Ok(()) | Err(GgrsError::InvalidRequest { .. }) => {}
            Err(error) => return Err(error.into()),
        }
        self.disconnected.insert(player);
        self.interrupted.remove(&player);
        self.flush()
    }
    fn receive(&mut self, slot: usize, packet: Packet) -> Result<()> {
        match packet {
            Packet::CasualHello {
                session,
                player,
                nonce,
                content,
                ready,
            } if session == self.config.match_id => {
                if usize::from(player) != slot || self.config.peers[slot].nonce != nonce {
                    return Err(Error::InvalidPeerSlot);
                }
                if content != self.content {
                    return Err(Error::ContentMismatch);
                }
                let peer = &mut self.remotes[slot];
                if peer.nonce.is_some_and(|previous| previous != nonce) {
                    return Err(Error::MatchChanged);
                }
                peer.nonce = Some(nonce);
                peer.ready |= ready;
            }
            Packet::Ggrs {
                session,
                player,
                nonce,
                message,
                part,
                parts,
                payload,
            } if session == self.config.match_id
                && usize::from(player) == slot
                && self.remotes[slot].nonce == Some(nonce) =>
            {
                if let Some(message) = self
                    .assembler
                    .message(player, message, part, parts, payload)
                {
                    self.bridge.receive(player, message);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn synchronize(&mut self) -> Result<()> {
        let mut builder = SessionBuilder::<RaceConfig>::new()
            .with_num_players(self.config.peers.len())?
            .with_fps(usize::try_from(self.hz).expect("validated tick rate"))?
            .with_max_prediction_window(prediction_window(self.hz))
            .with_sparse_saving_mode(false)
            .with_desync_detection_mode(DesyncDetection::On { interval: self.hz })
            .with_disconnect_timeout(Duration::from_secs(10));
        for slot in 0..self.config.peers.len() {
            let player = u8::try_from(slot).expect("validated roster");
            builder = builder.add_player(
                if player == self.player() {
                    PlayerType::Local
                } else {
                    PlayerType::Remote(player)
                },
                slot,
            )?;
        }
        self.inner = Some(builder.start_p2p_session(self.bridge.clone())?);
        Ok(())
    }

    fn send(&self, slot: usize, packet: &Packet) -> Result<()> {
        match self
            .socket
            .send_to(&packet.encode()?, self.config.peers[slot].address)
        {
            Ok(_) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    fn flush(&mut self) -> Result<()> {
        for (slot, message) in self.bridge.outgoing() {
            self.sequence = self.sequence.wrapping_add(1);
            for packet in fragments(
                self.config.match_id,
                self.player(),
                self.nonce,
                self.sequence,
                &message,
            )? {
                self.send(usize::from(slot), &packet)?;
            }
        }
        Ok(())
    }

    /// Capture once per tick, predict immediately, and replay through the shared adapter.
    /// # Errors
    /// Reports GGRS, transport, or incompatible snapshot errors.
    pub fn advance(&mut self, input: Input) -> Result<bool> {
        if !self.started() {
            return Ok(false);
        }
        if self.skip > 0 {
            self.skip -= 1;
            return Ok(false);
        }
        let finished = self.is_finished();
        let input = *self.pending.get_or_insert(if finished {
            input.without_driving()
        } else {
            input
        });
        let local = usize::from(self.player());
        let Some(session) = self.inner.as_mut() else {
            return Ok(false);
        };
        session.add_local_input(local, input)?;
        let before = self.state.frame();
        let requests = match session.advance_frame() {
            Ok(requests) => requests,
            Err(GgrsError::PredictionThreshold | GgrsError::NotSynchronized) => {
                self.stalled = true;
                self.flush()?;
                return Ok(false);
            }
            Err(error) => return Err(error.into()),
        };
        self.stalled = false;
        self.state.apply(requests)?;
        self.confirmed = u32::try_from(session.confirmed_frame())
            .ok()
            .filter(|_| self.state.frame() > 0)
            .map(|frame| frame.min(self.state.frame() - 1));
        if let Some(boundary) = self.confirmed.map(|frame| frame + 1)
            && let Some(snapshot) = self.confirmed_snapshot(boundary)
        {
            self.official = Some(snapshot);
        }
        let advanced = self.state.frame() > before;
        self.stalled = !advanced;
        if advanced {
            self.pending = None;
        }
        self.flush()?;
        Ok(advanced)
    }
}

impl SessionView for Peer {
    fn diagnostics(&self) -> crate::diagnostics::Diagnostics {
        use crate::diagnostics::{Connection, Diagnostics, confirmation_lag};
        Diagnostics {
            dropped_ticks: None,
            connections: (0..self.config.peers.len())
                .filter(|slot| {
                    *slot != usize::from(self.player())
                        && !self
                            .disconnected
                            .contains(&u8::try_from(*slot).expect("validated roster"))
                })
                .map(|slot| Connection {
                    player: Some(u8::try_from(slot).expect("validated roster")),
                    ping_ms: self
                        .inner
                        .as_ref()
                        .and_then(|session| session.network_stats(slot).ok())
                        .map(|stats| stats.ping),
                    interrupted: self
                        .interrupted
                        .contains(&u8::try_from(slot).expect("validated roster")),
                })
                .collect(),
            confirmation_lag_ms: confirmation_lag(self.frame(), self.confirmed, self.hz),
            waiting: self.stalled || !self.interrupted.is_empty() || !self.started(),
            rollbacks: self.state.rollbacks,
            replayed_frames: self.state.replayed_frames,
        }
    }
    fn snapshot(&self) -> Snapshot {
        self.state.snapshot()
    }
    fn confirmed_through(&self) -> Option<u32> {
        self.confirmed
    }
    fn confirmed_snapshot(&self, frame: u32) -> Option<Snapshot> {
        if frame > self.confirmed?.saturating_add(1) {
            return None;
        }
        if frame == self.state.frame() {
            Some(self.state.snapshot())
        } else {
            self.state.saved_snapshot(frame)
        }
    }
    fn official_snapshot(&self) -> Option<&Snapshot> {
        self.official.as_ref()
    }
}

impl nfm_io::Ready for Peer {
    fn poll_ready(&mut self, cx: &mut std::task::Context<'_>) -> std::task::Poll<()> {
        self.socket.poll_ready(cx)
    }
}
