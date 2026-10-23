//! Tick-indexed proposals and immutable decisions. No sockets or simulation clocks.
use crate::protocol::{InputReceipt, InputSample};
use nfm_sim::input::Input;
use std::collections::{BTreeMap, VecDeque};

/// Delivery acknowledgements do not confirm physics. Recent accepted samples
/// remain redundant peer hints until canonical history supersedes them.
#[derive(Default)]
pub(crate) struct ProposalOutbox {
    pending: BTreeMap<u32, Input>,
    recent: VecDeque<InputSample>,
    rejected: u64,
}
impl ProposalOutbox {
    pub fn push(&mut self, sample: InputSample) {
        self.pending.insert(sample.frame, sample.input);
        self.recent.push_back(sample);
        if self.recent.len() > 8 {
            self.recent.pop_front();
        }
    }
    pub fn receipt(&mut self, frame: u32, receipt: InputReceipt) {
        if receipt == InputReceipt::TooEarly {
            return;
        }
        let pending = self.pending.remove(&frame).is_some();
        if matches!(receipt, InputReceipt::Closed | InputReceipt::Conflict) {
            self.recent.retain(|sample| sample.frame != frame);
            if pending {
                self.rejected += 1;
            }
        }
    }
    pub fn prune(&mut self, confirmed: u32) {
        self.pending.retain(|&frame, _| frame > confirmed);
        self.recent.retain(|sample| sample.frame > confirmed);
    }
    pub fn samples(&self) -> Vec<InputSample> {
        let mut samples = self.pending.clone();
        for sample in &self.recent {
            samples.entry(sample.frame).or_insert(sample.input);
        }
        samples
            .into_iter()
            .map(|(frame, input)| InputSample { frame, input })
            .collect()
    }
    pub fn pending(&self) -> usize {
        self.pending.len()
    }
    pub fn rejected(&self) -> u64 {
        self.rejected
    }
    pub fn finish(&mut self) {
        self.pending.clear();
        self.recent.clear();
    }
    pub fn has_restart(&self) -> bool {
        self.pending.values().any(|input| input.restart().is_some())
            || self
                .recent
                .iter()
                .any(|sample| sample.input.restart().is_some())
    }
}

/// Prediction policy shared by server substitutions and client guesses.
fn predict(previous: Option<(u32, Input)>, frame: u32, hz: u32) -> Input {
    previous
        .filter(|(tick, _)| frame.saturating_sub(*tick) <= hz.div_ceil(2))
        .map_or(Input::NEUTRAL, |(_, input)| input.without_restart())
}

pub(crate) struct InputHistory {
    players: Vec<BTreeMap<u32, Input>>,
    hz: u32,
}
impl InputHistory {
    pub fn new(players: usize, hz: u32) -> Self {
        Self {
            players: vec![BTreeMap::new(); players],
            hz,
        }
    }
    pub fn propose(&mut self, player: usize, sample: InputSample) {
        if let Some(history) = self.players.get_mut(player) {
            history.entry(sample.frame).or_insert(sample.input);
        }
    }
    pub fn confirm(&mut self, player: usize, sample: InputSample) {
        self.players[player].insert(sample.frame, sample.input);
    }
    pub fn resolve(&self, frame: u32, player: usize) -> Input {
        let previous = self.players[player]
            .range(..=frame)
            .next_back()
            .map(|(&tick, &input)| (tick, input));
        predict(previous, frame, self.hz)
    }
    pub fn prune(&mut self, before: u32) {
        for history in &mut self.players {
            // Retain one preceding sample as the predictor's anchor.
            let anchor = history
                .range(..before)
                .next_back()
                .map(|(&tick, &input)| (tick, input));
            *history = history.split_off(&before);
            if let Some((tick, input)) = anchor {
                history.insert(tick, input);
            }
        }
    }
}

pub(crate) struct InputTimeline {
    closed: bool,
    next: u32,
    hz: u32,
    horizon: u32,
    pending: Vec<BTreeMap<u32, Input>>,
    previous: Vec<Option<(u32, Input)>>,
    accepted: Vec<BTreeMap<u32, Input>>,
}
impl InputTimeline {
    pub fn new(players: usize, hz: u32, horizon: u32) -> Self {
        Self {
            closed: false,
            next: 0,
            hz,
            horizon,
            pending: vec![BTreeMap::new(); players],
            previous: vec![None; players],
            accepted: vec![BTreeMap::new(); players],
        }
    }
    pub fn next_frame(&self) -> u32 {
        self.next
    }
    pub fn close(&mut self) {
        self.closed = true;
    }
    pub fn reopen(&mut self) {
        self.closed = false;
    }
    pub fn offer(
        &mut self,
        player: usize,
        sample: InputSample,
        closed_before: u32,
    ) -> InputReceipt {
        if self.accepted[player].get(&sample.frame) == Some(&sample.input) {
            return InputReceipt::Accepted;
        }
        if let Some(previous) = self.pending[player].get(&sample.frame) {
            return if *previous == sample.input {
                InputReceipt::Accepted
            } else {
                InputReceipt::Conflict
            };
        }
        if (self.closed && sample.input.restart().is_none())
            || sample.frame < self.next.max(closed_before)
        {
            return InputReceipt::Closed;
        }
        if sample.frame > self.next.saturating_add(self.horizon) {
            return InputReceipt::TooEarly;
        }
        self.pending[player].insert(sample.frame, sample.input);
        InputReceipt::Accepted
    }
    pub fn finalize(&mut self) -> Vec<Input> {
        let frame = self.next;
        let inputs = self
            .pending
            .iter_mut()
            .enumerate()
            .map(|(player, pending)| {
                if let Some(input) = pending.remove(&frame) {
                    self.previous[player] = Some((frame, input));
                    self.accepted[player].insert(frame, input);
                    input
                } else {
                    predict(self.previous[player], frame, self.hz)
                }
            })
            .collect();
        self.next += 1;
        let before = self.next.saturating_sub(self.horizon + 1);
        for accepted in &mut self.accepted {
            *accepted = accepted.split_off(&before);
        }
        inputs
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(frame: u32, bits: u8) -> InputSample {
        InputSample {
            frame,
            input: Input::from_bits(bits).unwrap(),
        }
    }
    #[test]
    fn receipts_do_not_replace_confirmation_and_closed_samples_stop_retrying() {
        let mut outbox = ProposalOutbox::default();
        outbox.push(sample(0, 1));
        outbox.push(sample(1, 2));
        outbox.receipt(0, InputReceipt::Accepted);
        assert_eq!(outbox.samples().len(), 2);
        outbox.receipt(1, InputReceipt::Closed);
        outbox.receipt(1, InputReceipt::Closed);
        assert_eq!(outbox.rejected(), 1);
        assert_eq!(outbox.samples(), vec![sample(0, 1)]);
        outbox.prune(0);
        assert_eq!(outbox.samples(), []);
    }
    #[test]
    fn deadlines_duplicates_and_conflicts_preserve_immutable_decisions() {
        let mut timeline = InputTimeline::new(2, 30, 15);
        assert_eq!(timeline.offer(0, sample(0, 1), 0), InputReceipt::Accepted);
        assert_eq!(timeline.offer(0, sample(0, 1), 1), InputReceipt::Accepted);
        assert_eq!(timeline.offer(0, sample(0, 2), 1), InputReceipt::Conflict);
        assert_eq!(timeline.offer(1, sample(0, 2), 1), InputReceipt::Closed);
        assert_eq!(
            timeline.finalize(),
            vec![sample(0, 1).input, Input::NEUTRAL]
        );
        assert_eq!(timeline.offer(0, sample(0, 1), 1), InputReceipt::Accepted);
        assert_eq!(timeline.offer(1, sample(0, 2), 1), InputReceipt::Closed);
        assert_eq!(timeline.offer(0, sample(17, 1), 1), InputReceipt::TooEarly);
    }
    #[test]
    fn closed_races_reject_new_controls_without_revoking_accepted_receipts() {
        let mut timeline = InputTimeline::new(1, 30, 15);
        timeline.offer(0, sample(0, 1), 0);
        timeline.close();
        assert_eq!(timeline.offer(0, sample(0, 1), 0), InputReceipt::Accepted);
        assert_eq!(timeline.offer(0, sample(1, 1), 0), InputReceipt::Closed);
        assert_eq!(timeline.finalize(), vec![sample(0, 1).input]);
    }
    #[test]
    fn missing_controls_hold_briefly_then_become_neutral() {
        let mut timeline = InputTimeline::new(1, 30, 15);
        timeline.offer(0, sample(0, 1), 0);
        for _ in 0..=15 {
            assert_eq!(timeline.finalize(), vec![sample(0, 1).input]);
        }
        assert_eq!(timeline.finalize(), vec![Input::NEUTRAL]);
    }
    #[test]
    fn replay_uses_tick_history_and_canonical_controls_override_hints() {
        let mut history = InputHistory::new(1, 30);
        history.propose(0, sample(5, 1));
        history.propose(0, sample(10, 2));
        assert_eq!(history.resolve(3, 0), Input::NEUTRAL);
        assert_eq!(history.resolve(6, 0), sample(5, 1).input);
        history.confirm(0, sample(5, 0));
        history.prune(7);
        assert_eq!(history.resolve(6, 0), Input::NEUTRAL);
        assert_eq!(history.resolve(10, 0), sample(10, 2).input);
    }
}
