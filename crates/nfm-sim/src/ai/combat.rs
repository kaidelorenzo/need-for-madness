//! Bounded pursuit with stable target selection and velocity lead. Damage remains physics-owned.
use super::{
    Context, DriveGoal, GoalKind, Observation,
    config::{Combat, CombatTactic, TargetRule},
    distance, heading_error, ticks,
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
}
impl CombatMemory {
    pub fn observe(&mut self) {
        self.remaining = self.remaining.saturating_sub(1);
        self.cooldown = self.cooldown.saturating_sub(1);
    }
    pub fn goal(&mut self, ctx: &Context<'_>, config: &Combat) -> Option<DriveGoal> {
        if ctx.me.power < f32::from(config.min_power) || ctx.me.damage > config.max_damage {
            self.target = None;
            return None;
        }
        if self.cooldown > 0 {
            return None;
        }
        let eligible = |car: &Observation| {
            car.id != ctx.me.id
                && config.target_player.is_none_or(|id| car.id.0 == id)
                && car.active
                && (car.position[1] - ctx.me.position[1]).abs() < 600.0
                && distance(ctx.me.position, [car.position[0], car.position[2]])
                    <= f64::from(config.max_distance)
        };
        if self.target.is_some()
            && (self.remaining == 0
                || !ctx
                    .cars
                    .iter()
                    .any(|car| Some(car.id) == self.target && eligible(car)))
        {
            self.target = None;
            self.cooldown = ticks(config.cooldown_ms, ctx.hz);
            return None;
        }
        if self.target.is_none() {
            self.target = ctx
                .cars
                .iter()
                .filter(|car| {
                    eligible(car)
                        && heading_error(
                            ctx.me.pose,
                            [car.position[0] as i32, car.position[2] as i32],
                        )
                        .unsigned_abs()
                            <= u32::from(config.attack_angle)
                })
                .min_by(|a, b| {
                    let score = match config.target {
                        TargetRule::Nearest => {
                            distance(ctx.me.position, [a.position[0], a.position[2]]).total_cmp(
                                &distance(ctx.me.position, [b.position[0], b.position[2]]),
                            )
                        }
                        TargetRule::Leader => leader_order(ctx, a, b),
                        TargetRule::Weakest => b.damage.cmp(&a.damage),
                    };
                    score.then(a.id.cmp(&b.id))
                })
                .map(|car| car.id);
            self.remaining = ticks(config.pursuit_ms, ctx.hz);
        }
        let id = self.target?;
        let car = ctx.cars.iter().find(|car| car.id == id)?;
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
            target,
            next: None,
            speed_limit,
            kind: GoalKind::Combat(id),
        })
    }
    pub fn digest(&self, d: &mut Digest) {
        d.u64(self.target.map_or(u64::MAX, |id| u64::from(id.0)));
        d.u32(self.remaining);
        d.u32(self.cooldown);
    }
}
#[allow(clippy::cast_possible_truncation)] // Explicitly saturated world coordinate.
fn predicted_coordinate(position: i32, lead: f64) -> i32 {
    (f64::from(position) + lead).clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32
}

/// Earliest constant-velocity interception, before applying the configured horizon.
fn intercept_time(me: &Observation, target: &Observation) -> Option<f64> {
    let delta = [
        f64::from(target.position[0] - me.position[0]),
        f64::from(target.position[2] - me.position[2]),
    ];
    let velocity = [f64::from(target.velocity[0]), f64::from(target.velocity[2])];
    let speed = f64::from(me.max_speed()).max(1.0);
    let a = velocity[0] * velocity[0] + velocity[1] * velocity[1] - speed * speed;
    let b = 2.0 * (delta[0] * velocity[0] + delta[1] * velocity[1]);
    let c = delta[0] * delta[0] + delta[1] * delta[1];
    if c < 1.0 {
        return Some(0.0);
    }
    if a.abs() < 1e-6 {
        return (b < -1e-6).then(|| -c / b);
    }
    let discriminant = b * b - 4.0 * a * c;
    if discriminant < 0.0 {
        return None;
    }
    let root = libm::sqrt(discriminant);
    [(-b - root) / (2.0 * a), (-b + root) / (2.0 * a)]
        .into_iter()
        .filter(|time| *time >= 0.0)
        .min_by(f64::total_cmp)
}

fn leader_order(ctx: &Context<'_>, a: &Observation, b: &Observation) -> std::cmp::Ordering {
    let rank = |id| {
        ctx.standings()
            .iter()
            .position(|player| *player == id)
            .unwrap_or(usize::MAX)
    };
    rank(a.id).cmp(&rank(b.id)).then_with(|| {
        b.progress
            .cmp(&a.progress)
            .then(a.checkpoint_distance.total_cmp(&b.checkpoint_distance))
    })
}
