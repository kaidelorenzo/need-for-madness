//! Seek an available ring with hysteresis and a bounded detour; race rules perform the repair.
use super::{Context, DriveGoal, GoalKind, config::Repair, distance, ticks};
use crate::digest::Digest;
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct RepairMemory {
    target: Option<usize>,
    remaining: u32,
    cooldown: u32,
    repairs: u32,
    closest: i32,
    stalled: u32,
    failed: Option<Failure>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Failure {
    station: usize,
    checkpoint: usize,
    lap: u8,
    power: i32,
}
impl RepairMemory {
    pub fn observe(&mut self, ctx: &Context<'_>, config: &Repair) {
        self.remaining = self.remaining.saturating_sub(1);
        self.cooldown = self.cooldown.saturating_sub(1);
        if let Some(index) = self.target {
            let target = crate::world::position(ctx.track.repairs[index].position);
            let distance = separation(ctx, target) as i32;
            if distance < self.closest - (ctx.me.radius * 0.5) as i32 {
                self.closest = distance;
                self.stalled = 0;
            } else {
                self.stalled = self.stalled.saturating_add(1);
            }
        }
        if self.failed.as_ref().is_some_and(|failed| {
            failed.checkpoint != ctx.progress.next_checkpoint
                || failed.lap != ctx.progress.completed_laps
                || (ctx.me.power > failed.power as f32
                    && ctx.me.power >= (failed.power + 5).min(98) as f32)
        }) {
            self.failed = None;
        }
        if self.repairs != ctx.progress.repair.repairs {
            self.repairs = ctx.progress.repair.repairs;
            self.target = None;
            self.failed = None;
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
        if self.target.is_some()
            && (self.remaining == 0 || self.stalled >= ticks(config.no_progress_ms, ctx.hz))
        {
            self.failed = self.target.take().map(|station| Failure {
                station,
                checkpoint: ctx.progress.next_checkpoint,
                lap: ctx.progress.completed_laps,
                power: ctx.me.power.clamp(0.0, 98.0) as i32,
            });
            self.cooldown = ticks(config.cooldown_ms, ctx.hz);
            return None;
        }
        let reachable = |index: usize| {
            let station = &ctx.track.repairs[index];
            let position = crate::world::position(station.position);
            ctx.progress.repair.last_station != Some(index)
                && self
                    .failed
                    .as_ref()
                    .is_none_or(|failed| failed.station != index)
                && reachable(ctx, position)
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
            self.stalled = 0;
            if let Some(index) = self.target {
                self.closest = separation(
                    ctx,
                    crate::world::position(ctx.track.repairs[index].position),
                ) as i32;
            }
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
        d.i32(self.closest);
        d.u32(self.stalled);
        if let Some(failed) = &self.failed {
            d.flag(true);
            d.u64(failed.station as u64);
            d.u64(failed.checkpoint as u64);
            d.byte(failed.lap);
            d.i32(failed.power);
        } else {
            d.flag(false);
        }
    }
}

fn separation(ctx: &Context<'_>, target: [i32; 3]) -> f32 {
    libm::sqrtf(
        ctx.me
            .position
            .iter()
            .zip(target)
            .map(|(a, b)| (a - b as f32) * (a - b as f32))
            .sum(),
    )
}

fn reachable(ctx: &Context<'_>, target: [i32; 3]) -> bool {
    if ctx.grounded() {
        // Race and stunt goals find ramps and build power. Do not circle below
        // an elevated ring that cannot intersect the car's ground-level path.
        return (target[1] as f32 - ctx.me.position[1]).abs() < 500.0;
    }
    let Some(landing) = ctx.geometry().landing(ctx.me) else {
        return false;
    };
    ctx.me
        .flight_approach(
            target.map(|v| v as f32),
            crate::input::Input::NEUTRAL,
            0.0,
            landing.seconds,
        )
        .is_some_and(|approach| {
            approach.distance
                < 550.0
                    + ctx.me.handling.airc as f32
                        * crate::race::LEGACY_UPDATES_PER_SECOND
                        * landing.seconds.min(1.5)
        })
}
