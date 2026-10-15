//! Bounded prediction history. Authority finalizes complete input frames atomically.
use crate::{
    input::Input,
    race::{Simulation, Snapshot},
};
use std::collections::{BTreeMap, VecDeque};

pub const HISTORY_SECONDS: u32 = 8;
/// Default-rate capacity; sessions scale their capacity to retain eight seconds.
pub const HISTORY_FRAMES: usize = 240;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RollbackError {
    #[error("prediction history is full; wait for missing inputs")]
    HistoryExhausted,
    #[error("confirmed input predates retained history")]
    AuthorityTooOld,
    #[error("confirmed input exceeds the allowed future window")]
    AuthorityTooFarAhead,
    #[error("received conflicting immutable inputs")]
    ConflictingAuthority,
    #[error("input frame does not match the race roster")]
    InvalidRoster,
    #[error("peer slot is outside the race roster")]
    InvalidPeer,
}
#[derive(Clone)]
struct History {
    before: Snapshot,
    inputs: Vec<Input>,
}

pub struct Session {
    cooperative: bool,
    history_limit: usize,
    simulation: Simulation,
    history: VecDeque<History>,
    authority: BTreeMap<u32, Vec<Input>>,
    local: BTreeMap<u32, Input>,
    observed: Vec<BTreeMap<u32, Input>>,
    local_player: usize,
    confirmed_through: Option<u32>,
    last_confirmed: Vec<Input>,
    pub rollbacks: u32,
    pub replayed_frames: u64,
}
impl Session {
    /// # Panics
    /// Panics if `local_player` is outside the fixed roster.
    #[must_use]
    pub fn new(simulation: Simulation, local_player: usize) -> Self {
        let count = simulation.player_count();
        assert!(local_player < count);
        Self {
            cooperative: false,
            history_limit: usize::try_from(simulation.tick_hz() * HISTORY_SECONDS)
                .expect("bounded tick rate"),
            simulation,
            history: VecDeque::new(),
            authority: BTreeMap::new(),
            local: BTreeMap::new(),
            observed: vec![BTreeMap::new(); count],
            local_player,
            confirmed_through: None,
            last_confirmed: vec![Input::NEUTRAL; count],
            rollbacks: 0,
            replayed_frames: 0,
        }
    }
    /// Each cooperative peer owns its immutable inputs. Complete frames confirm
    /// locally, with no server arbitration or clock deadline.
    /// # Panics
    /// Panics if the local slot is outside the roster.
    #[must_use]
    pub fn cooperative(simulation: Simulation, local_player: usize) -> Self {
        let mut session = Self::new(simulation, local_player);
        session.cooperative = true;
        session
    }
    fn confirm_complete(&mut self) -> Result<(), RollbackError> {
        if !self.cooperative {
            return Ok(());
        }
        let mut frame = self.confirmed_through.map_or(0, |n| n + 1);
        while frame < self.frame() {
            let Some(&local) = self.local.get(&frame) else {
                break;
            };
            let mut inputs = Vec::with_capacity(self.observed.len());
            for (player, observed) in self.observed.iter().enumerate() {
                if player == self.local_player {
                    inputs.push(local);
                } else if let Some(&input) = observed.get(&frame) {
                    inputs.push(input);
                } else {
                    return Ok(());
                }
            }
            self.confirm(frame, inputs)?;
            frame += 1;
        }
        Ok(())
    }
    #[must_use]
    pub fn history_limit(&self) -> usize {
        self.history_limit
    }
    #[must_use]
    pub fn frame(&self) -> u32 {
        self.simulation.frame()
    }
    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        self.simulation.snapshot()
    }
    #[must_use]
    pub fn confirmed_through(&self) -> Option<u32> {
        self.confirmed_through
    }

    /// The caller must stop predicting if authority falls outside the replay window.
    /// # Errors
    /// Returns `HistoryExhausted` if unconfirmed inputs fill the replay window.
    pub fn advance(&mut self, input: Input) -> Result<(), RollbackError> {
        if self.history.len() >= self.history_limit {
            return Err(RollbackError::HistoryExhausted);
        }
        self.local.insert(self.frame(), input);
        self.step_prediction();
        self.prune_confirmed();
        self.confirm_complete()?;
        Ok(())
    }
    fn predicted_inputs(&self, frame: u32) -> Vec<Input> {
        if let Some(inputs) = self.authority.get(&frame) {
            return inputs.clone();
        }
        let previous = self.authority.range(..frame).next_back();
        let base_frame = previous.map(|(&n, _)| n).or(self.confirmed_through);
        let mut predicted =
            previous.map_or_else(|| self.last_confirmed.clone(), |(_, v)| v.clone());
        for (player, observed) in self.observed.iter().enumerate() {
            if let Some((&hint_frame, &input)) = observed.range(..=frame).next_back()
                && base_frame.is_none_or(|base| hint_frame > base)
            {
                predicted[player] = input;
            }
        }
        predicted[self.local_player] = self.local.get(&frame).copied().unwrap_or(Input::NEUTRAL);
        predicted
    }
    fn step_prediction(&mut self) {
        let inputs = self.predicted_inputs(self.frame());
        self.history.push_back(History {
            before: self.snapshot(),
            inputs: inputs.clone(),
        });
        self.simulation.step(inputs);
    }

    /// Accept one server-finalized frame. Reordering and duplicate UDP packets are safe.
    /// A different value for already received authority is a protocol error.
    /// # Errors
    /// Rejects conflicting, too old, or excessively far ahead authority.
    pub fn confirm(
        &mut self,
        frame: u32,
        inputs: impl Into<Vec<Input>>,
    ) -> Result<(), RollbackError> {
        let inputs = inputs.into();
        if inputs.len() != self.simulation.player_count() {
            return Err(RollbackError::InvalidRoster);
        }
        if let Some(old) = self.authority.get(&frame) {
            if *old != inputs {
                return Err(RollbackError::ConflictingAuthority);
            }
            return Ok(());
        }
        if self.confirmed_through.is_some_and(|n| frame <= n) {
            // Pruned finalized frames cannot change the simulation.
            return Ok(());
        }
        if u64::from(frame) > u64::from(self.frame()) + self.history_limit as u64 {
            return Err(RollbackError::AuthorityTooFarAhead);
        }
        if frame < self.frame() && !self.history.iter().any(|h| h.before.frame == frame) {
            return Err(RollbackError::AuthorityTooOld);
        }
        self.authority.insert(frame, inputs);
        self.reconcile_predictions();
        self.prune_confirmed();
        Ok(())
    }
    /// Cache a remote peer's proposed input without finalizing it. Server authority
    /// always wins; arrival order and routing cannot change a finalized frame.
    /// # Errors
    /// Rejects a local/unknown peer or observations outside the replay window.
    pub fn observe_remote(
        &mut self,
        player: usize,
        frame: u32,
        input: Input,
    ) -> Result<(), RollbackError> {
        if player >= self.observed.len() || player == self.local_player {
            return Err(RollbackError::InvalidPeer);
        }
        if self.confirmed_through.is_some_and(|n| frame <= n) || self.authority.contains_key(&frame)
        {
            return Ok(());
        }
        if u64::from(frame) > u64::from(self.frame()) + self.history_limit as u64 {
            return Err(RollbackError::AuthorityTooFarAhead);
        }
        if self.observed[player].contains_key(&frame) {
            return Ok(());
        }
        self.observed[player].insert(frame, input);
        self.reconcile_predictions();
        self.confirm_complete()?;
        Ok(())
    }
    fn reconcile_predictions(&mut self) {
        let mismatch = self
            .history
            .iter()
            .position(|h| h.inputs != self.predicted_inputs(h.before.frame));
        if let Some(index) = mismatch {
            let target = self.frame();
            let before = self.history[index].before.clone();
            self.simulation.restore(&before);
            self.history.truncate(index);
            while self.frame() < target {
                self.step_prediction();
                self.replayed_frames += 1;
            }
            self.rollbacks += 1;
        }
    }
    fn prune_confirmed(&mut self) {
        let mut next = self.confirmed_through.map_or(0, |n| n + 1);
        while next < self.frame() {
            if let Some(inputs) = self.authority.get(&next) {
                self.confirmed_through = Some(next);
                self.last_confirmed.clone_from(inputs);
                next += 1;
            } else {
                break;
            }
        }
        if let Some(through) = self.confirmed_through {
            while self
                .history
                .front()
                .is_some_and(|h| h.before.frame <= through)
            {
                self.history.pop_front();
            }
            self.local.retain(|&n, _| n > through);
            for observed in &mut self.observed {
                observed.retain(|&n, _| n > through);
            }
            // Keep the latest authority for duplicate conflict detection and prediction.
            self.authority.retain(|&n, _| n >= through);
        }
    }
}
