//! Seek an available ring with hysteresis and a bounded detour; race rules perform the repair.
mod preparation;
use super::approach::Approach;
use super::planning::investment;
use super::{Context, DriveGoal, GoalKind, config::Repair, distance, ticks};
use crate::digest::Digest;
use preparation::Preparation;
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct RepairMemory {
    target: Option<usize>,
    requested_at: Option<u32>,
    waiting: bool,
    approach: Option<Approach>,
    remaining: u32,
    cooldown: u32,
    /// Bounded planning cadence, distinct from cooling down after an attempt.
    search_in: u32,
    repairs: u32,
    closest: i32,
    stalled: u32,
    failed: Option<Failure>,
    preparation: Option<Preparation>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Failure {
    station: usize,
    checkpoint: usize,
    lap: u8,
    power: i32,
    kind: FailureKind,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FailureKind {
    Approach,
    Flight,
}
impl Failure {
    fn needs_power(&self) -> bool {
        self.kind == FailureKind::Flight && self.power < 98
    }
}
impl RepairMemory {
    pub fn requested_at(&self) -> Option<u32> {
        self.requested_at
    }
    pub fn building_power(&self) -> bool {
        self.preparation.is_some()
    }
    pub fn objective(&self) -> Option<GoalKind> {
        self.target
            .or_else(|| self.preparation.as_ref().map(|p| p.station))
            .map(GoalKind::Repair)
    }
    #[cfg(test)]
    pub fn observe(&mut self, ctx: &Context<'_>, config: &Repair) {
        let distance = self.target.map(|index| {
            let target = self.approach.as_ref().map_or_else(
                || crate::world::position(ctx.track.repairs[index].position),
                Approach::checkpoint,
            );
            f64::from(separation(ctx, target))
        });
        self.observe_elapsed(ctx, config, 1, distance);
    }
    pub fn observe_elapsed(
        &mut self,
        ctx: &Context<'_>,
        config: &Repair,
        elapsed: u32,
        route_distance: Option<f64>,
    ) {
        if ctx.active()
            && ctx.me.damage >= config.damage_percent
            && ctx.progress.repair.remaining != Some(0)
        {
            self.requested_at.get_or_insert(ctx.progress.elapsed_ticks);
        } else {
            self.requested_at = None;
        }
        // The bounded attempt is the committed run-up/flight. Alignment travel
        // has its own monotonically improving route-distance guard; it
        // must not spend the flight window before the car reaches the runway.
        if !self.waiting && self.approach.as_ref().is_none_or(Approach::is_running) {
            self.remaining = self.remaining.saturating_sub(elapsed);
        }
        self.cooldown = self.cooldown.saturating_sub(elapsed);
        self.search_in = self.search_in.saturating_sub(elapsed);
        if let Some(index) = self.target.filter(|_| !self.waiting) {
            let target = self.approach.as_ref().map_or_else(
                || crate::world::position(ctx.track.repairs[index].position),
                Approach::checkpoint,
            );
            let distance = if self.approach.as_ref().is_some_and(|a| !a.is_running()) {
                // Without an owned driving route (e.g. a brief unsupported
                // interval), do not mix direct distance into a detour's score.
                route_distance
            } else {
                Some(f64::from(separation(ctx, target)))
            };
            if let Some(distance) = distance.map(|v| v as i32)
                && distance < self.closest - (ctx.me.radius * 0.5) as i32
            {
                self.closest = distance;
                self.stalled = 0;
            } else {
                self.stalled = self.stalled.saturating_add(elapsed);
            }
        }
        if self.failed.as_ref().is_some_and(|failed| {
            (!failed.needs_power()
                && (failed.checkpoint != ctx.progress.next_checkpoint
                    || failed.lap != ctx.progress.completed_laps))
                || (ctx.me.power > failed.power as f32
                    && ctx.me.power >= (failed.power + 5).min(98) as f32)
        }) {
            self.failed = None;
            self.cooldown = 0;
            self.search_in = 0;
        }
        if self.repairs != ctx.progress.repair.repairs {
            self.preparation = None;
            self.requested_at = None;
            self.repairs = ctx.progress.repair.repairs;
            self.target = None;
            self.approach = None;
            self.failed = None;
            self.cooldown = ticks(config.cooldown_ms, ctx.hz);
        }
    }
    fn goal(&mut self, ctx: &Context<'_>, config: &Repair, urgent: bool) -> Option<DriveGoal> {
        if self.cooldown > 0 && ctx.grounded() {
            return None;
        }
        if ctx.progress.repair.remaining == Some(0) || ctx.me.damage == 0 {
            self.target = None;
            return None;
        }
        // Finish the spatial launch phase before classifying a passed runway
        // as a miss. The final wheel/settling contact can still be latched at
        // the crest; requiring an unsupported tick drops the repair one update
        // before a perfectly usable takeoff.
        if self.approach.as_ref().is_some_and(|a| a.departed(ctx.me)) {
            self.approach = None;
            self.stalled = 0;
            self.closest = i32::MAX;
        }
        let shortfall = self.height_shortfall(ctx);
        if shortfall || self.attempt_expired(ctx, config) {
            self.abandon(
                ctx,
                config,
                if shortfall {
                    FailureKind::Flight
                } else {
                    FailureKind::Approach
                },
            );
            return None;
        }
        if self.target.is_none() {
            if ctx.grounded() && self.search_in > 0 {
                return None;
            }
            if ctx.me.damage < config.damage_percent {
                return None;
            }
            let candidate = (0..ctx.track.repairs.len())
                .filter_map(|index| {
                    if ctx.progress.repair.last_station == Some(index)
                        || self.failed.as_ref().is_some_and(|f| f.station == index)
                    {
                        return None;
                    }
                    let position = crate::world::position(ctx.track.repairs[index].position);
                    let distance =
                        distance(ctx.me.position, [position[0] as f32, position[2] as f32]);
                    if reachable(ctx, position, config) {
                        // This is an approach-search radius, not an airborne
                        // reach limit. Flight admission has its own deadline.
                        if ctx.grounded() && distance > f64::from(config.max_distance) {
                            return None;
                        }
                        return opportunity(ctx, position, config, urgent)
                            .then_some((index, None, distance));
                    }
                    if !ctx.grounded() {
                        return None;
                    }
                    let launch = repair_launch(ctx, position, config)?;
                    if !opportunity(ctx, launch.entry.map(|v| v as i32), config, urgent) {
                        return None;
                    }
                    let cost = f64::from(launch.approach_distance);
                    Some((index, Some(Approach::new(launch, ctx.me.position)), cost))
                })
                .min_by(|a, b| a.2.total_cmp(&b.2).then(a.0.cmp(&b.0)));
            let Some((index, approach, _)) = candidate else {
                // No plan is not a failed attempt. Re-evaluate moving ground
                // opportunities at 10 Hz; airborne interception remains tick-local.
                // In particular, an unsuccessful airborne query must not start
                // another full cooldown on every tick before landing.
                self.search_in = ticks(100, ctx.hz);
                return None;
            };
            self.begin_attempt(ctx, config, index, approach);
        }
        if let Some(approach) = &mut self.approach
            && approach.advance(ctx)
        {
            self.stalled = 0;
            self.closest = i32::MAX;
        }
        let index = self.target?;
        Some(self.approach.as_ref().map_or_else(
            || DriveGoal {
                approach: None,
                target: crate::world::position(ctx.track.repairs[index].position),
                next: None,
                speed_limit: None,
                kind: GoalKind::Repair(index),
            },
            |approach| {
                approach.goal(
                    ctx.me,
                    GoalKind::Repair(index),
                    Some(crate::world::position(ctx.track.repairs[index].position)),
                )
            },
        ))
    }
    fn begin_attempt(
        &mut self,
        ctx: &Context<'_>,
        config: &Repair,
        index: usize,
        approach: Option<Approach>,
    ) {
        self.search_in = 0;
        self.target = Some(index);
        self.approach = approach;
        self.remaining = ticks(config.timeout_ms, ctx.hz);
        self.stalled = 0;
        // The controller selects obstacle corners after goal admission.
        // Seed alignment progress from that first route, not its chord.
        self.closest = if self.approach.is_some() {
            i32::MAX
        } else {
            separation(
                ctx,
                crate::world::position(ctx.track.repairs[index].position),
            ) as i32
        };
    }
    /// Fast spatial handoff within an admitted repair; no candidate search.
    pub fn follow(&mut self, ctx: &Context<'_>) -> Option<DriveGoal> {
        let index = self.target?;
        if ctx.me.damage == 0 {
            return None;
        }
        if self.approach.as_ref().is_some_and(|a| a.departed(ctx.me)) {
            self.approach = None;
            self.stalled = 0;
            self.closest = i32::MAX;
        }
        if let Some(approach) = &mut self.approach {
            if approach.passed(ctx.me.position) {
                return None;
            }
            if approach.advance(ctx) {
                self.stalled = 0;
                self.closest = i32::MAX;
            }
        }
        let destination = crate::world::position(ctx.track.repairs.get(index)?.position);
        Some(self.approach.as_ref().map_or(
            DriveGoal {
                approach: None,
                target: destination,
                next: None,
                speed_limit: None,
                kind: GoalKind::Repair(index),
            },
            |a| a.goal(ctx.me, GoalKind::Repair(index), Some(destination)),
        ))
    }
    fn attempt_expired(&self, ctx: &Context<'_>, config: &Repair) -> bool {
        self.target.is_some()
            && (self.remaining == 0
                || self.stalled >= ticks(config.no_progress_ms, ctx.hz)
                || (ctx.grounded()
                    && self
                        .approach
                        .as_ref()
                        .is_some_and(|a| a.passed(ctx.me.position))))
    }
    fn abandon(&mut self, ctx: &Context<'_>, config: &Repair, kind: FailureKind) {
        self.approach = None;
        self.failed = self.target.take().map(|station| Failure {
            station,
            checkpoint: ctx.progress.next_checkpoint,
            lap: ctx.progress.completed_laps,
            power: ctx.me.power.clamp(0.0, 98.0) as i32,
            kind,
        });
        self.cooldown = ticks(config.cooldown_ms, ctx.hz);
    }
    /// A demonstrated vertical miss changes a capability assumption. Merely
    /// reaching another checkpoint does not make that same low-power flight
    /// stronger; the repair may instead own a real power-building task.
    fn height_shortfall(&self, ctx: &Context<'_>) -> bool {
        if self.waiting || self.approach.is_some() || ctx.grounded() {
            return false;
        }
        let Some(station) = self.target.and_then(|i| ctx.track.repairs.get(i)) else {
            return false;
        };
        let target = crate::world::position(station.position);
        let axis = if station.rotated { 0 } else { 2 };
        let offset = ctx.me.position[axis] - target[axis] as f32;
        offset.abs() >= 200.0
            && offset * ctx.me.velocity[axis] > 0.0
            && ctx.me.position[1] < target[1] as f32
            && !crate::rules::inside_repair_at(
                [
                    station.position[0] as f32,
                    250.0 - ctx.me.position[1],
                    station.position[2] as f32,
                ],
                station,
            )
    }
    pub fn digest(&self, d: &mut Digest) {
        d.u32(self.requested_at.unwrap_or(u32::MAX));
        d.flag(self.waiting);
        d.flag(self.preparation.is_some());
        if let Some(p) = &self.preparation {
            d.u64(p.station as u64);
            d.u32(p.starting_power);
        }
        d.u64(self.target.map_or(u64::MAX, |i| i as u64));
        d.flag(self.approach.is_some());
        if let Some(a) = &self.approach {
            a.digest(d);
        }
        d.u32(self.remaining);
        d.u32(self.cooldown);
        d.u32(self.search_in);
        d.u32(self.repairs);
        d.i32(self.closest);
        d.u32(self.stalled);
        if let Some(failed) = &self.failed {
            d.flag(true);
            d.u64(failed.station as u64);
            d.u64(failed.checkpoint as u64);
            d.byte(failed.lap);
            d.i32(failed.power);
            d.byte(match failed.kind {
                FailureKind::Approach => 0,
                FailureKind::Flight => 1,
            });
        } else {
            d.flag(false);
        }
    }
}

/// A damaged car that cannot match the pace of nearby stronger rivals has
/// less opportunity to wait for a convenient repair along the racing line.
fn urgent(ctx: &Context<'_>, config: &Repair) -> bool {
    if ctx.me.damage >= config.urgent_damage_percent {
        return true;
    }
    if ctx.me.damage < config.damage_percent {
        return false;
    }
    let own_speed = ctx.me.powered_speed();
    ctx.cars.iter().any(|car| {
        car.id != ctx.me.id
            && car.active
            && car.power > ctx.me.power
            && (car.position[1] - ctx.me.position[1]).abs() < super::targeting::MAX_HEIGHT_GAP
            && distance(ctx.me.position, [car.position[0], car.position[2]])
                <= f64::from(config.opportunity_radius)
            && !super::targeting::favorable_exchange(ctx.me, car)
            && car.powered_speed() > own_speed
    })
}

fn opportunity(ctx: &Context<'_>, entry: [i32; 3], config: &Repair, urgent: bool) -> bool {
    if !investment::worthwhile(ctx, entry, config.strategy) {
        return false;
    }
    if !ctx.grounded() || urgent {
        return true;
    }
    let view = ctx.geometry();
    let nearby = distance(ctx.me.position, [entry[0] as f32, entry[2] as f32])
        <= f64::from(config.opportunity_radius);
    if nearby {
        return view
            .ground_route(ctx.me.position, entry.map(|v| v as f32), ctx.me.radius)
            .is_ok();
    }
    // An upcoming approach on this checkpoint leg is an opportunity to plan,
    // not permission to cut across the track to it now.
    let (Some(route), Some(at)) = (
        ctx.me.route,
        view.project(entry.map(|v| v as f32), ctx.me.pose.yaw, ctx.progress),
    ) else {
        return false;
    };
    at.distance > route.distance
        && at.distance <= route.distance + route.distance_to_gate
        && at.lateral_offset.abs() <= f32::from(config.opportunity_radius)
}

fn separation(ctx: &Context<'_>, target: [i32; 3]) -> f32 {
    libm::sqrtf(
        ctx.me
            .position
            .iter()
            .zip(target)
            .map(|(a, b)| (a - b as f32) * (a - b as f32))
            .sum(),
    )
}

fn reachable(ctx: &Context<'_>, target: [i32; 3], config: &Repair) -> bool {
    if ctx.grounded() {
        // An elevated ring needs a launch approach, not circling underneath it.
        return (target[1] as f32 - ctx.me.position[1]).abs() < 500.0;
    }
    interception(ctx, ctx.me, target, config)
}

/// Input changes the landing deadline as well as the path. A neutral-flight
/// horizon must not reject a ring reachable by sustained balanced lift/boost.
fn interception(
    ctx: &Context<'_>,
    car: &super::Observation,
    target: [i32; 3],
    config: &Repair,
) -> bool {
    let budget = f32::from(config.timeout_ms) / 1000.0;
    [0, crate::input::Input::UP | crate::input::Input::DOWN]
        .into_iter()
        .any(|buttons| {
            if buttons != 0
                && !matches!(
                    car.aerial_control,
                    crate::air_control::AerialControl::Ready
                        | crate::air_control::AerialControl::Trick
                )
            {
                return false;
            }
            let input = super::input(crate::input::Input::HANDBRAKE | buttons);
            let hold = if buttons == 0 { 0.0 } else { budget };
            let Some(landing) = ctx.geometry().landing_with_air_input(car, input, hold) else {
                return false;
            };
            ctx.track
                .repairs
                .iter()
                .filter(|station| crate::world::position(station.position) == target)
                .any(|station| {
                    car.repair_approach(station, input, hold, landing.seconds.min(budget))
                        .is_some_and(|hit| {
                            hit.seconds <= f32::EPSILON
                                || ctx.geometry().flight_is_clear(
                                    car,
                                    input,
                                    hold.min(hit.seconds),
                                    hit.seconds,
                                    car.radius.max(car.wheel_offset),
                                )
                        })
                })
        })
}

fn repair_launch(
    ctx: &Context<'_>,
    target: [i32; 3],
    config: &Repair,
) -> Option<super::perception::Launch> {
    if let Some(launch) = repair_launch_with(ctx, ctx.me, target, config) {
        return Some(launch);
    }
    let mut run_up = ctx.me.clone();
    run_up.speed = run_up.powered_speed().max(run_up.speed);
    repair_launch_with(ctx, &run_up, target, config)
}
fn repair_launch_with(
    ctx: &Context<'_>,
    car: &super::Observation,
    target: [i32; 3],
    config: &Repair,
) -> Option<super::perception::Launch> {
    ctx.geometry()
        .launch_candidates(
            car,
            f32::from(config.max_distance),
            target.map(|v| v as f32),
        )
        .into_iter()
        // The ramp can be nearby while its usable staging entry is far away
        // (especially when turning around at high speed). Bound the approach
        // we actually intend to drive, not only the ramp's collision volume.
        .filter(|launch| launch.approach_distance <= f32::from(config.max_distance))
        .filter(|launch| {
            let mut airborne = car.clone();
            airborne.aerial_control = crate::air_control::AerialControl::Ready;
            airborne.position = launch.origin;
            airborne.velocity = launch.velocity;
            airborne.pose.position = launch.origin;
            airborne.pose.yaw = libm::atan2f(-launch.velocity[0], -launch.velocity[2]).to_degrees();
            airborne.attitude = [
                0.0,
                libm::atan2f(
                    launch.velocity[1],
                    launch.velocity[0].hypot(launch.velocity[2]),
                )
                .to_degrees(),
            ];
            interception(ctx, &airborne, target, config)
        })
        .min_by(|a, b| {
            // Both flights have qualified. Prefer the nearest usable run-up;
            // driving owns obstacle detours to the chosen target.
            a.approach_distance
                .total_cmp(&b.approach_distance)
                .then_with(|| {
                    distance(a.origin, [target[0] as f32, target[2] as f32])
                        .total_cmp(&distance(b.origin, [target[0] as f32, target[2] as f32]))
                })
                .then(a.tracker.cmp(&b.tracker))
        })
}

#[cfg(test)]
mod tests;
