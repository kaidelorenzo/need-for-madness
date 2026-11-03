//! GGRS request adapter. Callers may resolve controls from tick-indexed history.
use crate::{
    input::Input,
    race::{Simulation, Snapshot},
};
use ggrs::{
    Config, GameStateCell, GgrsRequest, InputPredictor, InputStatus, SessionBuilder,
    SyncTestSession,
};
use std::collections::BTreeMap;

pub struct RaceConfig;
/// Hold driving controls; never synthesize a restart command for a peer.
pub struct DrivingPrediction;
impl InputPredictor<Input> for DrivingPrediction {
    fn predict(previous: Input) -> Input {
        previous.without_restart()
    }
}
impl Config for RaceConfig {
    type Input = Input;
    type InputPredictor = DrivingPrediction;
    type State = Snapshot;
    type Address = u8;
}
#[derive(Debug, thiserror::Error)]
pub enum RollbackError {
    #[error(transparent)]
    Ggrs(#[from] ggrs::GgrsError),
    #[error("rollback input or snapshot does not match the fixed roster")]
    InvalidRoster,
    #[error("GGRS requested an incompatible snapshot frame")]
    InvalidState,
}
/// The current simulation and references to GGRS-owned save cells for inspection.
/// There is no second input queue, predictor, or replay algorithm here.
pub struct RollbackState {
    simulation: Simulation,
    saved: BTreeMap<u32, GameStateCell<Snapshot>>,
    pub rollbacks: u32,
    pub replayed_frames: u64,
}
impl RollbackState {
    #[must_use]
    pub fn new(simulation: Simulation) -> Self {
        Self {
            simulation,
            saved: BTreeMap::new(),
            rollbacks: 0,
            replayed_frames: 0,
        }
    }
    /// Read-only simulation access for forecasting and diagnostics. State changes
    /// still go through ordered rollback requests.
    #[must_use]
    pub fn simulation(&self) -> &Simulation {
        &self.simulation
    }
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        self.simulation.snapshot()
    }
    #[must_use]
    pub fn frame(&self) -> u32 {
        self.simulation.frame()
    }
    #[must_use]
    pub fn is_finished(&self) -> bool {
        self.simulation.is_finished()
    }
    #[must_use]
    pub fn saved_snapshot(&self, frame: u32) -> Option<Snapshot> {
        self.saved
            .get(&frame)
            .and_then(GameStateCell::load)
            .filter(|state| state.frame == frame)
    }
    /// Fulfil GGRS requests in their original order using complete local snapshots.
    /// # Errors
    /// Rejects incompatible frames and rosters. Disconnected slots use neutral controls.
    pub fn apply(&mut self, requests: Vec<GgrsRequest<RaceConfig>>) -> Result<(), RollbackError> {
        self.apply_resolved(requests, |_, _, input, _| input)
    }
    /// Fulfil requests while the caller resolves controls for each restored tick.
    /// The resolver must use tick-indexed history, never current hardware state.
    /// # Errors
    /// Rejects incompatible frames and rosters. Disconnected slots use neutral controls.
    pub fn apply_resolved<C: Config<State = Snapshot>>(
        &mut self,
        requests: Vec<GgrsRequest<C>>,
        mut resolve: impl FnMut(u32, usize, C::Input, InputStatus) -> Input,
    ) -> Result<(), RollbackError> {
        let mut frontier = self.frame();
        for request in requests {
            match request {
                GgrsRequest::SaveGameState { cell, frame } => {
                    let frame = u32::try_from(frame).map_err(|_| RollbackError::InvalidState)?;
                    let snapshot = self.snapshot();
                    if snapshot.frame != frame {
                        return Err(RollbackError::InvalidState);
                    }
                    let digest = u128::from(snapshot.digest());
                    cell.save(
                        i32::try_from(frame).map_err(|_| RollbackError::InvalidState)?,
                        Some(snapshot),
                        Some(digest),
                    );
                    self.saved.insert(frame, cell);
                    self.saved.retain(|&saved, cell| {
                        cell.data().is_some_and(|state| state.frame == saved)
                    });
                }
                GgrsRequest::LoadGameState { cell, frame } => {
                    let snapshot = cell.load().ok_or(RollbackError::InvalidState)?;
                    if i64::from(snapshot.frame) != i64::from(frame) {
                        return Err(RollbackError::InvalidState);
                    }
                    if !self.simulation.compatible_snapshot(&snapshot) {
                        return Err(RollbackError::InvalidRoster);
                    }
                    self.simulation.restore(&snapshot);
                    self.rollbacks += 1;
                }
                GgrsRequest::AdvanceFrame { inputs } => {
                    if inputs.len() != self.simulation.human_count() {
                        return Err(RollbackError::InvalidRoster);
                    }
                    if self.frame() < frontier {
                        self.replayed_frames += 1;
                    }
                    let round = self.simulation.restart_round();
                    self.simulation.step(
                        inputs
                            .into_iter()
                            .enumerate()
                            .map(|(player, (input, status))| {
                                if status == InputStatus::Disconnected {
                                    // The car keeps its slot and coasts. Disconnected
                                    // humans abstain from unanimous restart votes.
                                    Input::NEUTRAL.with_restart(round)
                                } else {
                                    resolve(self.frame(), player, input, status)
                                }
                            })
                            .collect::<Vec<_>>(),
                    );
                    frontier = frontier.max(self.frame());
                }
            }
        }
        Ok(())
    }
}
/// Renderer-free simulation replay testing through GGRS's checksum-checking session.
pub struct SyncTest {
    pub state: RollbackState,
    session: SyncTestSession<RaceConfig>,
    players: usize,
}
impl SyncTest {
    /// # Errors
    /// Returns an invalid GGRS configuration.
    pub fn new(simulation: Simulation) -> Result<Self, RollbackError> {
        let players = simulation.human_count();
        let session = SessionBuilder::<RaceConfig>::new()
            .with_num_players(players)?
            .with_fps(
                usize::try_from(simulation.tick_hz()).map_err(|_| RollbackError::InvalidState)?,
            )?
            .with_check_distance(4)
            .start_synctest_session()?;
        Ok(Self {
            state: RollbackState::new(simulation),
            session,
            players,
        })
    }
    /// # Errors
    /// Rejects invalid inputs or any checksum mismatch after GGRS resimulation.
    pub fn step(&mut self, inputs: impl AsRef<[Input]>) -> Result<(), RollbackError> {
        let inputs = inputs.as_ref();
        if inputs.len() != self.players {
            return Err(RollbackError::InvalidRoster);
        }
        for (player, &input) in inputs.iter().enumerate() {
            self.session.add_local_input(player, input)?;
        }
        self.state.apply(self.session.advance_frame()?)
    }
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        self.state.snapshot()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incompatible_requests_cannot_replace_the_simulation() {
        let mut state = RollbackState::new(Simulation::default());
        let before = state.snapshot();
        assert!(matches!(
            state.apply(vec![GgrsRequest::AdvanceFrame {
                inputs: vec![(Input::NEUTRAL, InputStatus::Confirmed)]
            }]),
            Err(RollbackError::InvalidRoster)
        ));
        let mut invalid = before.clone();
        invalid.cars.pop();
        let cell = GameStateCell::default();
        cell.save(0, Some(invalid), None);
        assert!(matches!(
            state.apply(vec![GgrsRequest::LoadGameState { cell, frame: 0 }]),
            Err(RollbackError::InvalidRoster)
        ));
        assert_eq!(state.snapshot(), before);
    }
    #[test]
    fn disconnected_slots_ignore_stale_controls_and_keep_simulating() {
        let mut state = RollbackState::new(Simulation::default());
        let mut expected = Simulation::default();
        let input = Input::NEUTRAL.with_restart(expected.restart_round());
        expected.step([Input::NEUTRAL, input]);
        state
            .apply(vec![GgrsRequest::AdvanceFrame {
                inputs: vec![
                    (Input::NEUTRAL, InputStatus::Confirmed),
                    (
                        Input::from_bits(Input::UP).unwrap(),
                        InputStatus::Disconnected,
                    ),
                ],
            }])
            .unwrap();
        assert_eq!(state.snapshot(), expected.snapshot());
        let round = state.snapshot().race.restart.round;
        state
            .apply(vec![GgrsRequest::AdvanceFrame {
                inputs: vec![
                    (Input::NEUTRAL.with_restart(round), InputStatus::Confirmed),
                    (Input::NEUTRAL, InputStatus::Disconnected),
                ],
            }])
            .unwrap();
        assert_eq!(state.snapshot().race.restart.round, round + 1);
    }
}
