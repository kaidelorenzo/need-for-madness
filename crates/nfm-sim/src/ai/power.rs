//! Deliberate power building: align with a useful ramp, launch, then yield to
//! the normal airborne controller and racing goal. No power or physics bonus.
use super::{Context, DriveGoal, GoalKind, approach::Approach, config, distance, ticks};
use crate::digest::Digest;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct PowerMemory {
    approach: Option<Approach>,
    remaining: u32,
    cooldown: u32,
    leg: Option<(u8, usize)>,
    attempted: std::collections::BTreeSet<usize>,
}
impl PowerMemory {
    pub fn observe(&mut self, ctx: &Context<'_>, config: &config::Power) {
        let leg = (ctx.progress.completed_laps, ctx.progress.next_checkpoint);
        if self.leg != Some(leg) {
            self.leg = Some(leg);
            self.attempted.clear();
            self.approach = None;
            self.cooldown = 0;
        }
        self.remaining = self.remaining.saturating_sub(1);
        self.cooldown = self.cooldown.saturating_sub(1);
        if self.approach.is_some()
            && (!ctx.grounded() || self.remaining == 0 || ctx.me.power >= f32::from(config.below))
        {
            self.approach = None;
            self.cooldown = ticks(config.cooldown_ms, ctx.hz);
        }
    }
    pub fn goal(
        &mut self,
        ctx: &Context<'_>,
        config: &config::Power,
        stunts: Option<&config::Stunts>,
    ) -> Option<DriveGoal> {
        let stunts = stunts?;
        if self.cooldown > 0 || !ctx.grounded() || ctx.me.power >= f32::from(config.below) {
            return None;
        }
        if self.approach.is_none() {
            let route = ctx.me.route?;
            let seconds = stunts
                .maneuvers
                .iter()
                .filter_map(|&m| {
                    super::motion::maneuver(ctx.me, ctx.hz, m, 360.0, stunts.max_maneuver_ms)
                        .map(|p| p.seconds)
                })
                .filter(|t| *t * 1000.0 <= f64::from(stunts.max_maneuver_ms))
                .min_by(f64::total_cmp)?
                .max(f64::from(stunts.landing_margin_ms) / 1000.0);
            let launch = ctx
                .geometry()
                .launches(ctx.me, f32::from(config.max_distance), ctx.me.position)
                .into_iter()
                .filter(|launch| !self.attempted.contains(&launch.tracker))
                .filter(|launch| f64::from(launch.landing.seconds) > seconds)
                .filter(|launch| {
                    let view = ctx.geometry();
                    match (
                        view.project(launch.entry, ctx.me.pose.yaw, ctx.progress),
                        view.project(launch.exit, ctx.me.pose.yaw, ctx.progress),
                    ) {
                        (Some(entry), Some(exit)) => {
                            entry.distance + ctx.me.radius * 2.0 >= route.distance
                                && exit.distance > entry.distance + ctx.me.radius
                        }
                        _ => false,
                    }
                })
                .filter(|launch| {
                    ctx.geometry()
                        .project(launch.exit, ctx.me.pose.yaw, ctx.progress)
                        .is_some_and(|p| {
                            p.distance > route.distance + ctx.me.radius
                                && p.distance <= route.distance + route.distance_to_gate
                        })
                })
                .min_by(|a, b| {
                    distance(ctx.me.position, [a.entry[0], a.entry[2]])
                        .total_cmp(&distance(ctx.me.position, [b.entry[0], b.entry[2]]))
                        .then(a.tracker.cmp(&b.tracker))
                });
            let Some(launch) = launch else {
                self.cooldown = ticks(config.cooldown_ms, ctx.hz);
                return None;
            };
            self.attempted.insert(launch.tracker);
            self.approach = Some(Approach::new(launch));
            self.remaining = ticks(config.timeout_ms, ctx.hz);
        }
        let approach = self.approach.as_mut()?;
        approach.advance(ctx);
        Some(DriveGoal {
            approach: None,
            target: approach.target(ctx),
            next: None,
            speed_limit: None,
            kind: GoalKind::Power(approach.tracker),
        })
    }
    pub fn digest(&self, d: &mut Digest) {
        d.flag(self.approach.is_some());
        if let Some(a) = &self.approach {
            a.digest(d);
        }
        d.flag(self.leg.is_some());
        if let Some((lap, gate)) = self.leg {
            d.byte(lap);
            d.u64(gate as u64);
        }
        d.u64(self.attempted.len() as u64);
        for &index in &self.attempted {
            d.u64(index as u64);
        }
        d.u32(self.remaining);
        d.u32(self.cooldown);
    }
}
