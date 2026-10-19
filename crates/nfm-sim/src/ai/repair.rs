//! Seek an available ring with hysteresis and a bounded detour; race rules perform the repair.
use super::{Context, DriveGoal, GoalKind, config::Repair, distance, ticks};
use crate::digest::Digest;
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct RepairMemory {
    target: Option<usize>,
    remaining: u32,
    cooldown: u32,
    repairs: u32,
}
impl RepairMemory {
    pub fn observe(&mut self, ctx: &Context<'_>, config: &Repair) {
        self.remaining = self.remaining.saturating_sub(1);
        self.cooldown = self.cooldown.saturating_sub(1);
        if self.repairs != ctx.progress.repair.repairs {
            self.repairs = ctx.progress.repair.repairs;
            self.target = None;
            self.cooldown = ticks(config.cooldown_ms, ctx.hz);
        }
    }
    pub fn goal(&mut self, ctx: &Context<'_>, config: &Repair) -> Option<DriveGoal> {
        if self.cooldown > 0 {
            return None;
        }
        if ctx.progress.repair.remaining == Some(0) || ctx.me.damage == 0 {
            self.target = None;
            return None;
        }
        if self.target.is_some() && self.remaining == 0 {
            self.target = None;
            self.cooldown = ticks(config.cooldown_ms, ctx.hz);
            return None;
        }
        let reachable = |index: usize| {
            let station = &ctx.track.repairs[index];
            let position = crate::world::position(station.position);
            ctx.progress.repair.last_station != Some(index)
                && (position[1] as f32 - ctx.me.position[1]).abs() < 600.0
                && distance(ctx.me.position, [position[0] as f32, position[2] as f32])
                    <= f64::from(config.max_distance)
        };
        if self.target.is_some_and(|index| !reachable(index)) {
            self.target = None;
        }
        if self.target.is_none() {
            if ctx.me.damage < config.damage_percent {
                return None;
            }
            self.target = (0..ctx.track.repairs.len())
                .filter(|&index| reachable(index))
                .min_by(|&a, &b| {
                    let a_pos = ctx.track.repairs[a].position;
                    let b_pos = ctx.track.repairs[b].position;
                    let a_pos = crate::world::position(a_pos);
                    let b_pos = crate::world::position(b_pos);
                    distance(ctx.me.position, [a_pos[0] as f32, a_pos[2] as f32])
                        .total_cmp(&distance(
                            ctx.me.position,
                            [b_pos[0] as f32, b_pos[2] as f32],
                        ))
                        .then(a.cmp(&b))
                });
            self.remaining = ticks(config.timeout_ms, ctx.hz);
        }
        let index = self.target?;
        Some(DriveGoal {
            target: crate::world::position(ctx.track.repairs[index].position),
            next: None,
            speed_limit: None,
            kind: GoalKind::Repair(index),
        })
    }
    pub fn digest(&self, d: &mut Digest) {
        d.u64(self.target.map_or(u64::MAX, |i| i as u64));
        d.u32(self.remaining);
        d.u32(self.cooldown);
        d.u32(self.repairs);
    }
}
