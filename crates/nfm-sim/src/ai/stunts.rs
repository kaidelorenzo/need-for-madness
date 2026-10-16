//! Plan one airborne maneuver, then use angular feedback to prepare for landing.
//! Clearance/flight-time estimates are conservative flat-surface heuristics, not collision prediction.
use super::{
    Context,
    config::{Maneuver, Stunts},
    input, ticks,
};
use crate::{digest::Digest, input::Input};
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
        let airtime_ms =
            ((-v + libm::sqrt(v * v + 14.0 * height.max(0.0))) / 7.0 / 30.0 * 1000.0).max(0.0);
        if self.maneuver.is_none()
            && !self.attempted
            && ctx.physics.power < f32::from(config.power_below)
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
                            Input::RIGHT
                        } else {
                            Input::LEFT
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
        let roll = -(ctx.physics.pxy.rem_euclid(360) + 180).rem_euclid(360) + 180;
        let pitch = -(ctx.physics.pzy.rem_euclid(360) + 180).rem_euclid(360) + 180;
        let roll_error = f64::from(roll) - f64::from(ctx.physics.rcomp - ctx.physics.lcomp) * 6.0;
        let pitch_error = f64::from(pitch) - f64::from(ctx.physics.dcomp - ctx.physics.ucomp) * 6.0;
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
        Maneuver::RollLeft => (ctx.physics.pxy, ctx.physics.rcomp - ctx.physics.lcomp, -1),
        Maneuver::RollRight => (ctx.physics.pxy, ctx.physics.rcomp - ctx.physics.lcomp, 1),
        Maneuver::FrontFlip => (ctx.physics.pzy, ctx.physics.dcomp - ctx.physics.ucomp, -1),
        Maneuver::BackFlip => (ctx.physics.pzy, ctx.physics.dcomp - ctx.physics.ucomp, 1),
    }
}
fn clearance(ctx: &Context<'_>) -> f64 {
    let mut surface = 250_i64;
    for tracker in &ctx.track.trackers {
        if tracker.xy == 0
            && tracker.zy == 0
            && (i64::from(ctx.body.x) - i64::from(tracker.x)).abs() < i64::from(tracker.radx)
            && (i64::from(ctx.body.z) - i64::from(tracker.z)).abs() < i64::from(tracker.radz)
        {
            let top = i64::from(tracker.y) - i64::from(tracker.rady);
            if top >= i64::from(ctx.body.y) {
                surface = surface.min(top);
            }
        }
    }
    // World data are i32 coordinates, so the difference is exactly representable in f64.
    #[allow(clippy::cast_precision_loss)]
    let height = (surface - i64::from(ctx.body.geometry.grat) - i64::from(ctx.body.y)) as f64;
    height
}
