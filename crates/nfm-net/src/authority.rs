//! Canonical GGRS publisher and finalized simulation; proposals live elsewhere.
use crate::config::prediction_window;
use crate::{Result, transport::Socket};
use ggrs::{
    Config, GgrsEvent, P2PSession, PlayerType, PredictDefault, SessionBuilder, SessionState,
};
use nfm_sim::{
    definition::RaceDefinition,
    input::Input,
    race::{Simulation, Snapshot},
    rollback::RollbackState,
};
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct CanonicalInput {
    pub canonical: bool,
    pub controls: Input,
}
pub(crate) struct AuthorityConfig;
impl Config for AuthorityConfig {
    type Input = CanonicalInput;
    type InputPredictor = PredictDefault;
    type State = Snapshot;
    type Address = u8;
}
pub(crate) fn builder(definition: &RaceDefinition) -> Result<SessionBuilder<AuthorityConfig>> {
    Ok(SessionBuilder::new()
        .with_num_players(definition.humans().get())?
        .with_fps(usize::try_from(definition.tick_hz()).expect("bounded tick rate"))?
        .with_max_prediction_window(prediction_window(definition.tick_hz()))
        .with_disconnect_timeout(Duration::from_secs(30)))
}
pub(crate) struct Authority {
    session: P2PSession<AuthorityConfig>,
    state: RollbackState,
    published: Snapshot,
}
impl Authority {
    pub fn new(definition: &RaceDefinition, socket: Socket) -> Result<Self> {
        let mut builder = builder(definition)?;
        let humans = definition.humans().get();
        for id in 0..humans {
            builder = builder.add_player(PlayerType::Local, id)?;
        }
        for id in 0..humans {
            builder = builder.add_player(
                PlayerType::Spectator(u8::try_from(id).expect("bounded roster")),
                humans + id,
            )?;
        }
        let simulation = Simulation::from_definition(definition);
        let published = simulation.snapshot();
        Ok(Self {
            session: builder.start_p2p_session(socket)?,
            state: RollbackState::new(simulation),
            published,
        })
    }
    pub fn poll(&mut self) {
        self.session.poll_remote_clients();
        for event in self.session.events() {
            if let GgrsEvent::Disconnected { addr } = event {
                tracing::warn!(
                    player = addr,
                    "authority receiver disconnected; substituting missing controls"
                );
            }
        }
    }
    pub fn running(&self) -> bool {
        self.session.current_state() == SessionState::Running
    }
    pub fn snapshot(&self) -> Snapshot {
        self.state.snapshot()
    }
    pub fn is_finished(&self) -> bool {
        self.state.is_finished()
    }
    pub fn checkpoint(&self) -> (u32, u64) {
        (self.published.frame, self.published.digest())
    }
    pub fn publish(&mut self, inputs: &[Input]) -> Result<()> {
        self.published = self.state.snapshot();
        for (player, &controls) in inputs.iter().enumerate() {
            self.session.add_local_input(
                player,
                CanonicalInput {
                    canonical: true,
                    controls,
                },
            )?;
        }
        self.state
            .apply_resolved(self.session.advance_frame()?, |_, _, input, _| {
                input.controls
            })?;
        Ok(())
    }
}
