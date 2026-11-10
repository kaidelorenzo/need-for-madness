//! Bounded pursuit with stable target selection and velocity lead. Damage remains physics-owned.
use super::{
    Context, DriveGoal, GoalKind,
    config::{Combat, CombatTactic},
    distance,
    prediction::intercept_time,
    targeting, ticks,
};
use crate::{
    digest::Digest,
    race::{LEGACY_UPDATES_PER_SECOND, PlayerId},
};
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct CombatMemory {
    target: Option<PlayerId>,
    remaining: u32,
    cooldown: u32,
    closest: i32,
    stalled: u32,
}
impl CombatMemory {
    pub fn observe_elapsed(&mut self, elapsed: u32) {
        self.remaining = self.remaining.saturating_sub(elapsed);
        self.cooldown = self.cooldown.saturating_sub(elapsed);
        if self.target.is_some() {
            // goal() accounts for the current observation and resets this on progress.
            self.stalled = self.stalled.saturating_add(elapsed.saturating_sub(1));
        }
    }
    pub fn goal(&mut self, ctx: &Context<'_>, config: &Combat) -> Option<DriveGoal> {
        if !targeting::available(ctx, config) {
            if self.target.is_some() {
                self.cancel(config, ctx.hz);
            }
            return None;
        }
        if !self.ready() {
            return None;
        }
        if self.target.is_some()
            && (self.remaining == 0
                || !ctx.cars.iter().any(|car| {
                    Some(car.id) == self.target && targeting::eligible(ctx, config, car)
                }))
        {
            self.cancel(config, ctx.hz);
            return None;
        }
        if self.target.is_none() {
            let id = ctx
                .cars
                .iter()
                .filter(|car| {
                    targeting::acquire(ctx, config, car)
                        && targeting::interceptible(ctx, config, car)
                })
                .min_by(|a, b| targeting::rank(ctx, config, a, b))?
                .id;
            self.engage(id, config, ctx.hz);
        }
        let id = self.target?;
        let car = ctx.cars.iter().find(|car| car.id == id)?;
        if config.no_progress_ms > 0 {
            let separation = distance(ctx.me.position, [car.position[0], car.position[2]]) as i32;
            if separation.saturating_add(ctx.me.radius as i32) < self.closest {
                self.closest = separation;
                self.stalled = 0;
            } else {
                self.stalled = self.stalled.saturating_add(1);
            }
            if self.stalled >= ticks(config.no_progress_ms, ctx.hz) {
                self.cancel(config, ctx.hz);
                return None;
            }
        }
        let mut target = [
            car.position[0] as i32,
            car.position[1] as i32,
            car.position[2] as i32,
        ];
        // All times here use authored-update units, matching sensed velocities.
        let horizon = f64::from(LEGACY_UPDATES_PER_SECOND) * f64::from(config.lead_ms) / 1000.0;
        let time = match config.tactic {
            CombatTactic::Pursue => horizon,
            _ => intercept_time(ctx.me, car).unwrap_or(horizon).min(horizon),
        };
        for axis in [0, 2] {
            target[axis] = predicted_coordinate(
                car.position[axis] as i32,
                f64::from(car.velocity[axis]) * time,
            );
        }
        if matches!(
            config.tactic,
            CombatTactic::RearAttack | CombatTactic::Block
        ) {
            let yaw = f64::from(car.pose.yaw).to_radians();
            let offset = if config.tactic == CombatTactic::Block {
                700.0
            } else {
                -350.0
            };
            target[0] = predicted_coordinate(target[0], -libm::sin(yaw) * offset);
            target[2] = predicted_coordinate(target[2], -libm::cos(yaw) * offset);
        }
        let speed_limit = (config.tactic == CombatTactic::Block
            && distance(ctx.me.position, [target[0] as f32, target[2] as f32]) < 400.0)
            .then_some(0);
        Some(DriveGoal {
            approach: None,
            target,
            next: None,
            speed_limit,
            kind: GoalKind::Combat(id),
        })
    }
    pub fn ready(&self) -> bool {
        self.cooldown == 0
    }
    pub fn engage(&mut self, target: PlayerId, config: &Combat, hz: u32) {
        self.target = Some(target);
        self.remaining = ticks(config.pursuit_ms, hz);
        self.closest = i32::MAX;
        self.stalled = 0;
    }
    pub fn cancel(&mut self, config: &Combat, hz: u32) {
        self.target = None;
        self.remaining = 0;
        self.cooldown = ticks(config.cooldown_ms, hz);
        self.closest = 0;
        self.stalled = 0;
    }
    pub fn digest(&self, d: &mut Digest) {
        d.u64(self.target.map_or(u64::MAX, |id| u64::from(id.0)));
        d.u32(self.remaining);
        d.u32(self.cooldown);
        d.i32(self.closest);
        d.u32(self.stalled);
    }
}
#[allow(clippy::cast_possible_truncation)] // Explicitly saturated world coordinate.
fn predicted_coordinate(position: i32, lead: f64) -> i32 {
    (f64::from(position) + lead).clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
}
