//! Timed reversing overrides driving without changing the chosen goal.
use super::{Context, DriveGoal, config::Recovery, heading_error, input, ticks};
use crate::input::Input;
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct RecoveryMemory {
    pub stalled: u32,
    pub reversing: u32,
}
impl RecoveryMemory {
    pub fn observe(&mut self, ctx: &Context<'_>, config: &Recovery, goal: Option<DriveGoal>) {
        if goal.is_none() || !ctx.grounded() {
            self.stalled = 0;
            self.reversing = 0;
        } else if self.reversing > 0 {
            self.reversing -= 1;
            self.stalled = 0;
        } else {
            if ctx.physics.speed.abs() < 8.0 {
                self.stalled = self.stalled.saturating_add(1);
            } else {
                self.stalled = 0;
            }
            if self.stalled >= ticks(config.stalled_ms, ctx.hz) {
                self.reversing = ticks(config.reverse_ms, ctx.hz);
                self.stalled = 0;
            }
        }
    }
    pub fn control(&self, ctx: &Context<'_>, goal: Option<DriveGoal>) -> Option<Input> {
        let goal = goal?;
        if self.reversing == 0 {
            return None;
        }
        let error = -heading_error(ctx.body, [goal.target[0], goal.target[2]]);
        Some(input(
            Input::DOWN
                | if error > 5 {
                    Input::LEFT
                } else if error < -5 {
                    Input::RIGHT
                } else {
                    0
                },
        ))
    }
}
