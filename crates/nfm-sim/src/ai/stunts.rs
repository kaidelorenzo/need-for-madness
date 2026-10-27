//! Plan one airborne maneuver, then use angular feedback to prepare for landing.
//! Shared terrain forecasts inform timing; ordinary trick inputs provide airborne navigation.
mod attitude;
mod navigation;
mod obstacles;
use super::{
    Context, DriveGoal,
    config::{Maneuver, Stunts},
    input, ticks,
};
use crate::{digest::Digest, input::Input, race::LEGACY_UPDATES_PER_SECOND};
use attitude::{pitch_control, pitch_projection, upright_errors};
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct StuntMemory {
    maneuver: Option<Maneuver>,
    next: usize,
    target_angle: i32,
    remaining: u32,
    landing: bool,
    attempted: bool,
    started: u8,
    landing_pose: Option<attitude::Upright>,
}
impl StuntMemory {
    pub fn observe(&mut self, ctx: &Context<'_>) {
        self.remaining = self.remaining.saturating_sub(1);
        if ctx.grounded() {
            self.maneuver = None;
            self.remaining = 0;
            self.landing = false;
            self.attempted = false;
            self.started = 0;
            self.landing_pose = None;
        }
    }
    pub fn control(
        &mut self,
        ctx: &Context<'_>,
        config: &Stunts,
        goal: Option<DriveGoal>,
    ) -> Option<Input> {
        if ctx.grounded() {
            return None;
        }
        let forecast = ctx.geometry().landing(ctx.me);
        // Obstacle clearance takes priority over starting a scoring maneuver.
        // Balanced pitch inputs preserve the fixed-pose forecast; tilted/spinning
        // cars continue through the existing attitude/landing controller.
        if let Some(control) = self.avoid_wall(ctx, config, forecast) {
            return Some(control);
        }
        let point_intercept =
            goal.is_some_and(|goal| matches!(goal.kind, super::GoalKind::Repair(_)));
        let height = clearance(ctx);
        if height < 150.0 && self.maneuver.is_none() && stable_flight(ctx, 5.0, 0.5) {
            return None;
        }
        let airtime_ms = remaining_time(ctx, forecast, height);
        let navigation =
            forecast.and_then(|landing| navigation::maneuver(ctx, config, goal, landing));
        // Only chain after returning upright with little angular motion. A fresh
        // maneuver must fit its own complete budget; never stretch the landing margin.
        if self.landing
            && self.started < config.max_maneuvers
            && stable_flight(ctx, 15.0, 3.0)
            && airtime_ms > f64::from(config.maneuver_ms) + f64::from(config.landing_margin_ms)
        {
            self.maneuver = None;
            self.landing_pose = None;
            self.attempted = false;
            self.landing = false;
        }
        if self.maneuver.is_none()
            && !self.attempted
            && !point_intercept
            && stable_flight(ctx, 45.0, 3.0)
            && (navigation.is_some()
                || ctx.me.power < f32::from(config.power_below)
                || (config.reserve_below_ms > 0
                    && ctx.me.power_reserve_seconds * 1000.0 < f32::from(config.reserve_below_ms)))
            && height >= f64::from(config.min_height)
            && airtime_ms > f64::from(config.maneuver_ms) + f64::from(config.landing_margin_ms)
        {
            let maneuver =
                navigation.unwrap_or(config.maneuvers[self.next % config.maneuvers.len()]);
            self.next = (self.next + 1) % config.maneuvers.len();
            self.maneuver = Some(maneuver);
            self.attempted = true;
            self.started += 1;
            self.remaining = ticks(config.maneuver_ms, ctx.hz);
            let (angle, _, sign) = axis(ctx, maneuver);
            let errors = upright_errors(ctx.me.attitude);
            let correction = match maneuver {
                Maneuver::RollLeft | Maneuver::RollRight => errors[0],
                Maneuver::FrontFlip | Maneuver::BackFlip => errors[1],
            };
            self.target_angle = (angle + correction + (sign * 360) as f32) as i32;
        }
        if let Some(maneuver) = self.maneuver {
            let (angle, rate, _) = axis(ctx, maneuver);
            if point_intercept
                || self.remaining == 0
                || airtime_ms <= f64::from(config.landing_margin_ms)
                || ((self.target_angle as f32 - angle).abs() < 15.0 && rate.abs() < 3.0)
            {
                self.landing = true;
            }
            if !self.landing {
                let error = self.target_angle as f32 - angle - rate * 6.0;
                let control = match maneuver {
                    Maneuver::RollLeft | Maneuver::RollRight => {
                        if error > 0.0 {
                            Input::LEFT
                        } else {
                            Input::RIGHT
                        }
                    }
                    Maneuver::FrontFlip | Maneuver::BackFlip => {
                        pitch_control(error, ctx.me.attitude[0], 5.0)
                    }
                };
                return Some(navigation::assist(
                    ctx,
                    config,
                    goal,
                    forecast,
                    input(Input::HANDBRAKE | control),
                ));
            }
        }
        // Landing recovery also runs when power is full and no trick was begun.
        let pose = *self
            .landing_pose
            .get_or_insert_with(|| attitude::nearest(ctx.me.attitude));
        let control = attitude::recover(
            ctx.me,
            pose,
            airtime_ms,
            forecast.map_or([0., 1., 0.], |landing| landing.surface.normal),
        );
        Some(navigation::assist(ctx, config, goal, forecast, control))
    }

    fn avoid_wall(
        &mut self,
        ctx: &Context<'_>,
        config: &Stunts,
        forecast: Option<super::perception::Landing>,
    ) -> Option<Input> {
        if !stable_flight(ctx, 15.0, 0.5) {
            return None;
        }
        let control = obstacles::control(ctx, config, forecast?)?;
        self.maneuver = None;
        self.remaining = 0;
        self.attempted = true;
        self.landing = true;
        self.landing_pose = None;
        Some(control)
    }

    pub fn digest(&self, d: &mut Digest) {
        d.byte(self.maneuver.map_or(255, |m| m as u8));
        d.u64(self.next as u64);
        d.i32(self.target_angle);
        d.u32(self.remaining);
        d.flag(self.landing);
        d.flag(self.attempted);
        d.byte(self.started);
        d.byte(self.landing_pose.map_or(2, |pose| pose as u8));
    }
}
fn stable_flight(ctx: &Context<'_>, angle: f32, rate: f32) -> bool {
    upright_errors(ctx.me.attitude)
        .iter()
        .all(|v| v.abs() < angle)
        && ctx.me.angular_rate.iter().all(|v| v.abs() < rate)
}

fn axis(ctx: &Context<'_>, maneuver: Maneuver) -> (f32, f32, i32) {
    match maneuver {
        Maneuver::RollLeft => (ctx.me.attitude[0], ctx.me.angular_rate[0], 1),
        Maneuver::RollRight => (ctx.me.attitude[0], ctx.me.angular_rate[0], -1),
        Maneuver::FrontFlip => (
            ctx.me.attitude[1],
            ctx.me.angular_rate[1] * pitch_projection(ctx.me.attitude[0]),
            -1,
        ),
        Maneuver::BackFlip => (
            ctx.me.attitude[1],
            ctx.me.angular_rate[1] * pitch_projection(ctx.me.attitude[0]),
            1,
        ),
    }
}
fn clearance(ctx: &Context<'_>) -> f64 {
    f64::from(ctx.geometry().clearance(ctx.me).unwrap_or(0.0))
}

fn remaining_time(
    ctx: &Context<'_>,
    forecast: Option<super::perception::Landing>,
    height: f64,
) -> f64 {
    forecast.map_or_else(
        || {
            let vertical = f64::from(ctx.me.velocity[1]);
            ((vertical + libm::sqrt(vertical * vertical + 14.0 * height.max(0.0)))
                / 7.0
                / f64::from(LEGACY_UPDATES_PER_SECOND)
                * 1000.0)
                .max(0.0)
        },
        |landing| f64::from(landing.seconds) * 1000.0,
    )
}
