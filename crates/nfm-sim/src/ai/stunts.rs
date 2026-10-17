//! Plan one airborne maneuver, then use angular feedback to prepare for landing.
//! Clearance/flight-time estimates are conservative flat-surface heuristics, not collision prediction.
use super::{
    Context,
    config::{Maneuver, Stunts},
    input, ticks,
};
use crate::{digest::Digest, input::Input, race::LEGACY_UPDATES_PER_SECOND};
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct StuntMemory {
    maneuver: Option<Maneuver>,
    next: usize,
    target_angle: i32,
    remaining: u32,
    landing: bool,
    attempted: bool,
}
impl StuntMemory {
    pub fn observe(&mut self, ctx: &Context<'_>) {
        self.remaining = self.remaining.saturating_sub(1);
        if ctx.grounded() {
            self.maneuver = None;
            self.remaining = 0;
            self.landing = false;
            self.attempted = false;
        }
    }
    pub fn control(&mut self, ctx: &Context<'_>, config: &Stunts) -> Option<Input> {
        if ctx.grounded() {
            return None;
        }
        let height = clearance(ctx);
        if height < 150.0 && self.maneuver.is_none() {
            return None;
        }
        let v = f64::from(ctx.me.velocity[1]);
        let airtime_ms = ((v + libm::sqrt(v * v + 14.0 * height.max(0.0)))
            / 7.0
            / f64::from(LEGACY_UPDATES_PER_SECOND)
            * 1000.0)
            .max(0.0);
        if self.maneuver.is_none()
            && !self.attempted
            && ctx.me.power < f32::from(config.power_below)
            && height >= f64::from(config.min_height)
            && airtime_ms > f64::from(config.maneuver_ms) + f64::from(config.landing_margin_ms)
        {
            let maneuver = config.maneuvers[self.next % config.maneuvers.len()];
            self.next = (self.next + 1) % config.maneuvers.len();
            self.maneuver = Some(maneuver);
            self.attempted = true;
            self.remaining = ticks(config.maneuver_ms, ctx.hz);
            let (angle, _, sign) = axis(ctx, maneuver);
            self.target_angle = angle.saturating_add(sign * 360);
        }
        if let Some(maneuver) = self.maneuver {
            let (angle, rate, _) = axis(ctx, maneuver);
            if self.remaining == 0
                || airtime_ms <= f64::from(config.landing_margin_ms)
                || ((i64::from(self.target_angle) - i64::from(angle)).abs() < 15
                    && rate.abs() < 3.0)
            {
                self.landing = true;
            }
            if !self.landing {
                let error = f64::from(self.target_angle) - f64::from(angle) - f64::from(rate) * 6.0;
                let control = match maneuver {
                    Maneuver::RollLeft | Maneuver::RollRight => {
                        if error > 0.0 {
                            Input::LEFT
                        } else {
                            Input::RIGHT
                        }
                    }
                    Maneuver::FrontFlip | Maneuver::BackFlip => {
                        if error > 0.0 {
                            Input::DOWN
                        } else {
                            Input::UP
                        }
                    }
                };
                return Some(input(Input::HANDBRAKE | control));
            }
        }
        // Stabilization is available independently of initiating a stunt, even at full power.
        let roll = (ctx.me.attitude[0].rem_euclid(360) + 180).rem_euclid(360) - 180;
        let pitch = -(ctx.me.attitude[1].rem_euclid(360) + 180).rem_euclid(360) + 180;
        let roll_error = f64::from(roll) + f64::from(ctx.me.angular_rate[0]) * 6.0;
        let pitch_error = f64::from(pitch) - f64::from(ctx.me.angular_rate[1]) * 6.0;
        let mut bits = Input::HANDBRAKE;
        if roll_error > 5.0 {
            bits |= Input::RIGHT;
        } else if roll_error < -5.0 {
            bits |= Input::LEFT;
        }
        if pitch_error > 5.0 {
            bits |= Input::DOWN;
        } else if pitch_error < -5.0 {
            bits |= Input::UP;
        }
        Some(input(bits))
    }
    pub fn digest(&self, d: &mut Digest) {
        d.byte(self.maneuver.map_or(255, |m| m as u8));
        d.u64(self.next as u64);
        d.i32(self.target_angle);
        d.u32(self.remaining);
        d.flag(self.landing);
        d.flag(self.attempted);
    }
}
fn axis(ctx: &Context<'_>, maneuver: Maneuver) -> (i32, f32, i32) {
    match maneuver {
        Maneuver::RollLeft => (ctx.me.attitude[0], ctx.me.angular_rate[0], 1),
        Maneuver::RollRight => (ctx.me.attitude[0], ctx.me.angular_rate[0], -1),
        Maneuver::FrontFlip => (ctx.me.attitude[1], ctx.me.angular_rate[1], -1),
        Maneuver::BackFlip => (ctx.me.attitude[1], ctx.me.angular_rate[1], 1),
    }
}
fn clearance(ctx: &Context<'_>) -> f64 {
    ctx.me.clearance
}
