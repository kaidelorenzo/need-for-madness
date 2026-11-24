//! Power maintenance: use on-route ramps before a deficit warrants a detour.
//! Align with a useful ramp, launch, then yield to
//! the normal airborne controller and racing goal. No power or physics bonus.
use super::{Context, DriveGoal, GoalKind, approach::Approach, config, ticks};
use crate::digest::Digest;

mod exit;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct PowerMemory {
    approach: Option<Approach>,
    flight: Option<usize>,
    bypass: Option<[i32; 3]>,
    overflight_tracker: Option<usize>,
    remaining: u32,
    cooldown: u32,
    search_in: u32,
    leg: Option<(u8, usize)>,
    attempted: std::collections::BTreeSet<usize>,
}
impl PowerMemory {
    pub fn objective(&self) -> Option<GoalKind> {
        self.flight
            .or_else(|| self.approach.as_ref().map(|a| a.ramp))
            .map(GoalKind::Power)
    }
    pub fn observe_elapsed(&mut self, ctx: &Context<'_>, config: &config::Power, elapsed: u32) {
        if ctx.grounded() && self.flight.take().is_some() {
            self.bypass = None;
        }
        if !ctx.grounded()
            && let Some(approach) = &self.approach
            && approach.departed(ctx.me)
        {
            self.flight = Some(approach.ramp);
        }
        let leg = (ctx.progress.completed_laps, ctx.progress.next_checkpoint);
        if self.leg != Some(leg) {
            self.leg = Some(leg);
            self.bypass = None;
            self.attempted.clear();
            self.clear_approach();
            self.cooldown = 0;
        }
        self.remaining = self.remaining.saturating_sub(elapsed);
        self.cooldown = self.cooldown.saturating_sub(elapsed);
        self.search_in = self.search_in.saturating_sub(elapsed);
        if self.approach.is_some() && (self.flight.is_some() || self.remaining == 0) {
            self.clear_approach();
            if self.flight.is_none() {
                self.bypass = None;
            }
            self.cooldown = ticks(config.cooldown_ms, ctx.hz);
        }
    }
    pub fn goal(
        &mut self,
        ctx: &Context<'_>,
        config: &config::Power,
        route: super::navigation::RoutePlan,
        stunts: Option<&config::Stunts>,
    ) -> Option<DriveGoal> {
        let _span =
            tracing::trace_span!(target: super::diagnostics::TARGET, "power_goal").entered();
        let stunts = stunts?;
        if self.flight.is_some() {
            return Some(self.flight_goal(ctx, route.goal));
        }
        let detour = needed(ctx, config, stunts);
        // Protection maintenance uses on-route jumps proactively. Waiting for
        // the countdown to expire can leave no room to align with the ramp.
        // Large deficits still decide whether an off-route detour is justified.
        if !detour && !super::stunts::needs_power(ctx, stunts) && !maintains_protection(ctx, stunts)
        {
            self.release_reservation();
            return None;
        }
        if self.cooldown > 0 || !ctx.grounded() || (self.approach.is_none() && self.search_in > 0) {
            return None;
        }
        if self
            .approach
            .as_ref()
            .is_some_and(|a| a.passed(ctx.me.position))
        {
            self.clear_approach();
            self.bypass = None;
            self.remaining = 0;
            self.cooldown = ticks(config.cooldown_ms, ctx.hz);
            return None;
        }
        if self.approach.is_none() {
            let route_plan = route;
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
            // Align takeoff with the intended racing line, rather than carrying
            // a displaced sideways offset onto the ramp. Edge launches can have
            // an obstructed flight even when the on-route lane is clear.
            let launch = ctx
                .geometry()
                .visible_launches(
                    ctx.me,
                    f32::from(config.max_distance),
                    route_plan.goal.target.map(|v| v as f32),
                )
                .into_iter()
                .filter(|launch| !self.attempted.contains(&launch.ramp))
                .filter(|launch| {
                    super::planning::investment::worthwhile(
                        ctx,
                        launch.entry.map(|v| v as i32),
                        config.strategy,
                    )
                })
                .filter(|launch| f64::from(launch.landing.seconds) > seconds)
                .filter(|launch| {
                    let view = ctx.geometry();
                    match (
                        view.project(launch.entry, ctx.me.pose.yaw, ctx.progress),
                        view.project(launch.exit, ctx.me.pose.yaw, ctx.progress),
                    ) {
                        (Some(entry), Some(exit)) => {
                            (detour || on_route(launch, entry.center, exit.center))
                                && entry.lateral_offset.abs() <= f32::from(route_plan.corridor)
                                && exit.lateral_offset.abs() <= f32::from(route_plan.corridor)
                                && entry.distance + ctx.me.radius * 2.0 >= route.distance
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
                    a.approach_distance
                        .total_cmp(&b.approach_distance)
                        .then_with(|| (a.ramp, a.tracker).cmp(&(b.ramp, b.tracker)))
                });
            tracing::trace!(target: super::diagnostics::TARGET, selected=?launch.as_ref().map(|l| l.tracker), attempted=self.attempted.len(), "power launch result");
            let Some(launch) = launch else {
                self.search_in = ticks(100, ctx.hz);
                return None;
            };
            self.reserve(ctx, config, stunts, launch)?;
        }
        self.review_overflight(ctx, config, stunts);
        let approach = self.approach.as_mut()?;
        approach.advance(ctx);
        // Before capture an existing racing line can supply the run-up. Once
        // captured, keep one corridor/owner through the crest: switching back
        // to racing can install an obstacle detour around the selected ramp.
        if !approach.is_running() && approach.follows(ctx.me.position, route.goal) {
            return Some(route.goal);
        }
        Some(approach.goal(ctx.me, GoalKind::Power(approach.ramp), None))
    }

    fn reserve(
        &mut self,
        ctx: &Context<'_>,
        config: &config::Power,
        stunts: &config::Stunts,
        launch: super::perception::Launch,
    ) -> Option<()> {
        self.attempted.insert(launch.ramp);
        let upper_speed = ctx.me.powered_speed().max(ctx.me.speed);
        let (launch, bypass) = match exit::alternative(ctx, &launch, stunts, upper_speed) {
            Some(exit::Alternative::Overflight) => {
                self.overflight_tracker = Some(launch.tracker);
                (launch, None)
            }
            Some(exit::Alternative::Angled(angled, target)) => (angled, Some(target)),
            Some(exit::Alternative::Skip) => {
                self.search_in = ticks(100, ctx.hz);
                return None;
            }
            None => (launch, None),
        };
        self.bypass = bypass;
        self.approach = Some(Approach::new(launch, ctx.me.position));
        self.remaining = ticks(config.timeout_ms, ctx.hz);
        Some(())
    }

    fn review_overflight(
        &mut self,
        ctx: &Context<'_>,
        config: &config::Power,
        stunts: &config::Stunts,
    ) {
        let (Some(tracker), Some(approach)) = (self.overflight_tracker, self.approach.as_ref())
        else {
            return;
        };
        let [x, _, z] = approach.checkpoint().map(|axis| axis as f32);
        // Let the run-up reveal its actual pace before reconsidering the
        // overflight. Still leave room for a supported diagonal entry.
        let one_second = ctx.me.speed * crate::race::LEGACY_UPDATES_PER_SECOND;
        if !approach.is_running()
            || super::distance(ctx.me.position, [x, z]) > f64::from(one_second)
        {
            return;
        }
        self.overflight_tracker = None;
        let launch = ctx
            .geometry()
            .visible_launches(
                ctx.me,
                f32::from(config.max_distance),
                approach.entry().map(|v| v as f32),
            )
            .into_iter()
            .find(|launch| launch.tracker == tracker);
        if let Some(launch) = launch
            && let Some(exit::Alternative::Angled(angled, target)) =
                exit::alternative(ctx, &launch, stunts, ctx.me.speed)
        {
            self.approach = Some(Approach::new(angled, ctx.me.position));
            self.bypass = Some(target);
        }
    }

    fn clear_approach(&mut self) {
        self.approach = None;
        self.overflight_tracker = None;
    }

    /// A newly banked refill can satisfy this goal before its selected runway
    /// is used. Expiring protection may reconsider it on this checkpoint leg.
    fn release_reservation(&mut self) {
        if let Some(approach) = &self.approach {
            self.attempted.remove(&approach.ramp);
            self.clear_approach();
            self.bypass = None;
        }
    }
    /// Follow an already selected launch without searching for new opportunities.
    pub fn follow(&mut self, ctx: &Context<'_>, route: DriveGoal) -> Option<DriveGoal> {
        if self.flight.is_some() {
            return Some(self.flight_goal(ctx, route));
        }
        let approach = self.approach.as_mut()?;
        if approach.departed(ctx.me) {
            return Some(if ctx.grounded() {
                route
            } else {
                bypass_goal(self.bypass, approach.ramp, route)
            });
        }
        if approach.passed(ctx.me.position) {
            return None;
        }
        approach.advance(ctx);
        Some(
            if !approach.is_running() && approach.follows(ctx.me.position, route) {
                route
            } else {
                approach.goal(ctx.me, GoalKind::Power(approach.ramp), None)
            },
        )
    }
    fn flight_goal(&self, ctx: &Context<'_>, route: DriveGoal) -> DriveGoal {
        match self.flight {
            Some(ramp) if !ctx.grounded() => bypass_goal(self.bypass, ramp, route),
            _ => route,
        }
    }

    pub fn digest(&self, d: &mut Digest) {
        d.u64(self.flight.map_or(u64::MAX, |id| id as u64));
        d.u64(self.overflight_tracker.map_or(u64::MAX, |id| id as u64));
        d.flag(self.bypass.is_some());
        if let Some(target) = self.bypass {
            for coordinate in target {
                d.i32(coordinate);
            }
        }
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
        d.u32(self.search_in);
    }
}

fn bypass_goal(target: Option<[i32; 3]>, ramp: usize, route: DriveGoal) -> DriveGoal {
    target.map_or(route, |target| DriveGoal {
        kind: GoalKind::Power(ramp),
        target,
        approach: None,
        next: None,
        speed_limit: None,
    })
}

/// A top-up must use a launch lane that already contains the authored racing
/// line. The lane is footprint-inset by terrain queries; this adds no invented
/// road width or distance threshold. Larger deficits may justify leaving it.
fn on_route(launch: &super::perception::Launch, entry: [f32; 3], exit: [f32; 3]) -> bool {
    let dx = launch.exit[0] - launch.entry[0];
    let dz = launch.exit[2] - launch.entry[2];
    let length = libm::sqrtf(dx * dx + dz * dz);
    if length <= f32::EPSILON {
        return false;
    }
    [entry, exit].into_iter().all(|point| {
        let lateral =
            ((point[2] - launch.entry[2]) * dx - (point[0] - launch.entry[0]) * dz) / length;
        lateral >= launch.lateral_clearance[0] && lateral <= launch.lateral_clearance[1]
    })
}

fn maintains_protection(ctx: &Context<'_>, stunts: &config::Stunts) -> bool {
    stunts.reserve_below_ms > 0
        && ctx.me.power_reserve_seconds * 1000.0 < f32::from(super::stunts::normal_reserve_ms())
}

fn needed(ctx: &Context<'_>, config: &config::Power, stunts: &config::Stunts) -> bool {
    ctx.me.power < f32::from(config.below)
        || (stunts.reserve_below_ms > 0
            && ctx.me.power_reserve_seconds > 0.0
            && ctx.me.power_reserve_seconds * 1000.0 < f32::from(stunts.reserve_below_ms))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_captured_runway_retains_its_corridor_and_a_forward_exit() {
        use crate::ai::perception::{Launch, TrackIndex};
        let mut sim = crate::race::Simulation::default();
        sim.step([crate::input::Input::NEUTRAL; 2]);
        let snapshot = sim.snapshot();
        let mut car = sim.ai_observations()[0].clone();
        car.position = [0.0, car.wheel_offset, 0.0];
        car.pose.yaw = 0.0;
        let track = crate::race::Track::default();
        let index = TrackIndex::new(&track);
        let ctx = Context {
            planning_lead: 0,
            prediction: None,
            progress: &snapshot.cars[0].progress,
            track: &track,
            cars: &[],
            me: &car,
            hz: 120,
            index: &index,
            race: &snapshot.race,
        };
        let launch = Launch {
            ramp: 7,
            tracker: 7,
            entry: [0.0, 0.0, -3000.0],
            approach_distance: 3000.0,
            lateral_clearance: [-500.0, 500.0],
            exit: [0.0, 1000.0, -5000.0],
            origin: [0.0, 1000.0, -5000.0],
            velocity: [0.0, 100.0, -200.0],
            landing: ctx.geometry().landing(&car).unwrap(),
        };
        for target in [[0, 0, -1000], [0, 0, -10000]] {
            let route = DriveGoal {
                kind: GoalKind::Race,
                approach: Some([0; 3]),
                target,
                next: Some([0, 0, -12000]),
                speed_limit: None,
            };
            let mut memory = PowerMemory {
                approach: Some(Approach::new(launch, car.position)),
                ..Default::default()
            };
            assert!(
                memory
                    .approach
                    .as_ref()
                    .unwrap()
                    .follows(car.position, route)
            );
            let goal = memory.follow(&ctx, route).unwrap();
            assert_eq!(goal.kind, GoalKind::Power(7));
            assert_eq!(goal.approach, Some([0, 0, -3000]));
            assert_eq!(goal.target, [0, 1000, -5000]);
            assert_eq!(goal.next, Some([0, 2000, -7000]));
            assert_eq!(memory.follow(&ctx, route), Some(goal));
        }
    }
    #[test]
    fn a_refill_cancels_a_reservation_without_consuming_the_jump() {
        use crate::ai::perception::{Landing, Launch, Surface, SurfaceKind, TrackIndex};
        let mut sim = crate::race::Simulation::default();
        sim.step([crate::input::Input::NEUTRAL; 2]);
        let snapshot = sim.snapshot();
        let mut car = sim.ai_observations()[0].clone();
        car.power = 98.0;
        car.power_reserve_seconds = 100.0 / crate::race::LEGACY_UPDATES_PER_SECOND;
        let track = crate::race::Track::default();
        let index = TrackIndex::new(&track);
        let ctx = Context {
            planning_lead: 0,
            prediction: None,
            progress: &snapshot.cars[0].progress,
            track: &track,
            cars: &[],
            me: &car,
            hz: 120,
            index: &index,
            race: &snapshot.race,
        };
        let launch = Launch {
            ramp: 7,
            tracker: 7,
            entry: [0.0, 0.0, -3000.0],
            approach_distance: 3000.0,
            lateral_clearance: [-500.0, 500.0],
            exit: [0.0, 1000.0, -5000.0],
            origin: [0.0, 1000.0, -5000.0],
            velocity: [0.0, 100.0, -200.0],
            landing: Landing {
                seconds: 2.0,
                surface: Surface {
                    position: [0.0, 0.0, -10000.0],
                    normal: [0.0, 1.0, 0.0],
                    kind: SurfaceKind::Ground,
                    skid: None,
                },
                velocity: [0.0, -100.0, -200.0],
                sampling_seconds: 0.025,
            },
        };
        let stunts = config::Stunts {
            power_below: 98,
            reserve_below_ms: 2000,
            ..Default::default()
        };
        let route = super::super::navigation::RoutePlan {
            goal: super::super::navigation::goal(&ctx, &config::Racing::default()),
            corridor: 1000,
        };
        for reserved in [true, false] {
            let mut memory = PowerMemory {
                approach: reserved.then(|| Approach::new(launch, car.position)),
                attempted: [7, 8].into(),
                ..Default::default()
            };
            assert!(
                memory
                    .goal(&ctx, &config::Power::default(), route, Some(&stunts))
                    .is_none()
            );
            assert!(memory.approach.is_none());
            assert_eq!(
                memory.attempted.contains(&7),
                !reserved,
                "a canceled reservation is reusable; a completed/failed attempt stays consumed"
            );
            assert!(
                memory.attempted.contains(&8),
                "unrelated attempts stay consumed"
            );
        }
    }
    #[test]
    fn expired_protection_does_not_force_a_healthy_racer_to_detour() {
        let mut sim = crate::race::Simulation::default();
        sim.step([crate::input::Input::NEUTRAL; 2]);
        let snapshot = sim.snapshot();
        let car = sim.ai_observations()[0].clone();
        let track = crate::race::Track::default();
        let index = super::super::perception::TrackIndex::new(&track);
        let settings = config::Power {
            below: 85,
            ..Default::default()
        };
        let stunts = config::Stunts {
            reserve_below_ms: 2000,
            ..Default::default()
        };
        let check = |power, reserve| {
            let mut observation = car.clone();
            observation.power = power;
            observation.power_reserve_seconds = reserve;
            let ctx = Context {
                planning_lead: 0,
                prediction: None,
                progress: &snapshot.cars[0].progress,
                track: &track,
                cars: &[],
                me: &observation,
                hz: 120,
                index: &index,
                race: &snapshot.race,
            };
            needed(&ctx, &settings, &stunts)
        };
        assert!(!check(90.0, 0.0));
        assert!(check(90.0, 1.0), "anticipate a real expiring reserve");
        assert!(
            check(70.0, 0.0),
            "low power still warrants a deliberate jump"
        );
    }
}
