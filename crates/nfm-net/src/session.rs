//! Predictive receiver: GGRS schedules replay; tick history supplies speculative controls.
use crate::config::prediction_window;
use crate::{
    Error, Result,
    authority::{AuthorityConfig, builder},
    inputs::InputHistory,
    protocol::InputSample,
    transport::Socket,
};
use ggrs::{GgrsError, GgrsEvent, GgrsRequest, InputStatus, P2PSession, PlayerType, SessionState};
use nfm_sim::{
    definition::RaceDefinition,
    input::Input,
    race::{Simulation, Snapshot},
    rollback::RollbackState,
};

/// Read-only presentation of applied network history, shared by both session modes.
pub trait SessionView {
    fn diagnostics(&self) -> crate::diagnostics::Diagnostics;
    fn snapshot(&self) -> Snapshot;
    fn confirmed_through(&self) -> Option<u32>;
    fn confirmed_snapshot(&self, frame: u32) -> Option<Snapshot>;
    fn official_snapshot(&self) -> Option<&Snapshot>;
    fn is_finished(&self) -> bool {
        self.official_snapshot()
            .is_some_and(|snapshot| snapshot.race.outcome.is_finished())
    }
}
impl SessionView for Session {
    fn diagnostics(&self) -> crate::diagnostics::Diagnostics {
        use crate::diagnostics::{Connection, Diagnostics, confirmation_lag};
        Diagnostics {
            dropped_ticks: None,
            connections: vec![Connection {
                player: None,
                ping_ms: self.inner.network_stats(0).ok().map(|stats| stats.ping),
                interrupted: self.interrupted,
            }],
            confirmation_lag_ms: confirmation_lag(self.frame(), self.applied_confirmation, self.hz),
            waiting: self.stalled || self.interrupted || !self.running(),
            rollbacks: self.state.rollbacks,
            replayed_frames: self.state.replayed_frames,
        }
    }
    fn snapshot(&self) -> Snapshot {
        self.snapshot()
    }
    fn confirmed_through(&self) -> Option<u32> {
        self.confirmed_through()
    }
    fn confirmed_snapshot(&self, frame: u32) -> Option<Snapshot> {
        self.confirmed_snapshot(frame)
    }
    fn official_snapshot(&self) -> Option<&Snapshot> {
        self.official_snapshot()
    }
}

pub struct Session {
    inner: P2PSession<AuthorityConfig>,
    state: RollbackState,
    history: InputHistory,
    local: usize,
    pending: Option<InputSample>,
    applied_confirmation: Option<u32>,
    official: Option<Snapshot>,
    horizon: u32,
    hz: u32,
    stalled: bool,
    interrupted: bool,
}
impl Session {
    pub(crate) fn new(definition: &RaceDefinition, local: u8, socket: Socket) -> Result<Self> {
        let mut builder = builder(definition)?;
        for id in 0..definition.humans().get() {
            builder = builder.add_player(PlayerType::Remote(0), id)?;
        }
        Ok(Self {
            inner: builder.start_p2p_session(socket)?,
            state: RollbackState::new(Simulation::from_definition(definition)),
            history: InputHistory::new(definition.humans().get(), definition.tick_hz()),
            local: usize::from(local),
            pending: None,
            applied_confirmation: None,
            official: None,
            hz: definition.tick_hz(),
            stalled: false,
            interrupted: false,
            horizon: u32::try_from(prediction_window(definition.tick_hz()))
                .expect("bounded horizon"),
        })
    }
    #[must_use]
    pub fn running(&self) -> bool {
        self.inner.current_state() == SessionState::Running
    }
    #[must_use]
    pub fn tick_hz(&self) -> u32 {
        self.hz
    }
    #[must_use]
    pub fn frame(&self) -> u32 {
        self.state.frame()
    }
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        self.state.snapshot()
    }
    #[must_use]
    pub fn confirmed_through(&self) -> Option<u32> {
        self.applied_confirmation
    }
    /// Complete state checked against the authority's digest, never a speculative result.
    #[must_use]
    pub fn official_snapshot(&self) -> Option<&Snapshot> {
        self.official.as_ref()
    }
    /// Only a server-verified terminal result ends local input capture.
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.official
            .as_ref()
            .is_some_and(|snapshot| snapshot.race.outcome.is_finished())
    }
    #[must_use]
    pub fn confirmed_snapshot(&self, frame: u32) -> Option<Snapshot> {
        if frame
            > self
                .applied_confirmation
                .map_or(0, |confirmed| confirmed.saturating_add(1))
        {
            return None;
        }
        self.state.saved_snapshot(frame)
    }
    #[must_use]
    pub fn rollbacks(&self) -> u32 {
        self.state.rollbacks
    }
    #[must_use]
    pub fn replayed_frames(&self) -> u64 {
        self.state.replayed_frames
    }
    pub(crate) fn verify(&mut self, frame: u32, digest: u64) -> Result<()> {
        if self
            .official
            .as_ref()
            .is_some_and(|snapshot| snapshot.frame >= frame)
        {
            return Ok(());
        }
        if let Some(snapshot) = self.confirmed_snapshot(frame) {
            if snapshot.digest() != digest {
                return Err(Error::Desync(i32::try_from(frame).unwrap_or(i32::MAX)));
            }
            self.official = Some(snapshot);
        }
        Ok(())
    }
    pub(crate) fn hint(&mut self, player: u8, sample: InputSample) {
        let floor = self
            .applied_confirmation
            .map_or(0, |frame| frame.saturating_add(1));
        if sample.frame >= floor && sample.frame <= self.frame().saturating_add(self.horizon) {
            self.history.propose(usize::from(player), sample);
        }
    }
    pub(crate) fn poll(&mut self) -> Result<()> {
        let was_running = self.running();
        self.inner.poll_remote_clients();
        for event in self.inner.events() {
            match event {
                GgrsEvent::Disconnected { addr } => return Err(Error::Disconnected(addr)),
                GgrsEvent::DesyncDetected { frame, .. } => return Err(Error::Desync(frame)),
                GgrsEvent::NetworkInterrupted { .. } => {
                    self.interrupted = true;
                    tracing::warn!("authority connection interrupted");
                }
                GgrsEvent::NetworkResumed { .. } => {
                    self.interrupted = false;
                    tracing::info!("authority connection resumed");
                }
                _ => {}
            }
        }
        if !was_running && self.running() {
            tracing::info!(
                player = self.local,
                "authoritative input stream synchronized"
            );
        }
        Ok(())
    }
    /// Capture once per waiting tick. Hardware sampling never occurs during replay.
    pub(crate) fn propose(&mut self, input: Input, live_frame: u32) -> Option<InputSample> {
        if !self.running()
            || (self.is_finished() && input.restart().is_none())
            || self.pending.is_some()
            || self.frame() < live_frame
        {
            return None;
        }
        let sample = InputSample {
            frame: self.frame(),
            input,
        };
        self.history.propose(self.local, sample);
        self.pending = Some(sample);
        Some(sample)
    }
    pub(crate) fn advance(&mut self) -> Result<bool> {
        if !self.running() {
            return Ok(false);
        }
        let before = self.frame();
        let requests = match self.inner.advance_frame() {
            Ok(requests) => requests,
            Err(GgrsError::PredictionThreshold | GgrsError::NotSynchronized) => {
                self.stalled = true;
                return Ok(false);
            }
            Err(error) => return Err(error.into()),
        };
        self.stalled = false;
        // An unresolved marker must never enter the immutable input timeline.
        if requests.iter().any(|request| matches!(request,
            GgrsRequest::AdvanceFrame { inputs } if inputs.iter().any(|(input, status)| *status == InputStatus::Confirmed && !input.canonical))) {
            return Err(crate::protocol::ProtocolError::Malformed.into());
        }
        let history = &mut self.history;
        self.state
            .apply_resolved(requests, |frame, player, input, status| {
                if status == InputStatus::Confirmed {
                    history.confirm(
                        player,
                        InputSample {
                            frame,
                            input: input.controls,
                        },
                    );
                    input.controls
                } else {
                    history.resolve(frame, player)
                }
            })?;
        self.applied_confirmation = u32::try_from(self.inner.confirmed_frame())
            .ok()
            .filter(|_| self.frame() > 0)
            .map(|frame| frame.min(self.frame() - 1));
        let advanced = self.frame() > before;
        self.stalled = !advanced;
        if advanced {
            self.pending = None;
        }
        self.history
            .prune(self.frame().saturating_sub(self.horizon + 1));
        Ok(advanced)
    }
}
