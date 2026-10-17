//! Bounded pursuit with stable target selection and velocity lead. Damage remains physics-owned.
use super::{
    Context, DriveGoal, GoalKind, Observation,
    config::{Combat, TargetRule},
    distance, ticks,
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
        if self.cooldown > 0 {
            return None;
        }
        let eligible = |car: &Observation| {
            car.id != ctx.me.id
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
                .filter(|car| eligible(car))
                .min_by(|a, b| {
                    let score = match config.target {
                        TargetRule::Nearest => {
                            distance(ctx.me.position, [a.position[0], a.position[2]]).total_cmp(
                                &distance(ctx.me.position, [b.position[0], b.position[2]]),
                            )
                        }
                        TargetRule::Leader => b.progress.cmp(&a.progress),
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
        for axis in [0, 2] {
            // Velocities use reference-tick units. Lead time is independent of simulation Hz.
            let lead = f64::from(car.velocity[axis])
                * f64::from(LEGACY_UPDATES_PER_SECOND)
                * f64::from(config.lead_ms)
                / 1000.0;
            target[axis] = predicted_coordinate(car.position[axis] as i32, lead);
        }
        Some(DriveGoal {
            target,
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
