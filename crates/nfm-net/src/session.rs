//! GGRS session lifecycle and local simulation request handling.
use crate::{Error, Result, transport::Socket};
use ggrs::{
    DesyncDetection, GgrsError, GgrsEvent, P2PSession, PlayerType, SessionBuilder, SessionState,
};
use nfm_sim::{
    definition::RaceDefinition,
    input::Input,
    race::{Simulation, Snapshot},
    rollback::{RaceConfig, RollbackState, prediction_window},
};
use std::time::Duration;
pub struct Session {
    inner: P2PSession<RaceConfig>,
    state: RollbackState,
    local: usize,
    pending: Option<Input>,
    applied_confirmation: Option<u32>,
}
impl Session {
    pub(crate) fn new(definition: &RaceDefinition, local: u8, socket: Socket) -> Result<Self> {
        let mut builder = SessionBuilder::<RaceConfig>::new()
            .with_num_players(definition.players().get())?
            .with_fps(usize::try_from(definition.tick_hz()).expect("bounded rate"))?
            .with_max_prediction_window(prediction_window(definition.tick_hz()))
            .with_disconnect_timeout(Duration::from_secs(30))
            .with_desync_detection_mode(DesyncDetection::On {
                interval: definition.tick_hz(),
            });
        for id in 0..definition.players().get() {
            let kind = if id == usize::from(local) {
                PlayerType::Local
            } else {
                PlayerType::Remote(u8::try_from(id).map_err(|_| Error::InvalidPeerSlot)?)
            };
            builder = builder.add_player(kind, id)?;
        }
        Ok(Self {
            inner: builder.start_p2p_session(socket)?,
            state: RollbackState::new(Simulation::from_definition(definition)),
            local: usize::from(local),
            pending: None,
            applied_confirmation: None,
        })
    }
    #[must_use]
    pub fn running(&self) -> bool {
        self.inner.current_state() == SessionState::Running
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
    /// A GGRS-saved boundary whose corrections have actually been applied locally.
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
    pub(crate) fn poll(&mut self) -> Result<()> {
        let was_running = self.running();
        self.inner.poll_remote_clients();
        if !was_running && self.running() {
            tracing::info!(player = self.local, "GGRS peers synchronized");
        }
        self.events()
    }
    fn events(&mut self) -> Result<()> {
        for event in self.inner.events() {
            match event {
                GgrsEvent::Disconnected { addr } => return Err(Error::Disconnected(addr)),
                GgrsEvent::DesyncDetected { frame, .. } => return Err(Error::Desync(frame)),
                GgrsEvent::NetworkInterrupted { addr, .. } => {
                    tracing::warn!(peer = addr, "peer connection interrupted");
                }
                GgrsEvent::NetworkResumed { addr } => {
                    tracing::info!(peer = addr, "peer connection resumed");
                }
                _ => {}
            }
        }
        Ok(())
    }
    pub(crate) fn advance(&mut self, input: Input) -> Result<bool> {
        if !self.running() {
            return Ok(false);
        }
        let before = self.frame();
        let rollbacks_before = self.state.rollbacks;
        let input = *self.pending.get_or_insert(input);
        self.inner.add_local_input(self.local, input)?;
        let requests = match self.inner.advance_frame() {
            Ok(requests) => requests,
            Err(GgrsError::PredictionThreshold | GgrsError::NotSynchronized) => return Ok(false),
            Err(error) => return Err(error.into()),
        };
        self.events()?;
        self.state.apply(requests)?;
        if self.state.rollbacks != rollbacks_before {
            tracing::debug!(
                player = self.local,
                frame = self.frame(),
                rollbacks = self.state.rollbacks,
                replayed_frames = self.state.replayed_frames,
                "GGRS reconciled prediction"
            );
        }
        self.applied_confirmation = u32::try_from(self.inner.confirmed_frame())
            .ok()
            .map(|frame| frame.min(self.frame().saturating_sub(1)));
        let advanced = self.frame() > before;
        if advanced {
            self.pending = None;
        }
        Ok(advanced)
    }
}
