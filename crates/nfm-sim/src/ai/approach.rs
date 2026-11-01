//! A committed alignment/run-up sequence, reusable for ordinary ramp goals.
use super::{Context, perception::Launch};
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
    pub fn target(&self, ctx: &Context<'_>) -> [i32; 3] {
        if self.running {
            self.exit
        } else {
            let point = super::motion::segment_target(
                ctx.me,
                [self.entry[0], self.entry[2]],
                [self.exit[0], self.exit[2]],
            );
            [point[0], self.entry[1], point[1]]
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
