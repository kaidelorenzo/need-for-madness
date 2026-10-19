//! Measure progress toward the goal, not wheel spin, before a bounded reverse escape.
use super::{Context, DriveGoal, config::Recovery, distance, heading_error, input, ticks};
use crate::{digest::Digest, input::Input};
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct RecoveryMemory {
    pub stalled: u32,
    pub reversing: u32,
    anchor: Option<[i32; 2]>,
    attempts: u32,
}
impl RecoveryMemory {
    pub fn observe(&mut self, ctx: &Context<'_>, config: &Recovery, goal: Option<DriveGoal>) {
        let position = [ctx.me.position[0] as i32, ctx.me.position[2] as i32];
        let Some(goal) = goal else {
            self.stalled = 0;
            self.reversing = 0;
            self.anchor = None;
            return;
        };
        if !ctx.grounded() {
            // A brief rough-road hop is not progress out of a trap. Preserve
            // measured ground-time stall history, but yield control in flight.
            self.reversing = 0;
            return;
        }
        if self.reversing > 0 {
            self.reversing -= 1;
            self.stalled = 0;
            self.anchor = Some(position);
        } else {
            let target = [goal.target[0] as f32, goal.target[2] as f32];
            let anchor = *self.anchor.get_or_insert(position);
            if distance(
                [anchor[0] as f32, ctx.me.position[1], anchor[1] as f32],
                target,
            ) - distance(ctx.me.position, target)
                >= f64::from(config.progress_distance)
            {
                self.anchor = Some(position);
                self.stalled = 0;
                self.attempts = 0;
            } else {
                self.stalled = self.stalled.saturating_add(1);
            }
            if self.stalled >= ticks(config.stalled_ms, ctx.hz) {
                self.reversing = ticks(config.reverse_ms, ctx.hz);
                self.stalled = 0;
                self.attempts = self.attempts.saturating_add(1);
            }
        }
    }
    pub fn control(&self, ctx: &Context<'_>, goal: Option<DriveGoal>) -> Option<Input> {
        let goal = goal?;
        if self.reversing == 0 {
            return None;
        }
        let error = -heading_error(ctx.me.pose, [goal.target[0], goal.target[2]])
            * if self.attempts.is_multiple_of(2) {
                -1
            } else {
                1
            };
        let steering = if error > 5 {
            Input::LEFT
        } else if error < -5 {
            Input::RIGHT
        } else if self.attempts.is_multiple_of(2) {
            Input::LEFT
        } else {
            Input::RIGHT
        };
        Some(input(Input::DOWN | steering))
    }
    pub fn digest(&self, d: &mut Digest) {
        d.u32(self.stalled);
        d.u32(self.reversing);
        d.flag(self.anchor.is_some());
        if let Some(position) = self.anchor {
            for axis in position {
                d.i32(axis);
            }
        }
        d.u32(self.attempts);
    }
}
