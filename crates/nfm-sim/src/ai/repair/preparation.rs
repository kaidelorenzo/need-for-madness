//! A repair can own a power-building task without suppressing its scoring flight.
use super::{
    Context, DriveGoal, GoalKind, Repair, RepairMemory, distance, investment, opportunity,
    repair_launch_with, urgent,
};
use crate::ai::{config, power::PowerMemory};
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Preparation {
    pub(super) station: usize,
    pub(super) starting_power: u32,
}

impl RepairMemory {
    /// Reachable repairs win immediately. Otherwise power building is a task
    /// owned by the repair objective, not a competing goal that repair starves.
    pub fn plan(
        &mut self,
        ctx: &Context<'_>,
        config: &Repair,
        route: crate::ai::navigation::RoutePlan,
        power: &mut PowerMemory,
        stunts: Option<&config::Stunts>,
    ) -> Option<DriveGoal> {
        let _span =
            tracing::trace_span!(target: crate::ai::diagnostics::TARGET, "repair_goal").entered();
        let racing_goal = route.goal;
        let urgent = urgent(ctx, config);
        if ctx.grounded() && !self.investment_is_affordable(ctx, config) {
            self.target = None;
            self.approach = None;
            self.preparation = None;
            return None;
        }
        if self.waiting
            && !ctx.grounded()
            && let Some(station) = self.target
        {
            let point = crate::world::position(ctx.track.repairs[station].position);
            if distance(ctx.me.position, [point[0] as f32, point[2] as f32])
                > f64::from(config.opportunity_radius)
            {
                return Some(racing_goal);
            }
            self.waiting = false;
        }
        if self.waiting
            && let Some(station) = self.target
        {
            let point = self.approach.as_ref().map_or_else(
                || crate::world::position(ctx.track.repairs[station].position),
                super::Approach::entry,
            );
            if !opportunity(ctx, point, config, urgent) {
                self.waiting = false;
                self.target = None;
                self.approach = None;
                return None;
            }
        }
        if self
            .preparation
            .as_ref()
            .is_some_and(|p| ctx.me.power > f32::from_bits(p.starting_power) || urgent)
            && ctx.grounded()
            && let Some(goal) = self.goal(ctx, config, urgent)
        {
            self.preparation = None;
            return Some(goal);
        }
        let search_due = self.search_in == 0;
        // Preparation requests full power below. A partial award is progress,
        // not completion; resuming the same failed repair would starve the
        // remaining power-building task again.
        if self.preparation.is_some() && ctx.me.power >= 98.0 {
            self.preparation = None;
        }
        let committed = self.target.is_some() && !self.waiting;
        if self.preparation.is_none()
            && let Some(goal) = self.goal(ctx, config, urgent)
        {
            // A running approach steers at the crest. Strategic proximity is
            // instead measured to its stable entry: waiting for the crest
            // spends the alignment/run-up distance before taking control.
            let entry = self
                .approach
                .as_ref()
                .map_or(goal.target, super::Approach::entry);
            self.waiting = ctx.grounded()
                // Strategic waiting applies before the run-up is captured.
                // Its entry recedes behind a committed driver; that is progress,
                // not a reason to hand the ramp back to ordinary racing.
                && self.approach.as_ref().is_none_or(|a| !a.is_running())
                && !urgent
                && !committed
                && distance(ctx.me.position, [entry[0] as f32, entry[2] as f32])
                    > f64::from(config.opportunity_radius);
            if self.waiting {
                self.stalled = 0;
                return Some(racing_goal);
            }
            // A cleared pack is progress. Keep driving to the admitted ring
            // instead of handing the route back as soon as pressure drops.
            if !urgent
                && !committed
                && let Some(power_goal) = self.prepare_before(ctx, config, route, power, stunts)
            {
                return Some(power_goal);
            }
            return Some(goal);
        }
        if self.cooldown > 0
            || ctx.me.damage < config.damage_percent
            || ctx.progress.repair.remaining == Some(0)
            || !ctx.active()
        {
            self.preparation = None;
            return None;
        }
        let stunts = stunts?;
        if self.preparation.is_none() && search_due && ctx.grounded() {
            self.find_preparation(ctx, config, urgent);
        }
        self.preparation.as_ref()?;
        // Finish this preparatory flight and reassess after the real award.
        // There is no blanket full-power requirement before attempting a ring.
        let settings = config::Power {
            strategy: config.strategy,
            below: 98,
            ..Default::default()
        };
        if let Some(goal) = power.goal(ctx, &settings, route, Some(stunts)) {
            return Some(goal);
        }
        // Fly/land the preparatory trick along the race route. Ring interception
        // must not suppress scoring while we are still acquiring its prerequisite.
        Some(racing_goal)
    }
    fn investment_is_affordable(&self, ctx: &Context<'_>, config: &Repair) -> bool {
        self.target
            .or_else(|| self.preparation.as_ref().map(|p| p.station))
            .is_none_or(|station| {
                investment::worthwhile(
                    ctx,
                    crate::world::position(ctx.track.repairs[station].position),
                    config.strategy,
                )
            })
    }

    fn find_preparation(&mut self, ctx: &Context<'_>, config: &Repair, urgent: bool) {
        let mut capable = ctx.me.clone();
        capable.power = 98.0;
        capable.speed = capable.powered_speed();
        let station = ctx
            .track
            .repairs
            .iter()
            .enumerate()
            .filter(|(i, _)| {
                ctx.progress.repair.last_station != Some(*i)
                    && self
                        .failed
                        .as_ref()
                        .is_none_or(|f| f.station != *i || f.needs_power())
            })
            .filter_map(|(i, ring)| {
                let target = crate::world::position(ring.position);
                let launch = repair_launch_with(ctx, &capable, target, config)?;
                opportunity(ctx, launch.entry.map(|v| v as i32), config, urgent)
                    .then_some((i, f64::from(launch.approach_distance)))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)))
            .map(|p| p.0);
        if let Some(station) = station {
            self.preparation = Some(Preparation {
                station,
                starting_power: ctx.me.power.to_bits(),
            });
        }
    }
    fn prepare_before(
        &mut self,
        ctx: &Context<'_>,
        config: &Repair,
        route: crate::ai::navigation::RoutePlan,
        power: &mut PowerMemory,
        stunts: Option<&config::Stunts>,
    ) -> Option<DriveGoal> {
        let stunts = stunts?;
        let approach = self.approach.as_ref()?;
        let settings = config::Power {
            strategy: config.strategy,
            ..Default::default()
        };
        if !ctx.grounded() || ctx.me.power >= f32::from(settings.below) {
            return None;
        }
        let goal = power.goal(ctx, &settings, route, Some(stunts))?;
        if goal.kind == GoalKind::Power(approach.ramp) {
            return None;
        }
        let station = self.target.take()?;
        self.approach = None;
        self.preparation = Some(Preparation {
            station,
            starting_power: ctx.me.power.to_bits(),
        });
        Some(goal)
    }
}
