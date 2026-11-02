//! Seek an available ring with hysteresis and a bounded detour; race rules perform the repair.
use super::approach::Approach;
use super::{Context, DriveGoal, GoalKind, config::Repair, distance, ticks};
use crate::digest::Digest;
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct RepairMemory {
    target: Option<usize>,
    approach: Option<Approach>,
    remaining: u32,
    cooldown: u32,
    /// Bounded planning cadence, distinct from cooling down after an attempt.
    search_in: u32,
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
        self.search_in = self.search_in.saturating_sub(1);
        if let Some(index) = self.target {
            let target = if ctx.grounded() {
                self.approach.as_ref().map_or_else(
                    || crate::world::position(ctx.track.repairs[index].position),
                    Approach::checkpoint,
                )
            } else {
                crate::world::position(ctx.track.repairs[index].position)
            };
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
            self.cooldown = 0;
            self.search_in = 0;
        }
        if self.repairs != ctx.progress.repair.repairs {
            self.repairs = ctx.progress.repair.repairs;
            self.target = None;
            self.approach = None;
            self.failed = None;
            self.cooldown = ticks(config.cooldown_ms, ctx.hz);
        }
    }
    pub fn goal(&mut self, ctx: &Context<'_>, config: &Repair) -> Option<DriveGoal> {
        if self.cooldown > 0 && ctx.grounded() {
            return None;
        }
        if ctx.progress.repair.remaining == Some(0) || ctx.me.damage == 0 {
            self.target = None;
            return None;
        }
        if self.target.is_some()
            && (self.remaining == 0 || self.stalled >= ticks(config.no_progress_ms, ctx.hz))
        {
            self.approach = None;
            self.failed = self.target.take().map(|station| Failure {
                station,
                checkpoint: ctx.progress.next_checkpoint,
                lap: ctx.progress.completed_laps,
                power: ctx.me.power.clamp(0.0, 98.0) as i32,
            });
            self.cooldown = ticks(config.cooldown_ms, ctx.hz);
            return None;
        }
        if self.target.is_none() {
            if ctx.grounded() && self.search_in > 0 {
                return None;
            }
            if ctx.me.damage < config.damage_percent {
                return None;
            }
            let candidate = (0..ctx.track.repairs.len())
                .filter_map(|index| {
                    if ctx.progress.repair.last_station == Some(index)
                        || self.failed.as_ref().is_some_and(|f| f.station == index)
                    {
                        return None;
                    }
                    let position = crate::world::position(ctx.track.repairs[index].position);
                    let distance =
                        distance(ctx.me.position, [position[0] as f32, position[2] as f32]);
                    if distance > f64::from(config.max_distance) {
                        return None;
                    }
                    if reachable(ctx, position, config) {
                        return Some((index, None, distance));
                    }
                    if !ctx.grounded() {
                        return None;
                    }
                    let launch = repair_launch(ctx, position, config)?;
                    let cost = super::distance(ctx.me.position, [launch.entry[0], launch.entry[2]]);
                    Some((index, Some(Approach::new(launch)), cost))
                })
                .min_by(|a, b| a.2.total_cmp(&b.2).then(a.0.cmp(&b.0)));
            let Some((index, approach, _)) = candidate else {
                // No plan is not a failed attempt. Re-evaluate moving ground
                // opportunities at 10 Hz; airborne interception remains tick-local.
                // In particular, an unsuccessful airborne query must not start
                // another full cooldown on every tick before landing.
                self.search_in = ticks(100, ctx.hz);
                return None;
            };
            self.search_in = 0;
            self.target = Some(index);
            self.approach = approach;
            self.remaining = ticks(config.timeout_ms, ctx.hz);
            self.stalled = 0;
            let point = self.approach.as_ref().map_or_else(
                || crate::world::position(ctx.track.repairs[index].position),
                Approach::checkpoint,
            );
            self.closest = separation(ctx, point) as i32;
        }
        if !ctx.grounded() && self.approach.take().is_some() {
            self.stalled = 0;
            self.closest = i32::MAX;
        }
        if let Some(approach) = &mut self.approach
            && approach.advance(ctx)
        {
            self.stalled = 0;
            self.closest = i32::MAX;
        }
        let index = self.target?;
        Some(self.approach.as_ref().map_or_else(
            || DriveGoal {
                approach: None,
                target: crate::world::position(ctx.track.repairs[index].position),
                next: None,
                speed_limit: None,
                kind: GoalKind::Repair(index),
            },
            |approach| {
                approach.goal(
                    GoalKind::Repair(index),
                    Some(crate::world::position(ctx.track.repairs[index].position)),
                )
            },
        ))
    }
    pub fn digest(&self, d: &mut Digest) {
        d.u64(self.target.map_or(u64::MAX, |i| i as u64));
        d.flag(self.approach.is_some());
        if let Some(a) = &self.approach {
            a.digest(d);
        }
        d.u32(self.remaining);
        d.u32(self.cooldown);
        d.u32(self.search_in);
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

fn reachable(ctx: &Context<'_>, target: [i32; 3], config: &Repair) -> bool {
    if ctx.grounded() {
        // An elevated ring needs a launch approach, not circling underneath it.
        return (target[1] as f32 - ctx.me.position[1]).abs() < 500.0;
    }
    interception(ctx, ctx.me, target, config)
}

/// Input changes the landing deadline as well as the path. A neutral-flight
/// horizon must not reject a ring reachable by sustained balanced lift/boost.
fn interception(
    ctx: &Context<'_>,
    car: &super::Observation,
    target: [i32; 3],
    config: &Repair,
) -> bool {
    let budget = f32::from(config.timeout_ms) / 1000.0;
    [0, crate::input::Input::UP | crate::input::Input::DOWN]
        .into_iter()
        .any(|buttons| {
            let input = super::input(crate::input::Input::HANDBRAKE | buttons);
            let hold = if buttons == 0 { 0.0 } else { budget };
            let Some(landing) = ctx.geometry().landing_with_air_input(car, input, hold) else {
                return false;
            };
            car.flight_approach(
                target.map(|v| v as f32),
                input,
                hold,
                landing.seconds.min(budget),
            )
            .is_some_and(|hit| hit.distance < 550.0 + car.radius)
        })
}

fn repair_launch(
    ctx: &Context<'_>,
    target: [i32; 3],
    config: &Repair,
) -> Option<super::perception::Launch> {
    ctx.geometry()
        .launches(
            ctx.me,
            f32::from(config.max_distance),
            target.map(|v| v as f32),
        )
        .into_iter()
        .filter(|launch| {
            let mut airborne = ctx.me.clone();
            airborne.position = launch.origin;
            airborne.velocity = launch.velocity;
            airborne.pose.position = launch.origin;
            airborne.pose.yaw = libm::atan2f(-launch.velocity[0], -launch.velocity[2]).to_degrees();
            airborne.attitude = [
                0.0,
                libm::atan2f(
                    launch.velocity[1],
                    launch.velocity[0].hypot(launch.velocity[2]),
                )
                .to_degrees(),
            ];
            interception(ctx, &airborne, target, config)
        })
        .min_by(|a, b| {
            distance(ctx.me.position, [a.entry[0], a.entry[2]])
                .total_cmp(&distance(ctx.me.position, [b.entry[0], b.entry[2]]))
                .then(a.tracker.cmp(&b.tracker))
        })
}

#[cfg(test)]
mod tests;
