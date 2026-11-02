//! A committed alignment/run-up sequence, reusable for ordinary ramp goals.
use super::{Context, DriveGoal, GoalKind, perception::Launch};
use crate::digest::Digest;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Approach {
    pub ramp: usize,
    origin: [i32; 3],
    entry: [i32; 3],
    exit: [i32; 3],
    lateral_clearance: [i32; 2],
    running: bool,
}
impl Approach {
    pub fn new(launch: Launch, origin: [f32; 3]) -> Self {
        Self {
            ramp: launch.ramp,
            origin: origin.map(|v| v as i32),
            entry: launch.entry.map(|v| v as i32),
            exit: launch.exit.map(|v| v as i32),
            lateral_clearance: [
                launch.lateral_clearance[0].ceil() as i32,
                launch.lateral_clearance[1].floor() as i32,
            ],
            running: false,
        }
    }
    /// Keep the physical corridor stable. Driving owns steering lookahead and
    /// slip compensation; a moving steering point is not a new route corner.
    pub fn goal(&self, kind: GoalKind, onward: Option<[i32; 3]>) -> DriveGoal {
        DriveGoal {
            approach: Some(if self.running {
                self.entry
            } else {
                self.origin
            }),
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
    /// Launch points are opportunities, not mandatory gates. Passing the exit
    /// ends this approach even when displacement prevented a takeoff.
    pub fn passed(&self, position: [f32; 3]) -> bool {
        let direction = [0, 2].map(|axis| f64::from(self.exit[axis]) - f64::from(self.entry[axis]));
        let offset = [0, 2].map(|axis| f64::from(position[axis]) - f64::from(self.exit[axis]));
        direction[0] * direction[0] + direction[1] * direction[1] > 0.0
            && direction[0] * offset[0] + direction[1] * offset[1] >= 0.0
    }
    pub fn advance(&mut self, ctx: &Context<'_>) -> bool {
        if self.running || self.passed(ctx.me.position) {
            return false;
        }
        let direction = [self.exit[0] - self.entry[0], self.exit[2] - self.entry[2]];
        let aligned =
            super::heading_error(ctx.me.pose, [self.exit[0], self.exit[2]]).unsigned_abs() < 35;
        let length = libm::sqrtf((direction[0] as f32).powi(2) + (direction[1] as f32).powi(2));
        let lateral = ((ctx.me.position[2] - self.entry[2] as f32) * direction[0] as f32
            - (ctx.me.position[0] - self.entry[0] as f32) * direction[1] as f32)
            / length.max(1.0);
        let entered = (ctx.me.position[0] - self.entry[0] as f32) * direction[0] as f32
            + (ctx.me.position[2] - self.entry[2] as f32) * direction[1] as f32
            >= 0.0;
        // Alignment means entering the usable launch lane, not touching a
        // point-sized marker. Already aligned drivers can keep accelerating.
        if (entered || aligned)
            && lateral >= self.lateral_clearance[0] as f32
            && lateral <= self.lateral_clearance[1] as f32
            && ctx
                .geometry()
                .wall_clearance(ctx.me.position, self.exit.map(|v| v as f32), ctx.me.radius)
                .is_none()
        {
            self.running = true;
            return true;
        }
        false
    }
    pub fn digest(&self, d: &mut Digest) {
        d.u64(self.ramp as u64);
        for point in [self.origin, self.entry, self.exit] {
            for coordinate in point {
                d.i32(coordinate);
            }
        }
        for bound in self.lateral_clearance {
            d.i32(bound);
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
            ramp: 0,
            origin: [0, 0, 1000],
            entry: [0, 0, 0],
            exit: [0, 1000, -5000],
            lateral_clearance: [-900, 900],
            running: false,
        };
        for kind in [GoalKind::Repair(0), GoalKind::Power(0)] {
            let align = approach.goal(kind, Some([0, 2000, -9000]));
            assert_eq!(align.target, approach.entry);
            assert_eq!(align.next, Some(approach.exit));
            assert_eq!(align.approach, Some(approach.origin));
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
