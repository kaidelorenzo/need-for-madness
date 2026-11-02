//! A committed alignment/run-up sequence, reusable for ordinary ramp goals.
use super::{Context, DriveGoal, GoalKind, perception::Launch};
use crate::digest::Digest;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Approach {
    pub tracker: usize,
    entry: [i32; 3],
    exit: [i32; 3],
    running: bool,
}
impl Approach {
    pub fn new(launch: Launch) -> Self {
        Self {
            tracker: launch.tracker,
            entry: launch.entry.map(|v| v as i32),
            exit: launch.exit.map(|v| v as i32),
            running: false,
        }
    }
    /// Keep the physical corridor stable. Driving owns steering lookahead and
    /// slip compensation; a moving steering point is not a new route corner.
    pub fn goal(&self, kind: GoalKind, onward: Option<[i32; 3]>) -> DriveGoal {
        DriveGoal {
            approach: self.running.then_some(self.entry),
            target: self.checkpoint(),
            next: if self.running {
                onward
            } else {
                Some(self.exit)
            },
            speed_limit: None,
            kind,
        }
    }
    pub fn checkpoint(&self) -> [i32; 3] {
        if self.running { self.exit } else { self.entry }
    }
    pub fn advance(&mut self, ctx: &Context<'_>) -> bool {
        if self.running {
            return false;
        }
        let direction = [self.exit[0] - self.entry[0], self.exit[2] - self.entry[2]];
        let along = (ctx.me.position[0] - self.entry[0] as f32) * direction[0] as f32
            + (ctx.me.position[2] - self.entry[2] as f32) * direction[1] as f32;
        let distance = super::distance(
            ctx.me.position,
            [self.entry[0] as f32, self.entry[2] as f32],
        );
        let aligned =
            super::heading_error(ctx.me.pose, [self.exit[0], self.exit[2]]).unsigned_abs() < 35;
        let cross = ((ctx.me.position[0] - self.entry[0] as f32) * direction[1] as f32
            - (ctx.me.position[2] - self.entry[2] as f32) * direction[0] as f32)
            .abs();
        let length = libm::sqrtf((direction[0] as f32).powi(2) + (direction[1] as f32).powi(2));
        if aligned
            && (distance <= f64::from(ctx.me.radius) * 2.0
                || (along > 0.0 && cross <= ctx.me.radius * 2.0 * length))
        {
            self.running = true;
            return true;
        }
        false
    }
    pub fn digest(&self, d: &mut Digest) {
        d.u64(self.tracker as u64);
        for point in [self.entry, self.exit] {
            for coordinate in point {
                d.i32(coordinate);
            }
        }
        d.flag(self.running);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn alignment_then_run_up_expose_fixed_corners_to_the_driver() {
        let mut approach = Approach {
            tracker: 0,
            entry: [0, 0, 0],
            exit: [0, 1000, -5000],
            running: false,
        };
        for kind in [GoalKind::Repair(0), GoalKind::Power(0)] {
            let align = approach.goal(kind, Some([0, 2000, -9000]));
            assert_eq!(align.target, approach.entry);
            assert_eq!(align.next, Some(approach.exit));
            assert_eq!(align.approach, None);
            assert_eq!(align.kind, kind);
            approach.running = true;
            let run = approach.goal(kind, Some([0, 2000, -9000]));
            assert_eq!(run.approach, Some(approach.entry));
            assert_eq!(run.target, approach.exit);
            assert_eq!(run.next, Some([0, 2000, -9000]));
            assert_eq!(run.kind, kind);
            approach.running = false;
        }
    }
}
