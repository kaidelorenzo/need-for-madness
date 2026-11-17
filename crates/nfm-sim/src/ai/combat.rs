//! Bounded pursuit with stable target selection and velocity lead. Damage remains physics-owned.
use super::{
    Context, DriveGoal, GoalKind, Observation,
    config::{Combat, CombatTactic, TargetRule},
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
                || !ctx
                    .cars
                    .iter()
                    .any(|car| Some(car.id) == self.target && follow(ctx, config, car).is_some()))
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
                        && opportunity_open(ctx, config, car, aim(ctx, config, car))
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
        follow(ctx, config, car)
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
/// Refresh a committed opponent's movement intent without selecting a target,
/// spending a pursuit budget again or starting a tactical planning job.
pub(super) fn follow(ctx: &Context<'_>, config: &Combat, car: &Observation) -> Option<DriveGoal> {
    if !targeting::available(ctx, config) || !targeting::eligible(ctx, config, car) {
        return None;
    }
    let target = aim(ctx, config, car);
    if !opportunity_open(ctx, config, car, target) {
        return None;
    }
    let speed_limit = (config.tactic == CombatTactic::Block
        && distance(ctx.me.position, [target[0] as f32, target[2] as f32]) < 400.0)
        .then_some(0);
    Some(DriveGoal {
        approach: None,
        target,
        next: None,
        speed_limit,
        kind: GoalKind::Combat(car.id),
    })
}

fn opportunity_open(
    ctx: &Context<'_>,
    config: &Combat,
    car: &Observation,
    target: [i32; 3],
) -> bool {
    if !matches!(
        config.target,
        TargetRule::Opportunity | TargetRule::RaceThreat
    ) || !ctx.grounded()
        || !car.contact.supported()
    {
        // Dedicated hunts may pay for a detour. Ground corridor clearance does
        // not certify or reject an aerial attack.
        return true;
    }
    let mut point = target.map(|v| v as f32);
    if matches!(
        config.tactic,
        CombatTactic::Pursue | CombatTactic::Intercept
    ) {
        // Reaching contact does not require driving our center into theirs.
        // In particular, a rival in front of a wall can still be attacked.
        let length = libm::hypotf(point[0] - ctx.me.position[0], point[2] - ctx.me.position[2]);
        let fraction = if length > f32::EPSILON {
            (length - ctx.me.radius - car.radius).max(0.0) / length
        } else {
            0.0
        };
        point = std::array::from_fn(|axis| {
            ctx.me.position[axis] + (point[axis] - ctx.me.position[axis]) * fraction
        });
    }
    ctx.geometry()
        .wall_clearance(ctx.me.position, point, ctx.me.radius)
        .is_none()
}

/// One tactical aim shared by admission, cached-plan validation and driving.
fn aim(ctx: &Context<'_>, config: &Combat, car: &Observation) -> [i32; 3] {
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
    target
}

#[allow(clippy::cast_possible_truncation)] // Explicitly saturated world coordinate.
fn predicted_coordinate(position: i32, lead: f64) -> i32 {
    (f64::from(position) + lead).clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
}
