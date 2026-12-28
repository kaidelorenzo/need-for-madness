//! Approach -> wait -> intercept. Shared target validity stays separate from
//! pursuit admission: an ambush forecasts the target passing its chosen site.
//! Java's stage-26 M A S H E E N waits at authored locations and launches on
//! player approach. Here locations, deadlines and admission are reusable data.
//! <https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Control.java#L1639>
use super::{
    Context, DriveGoal, GoalKind, Observation,
    combat::{self, CombatMemory},
    config::{Ambush, AmbushSite, TargetRule},
    distance, heading_error,
    perception::RoutePosition,
    prediction, targeting, ticks,
};
use crate::{
    digest::Digest,
    race::{LEGACY_UPDATES_PER_SECOND, PlayerId},
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    Approach {
        target: PlayerId,
        point: [i32; 3],
    },
    Wait {
        target: PlayerId,
        point: [i32; 3],
    },
    Camp {
        target: PlayerId,
        point: [i32; 3],
        trap: usize,
    },
    Attack,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct AmbushMemory {
    phase: Phase,
    remaining: u32,
    attack: CombatMemory,
}
impl AmbushMemory {
    pub fn observe_elapsed(&mut self, elapsed: u32) {
        self.remaining = self.remaining.saturating_sub(elapsed);
        self.attack.observe_elapsed(elapsed);
    }
    fn cancel(&mut self, ctx: &Context<'_>, config: &Ambush) {
        self.phase = Phase::Idle;
        self.remaining = 0;
        self.attack.cancel(&config.attack, ctx.hz);
    }
    pub fn goal(&mut self, ctx: &Context<'_>, config: &Ambush) -> Option<DriveGoal> {
        if !targeting::available(ctx, &config.attack) {
            if self.phase != Phase::Idle {
                self.cancel(ctx, config);
            }
            return None;
        }
        if self.phase == Phase::Attack {
            let goal = self.attack.goal(ctx, &config.attack);
            if goal.is_none() {
                self.phase = Phase::Idle;
            }
            return goal;
        }
        let candidates = ambush_candidates(ctx, config);
        if let Phase::Approach { target, .. } | Phase::Wait { target, .. } = self.phase
            && !candidates.iter().any(|car| car.id == target)
        {
            self.phase = Phase::Idle;
        }
        if matches!(config.site, AmbushSite::Track)
            && !ctx.track.ambush_traps.is_empty()
            && matches!(self.phase, Phase::Idle | Phase::Camp { .. })
        {
            if let Some(goal) = self.camp(ctx, config, candidates) {
                return Some(goal);
            }
            if ctx.track.ambush_spots.is_empty() {
                return None;
            }
        }
        if self.phase == Phase::Idle {
            if !self.attack.ready() || !ctx.grounded() {
                return None;
            }
            let (target, point) = choose(ctx, config, candidates)?;
            self.phase = Phase::Approach { target, point };
            self.remaining = ticks(config.setup_ms, ctx.hz);
        }
        let (Phase::Approach { target: id, point } | Phase::Wait { target: id, point }) =
            self.phase
        else {
            unreachable!("idle and attack handled above")
        };
        let target = ctx.cars.iter().find(|car| car.id == id);
        if self.remaining == 0
            || target.is_none_or(|car| !targeting::eligible(ctx, &config.attack, car))
        {
            self.cancel(ctx, config);
            return None;
        }
        let target = target?;
        let distance = distance(ctx.me.position, [point[0] as f32, point[2] as f32]);
        if matches!(self.phase, Phase::Approach { .. }) && distance <= f64::from(config.radius) {
            self.phase = Phase::Wait { target: id, point };
            self.remaining = ticks(config.wait_ms, ctx.hz);
        }
        let waiting = matches!(self.phase, Phase::Wait { .. });
        if waiting && trigger(ctx, config, target, point) {
            self.phase = Phase::Attack;
            self.attack.engage(id, &config.attack, ctx.hz);
            return self.attack.goal(ctx, &config.attack);
        }
        Some(stop_at(
            ctx,
            config,
            id,
            point,
            if waiting { 0.0 } else { distance },
        ))
    }

    fn camp(
        &mut self,
        ctx: &Context<'_>,
        config: &Ambush,
        candidates: &[Observation],
    ) -> Option<DriveGoal> {
        // Re-evaluate overlapping approach windows as the leader moves. A
        // launched attack uses CombatMemory and no longer changes sites.
        if (self.phase == Phase::Idle || config.attack.target == TargetRule::Leader)
            && self.attack.ready()
            && ctx.grounded()
        {
            self.phase =
                choose_camp(ctx, config, candidates).map_or(Phase::Idle, |(car, point, trap)| {
                    Phase::Camp {
                        target: car.id,
                        point,
                        trap,
                    }
                });
        }
        let Phase::Camp {
            target,
            point,
            trap,
        } = self.phase
        else {
            return None;
        };
        let site = &ctx.track.ambush_traps[trap];
        let launch = candidates
            .iter()
            .filter(|car| {
                car.progress == usize::from(site.launch_after)
                    && targeting::opponent(ctx, &config.attack, car)
                    && distance(car.position, site.launch_near.map(|v| v as f32))
                        <= f64::from(site.launch_radius)
                    && combat::follow(ctx, &config.attack, car).is_some()
            })
            .min_by(|a, b| targeting::rank(ctx, &config.attack, a, b));
        if let Some(car) = launch {
            self.phase = Phase::Attack;
            self.attack.engage(car.id, &config.attack, ctx.hz);
            return self.attack.goal(ctx, &config.attack);
        }
        if !candidates
            .iter()
            .any(|car| car.id == target && camp_target(ctx, config, car, trap))
        {
            self.phase = Phase::Idle;
            return None;
        }
        let distance = distance(ctx.me.position, [point[0] as f32, point[2] as f32]);
        Some(stop_at(ctx, config, target, point, distance))
    }

    pub(super) fn valid_target(
        &self,
        ctx: &Context<'_>,
        config: &Ambush,
        car: &Observation,
    ) -> bool {
        if config.attack.target == TargetRule::Leader
            && !ambush_candidates(ctx, config)
                .iter()
                .any(|candidate| candidate.id == car.id)
        {
            return false;
        }
        match self.phase {
            Phase::Camp { trap, .. } => camp_target(ctx, config, car, trap),
            _ => targeting::eligible(ctx, &config.attack, car),
        }
    }

    pub fn digest(&self, d: &mut Digest) {
        match self.phase {
            Phase::Idle => d.byte(0),
            Phase::Approach { target, point }
            | Phase::Wait { target, point }
            | Phase::Camp { target, point, .. } => {
                d.byte(match self.phase {
                    Phase::Wait { .. } => 2,
                    Phase::Camp { .. } => 4,
                    _ => 1,
                });
                d.byte(target.0);
                for axis in point {
                    d.i32(axis);
                }
                if let Phase::Camp { trap, .. } = self.phase {
                    d.u64(trap as u64);
                }
            }
            Phase::Attack => d.byte(3),
        }
        d.u32(self.remaining);
        self.attack.digest(d);
    }
}

// Select the leader before testing site feasibility. A straggler with an
// open trap window must not pull the ambusher away from the leading rival.
fn ambush_candidates<'a>(ctx: &Context<'a>, config: &Ambush) -> &'a [Observation] {
    if config.attack.target != TargetRule::Leader {
        return ctx.cars;
    }
    ctx.cars
        .iter()
        .filter(|car| targeting::opponent(ctx, &config.attack, car))
        .min_by(|a, b| targeting::rank(ctx, &config.attack, a, b))
        .map_or(&[], std::slice::from_ref)
}

fn choose_camp<'a>(
    ctx: &Context<'_>,
    config: &Ambush,
    candidates: &'a [Observation],
) -> Option<(&'a Observation, [i32; 3], usize)> {
    let mut best: Option<(&Observation, [i32; 3], usize)> = None;
    for (index, trap) in ctx.track.ambush_traps.iter().enumerate() {
        let Some(car) = candidates
            .iter()
            .filter(|car| camp_target(ctx, config, car, index))
            .min_by(|a, b| targeting::rank(ctx, &config.attack, a, b))
        else {
            continue;
        };
        if best.is_none_or(|(previous, _, old_index)| {
            if config.attack.target == TargetRule::Leader {
                // Cover a live launch first, then the closest approach lane.
                let priority = |i: usize| {
                    let site = &ctx.track.ambush_traps[i];
                    let gap = distance(car.position, site.launch_near.map(|v| v as f32));
                    let ready = car.progress == usize::from(site.launch_after)
                        && gap <= f64::from(site.launch_radius);
                    (!ready, gap)
                };
                priority(index) < priority(old_index)
            } else {
                targeting::rank(ctx, &config.attack, car, previous).is_lt()
            }
        }) && let Some(point) = supported_site(ctx, trap.position.map(|v| v as f32), true)
        {
            best = Some((car, point, index));
        }
    }
    best
}

fn camp_target(ctx: &Context<'_>, config: &Ambush, car: &Observation, index: usize) -> bool {
    let trap = &ctx.track.ambush_traps[index];
    // Setup follows the opponent's progress even when they're on another leg
    // or beyond combat range. Ordinary combat admission still applies at launch.
    targeting::opponent(ctx, &config.attack, car)
        && (usize::from(trap.setup_after)..=usize::from(trap.launch_after)).contains(&car.progress)
}

fn stop_at(
    ctx: &Context<'_>,
    config: &Ambush,
    id: PlayerId,
    point: [i32; 3],
    distance: f64,
) -> DriveGoal {
    // An actual stopping envelope, shared through the ordinary speed-cap intent.
    let stopping_speed = libm::sqrt(
        2.0 * f64::from(ctx.me.braking().max(1.0)) * (distance - f64::from(config.radius)).max(0.0),
    ) as i32;
    DriveGoal {
        approach: None,
        target: point,
        next: None,
        speed_limit: Some(u16::try_from(stopping_speed).unwrap_or(u16::MAX)),
        kind: GoalKind::Ambush(id),
    }
}
fn choose(
    ctx: &Context<'_>,
    config: &Ambush,
    candidates: &[Observation],
) -> Option<(PlayerId, [i32; 3])> {
    candidates
        .iter()
        .filter(|car| targeting::acquire(ctx, &config.attack, car))
        .filter_map(|car| site(ctx, config, car).map(|point| (car, point)))
        .min_by(|(a, _), (b, _)| targeting::rank(ctx, &config.attack, a, b))
        .map(|(car, point)| (car.id, point))
}
fn site(ctx: &Context<'_>, config: &Ambush, target: &Observation) -> Option<[i32; 3]> {
    match config.site {
        AmbushSite::Track if !ctx.track.ambush_spots.is_empty() => ctx
            .track
            .ambush_spots
            .iter()
            .filter_map(|spot| resolve_site(ctx, config, target, spot.map(|v| v as f32), true))
            .min_by(|a, b| {
                distance(target.position, [a[0] as f32, a[2] as f32])
                    .total_cmp(&distance(target.position, [b[0] as f32, b[2] as f32]))
            }),
        AmbushSite::Track => {
            let target_route = target.route?;
            // Give the bot room to pull over ahead of its own position.
            // Anchor the site to its stopping distance when the target's
            // ordinary lookahead would place it too close or behind.
            let speed = f32::max(ctx.me.speed, 0.0);
            let pull_over = (speed * speed / (2.0 * ctx.me.braking().max(1.0)) + 1000.0)
                .min(f32::from(config.attack.max_distance));
            let (route, distance) = ctx
                .me
                .route
                .filter(|here| here.distance - target_route.distance + pull_over > 6000.0)
                .map_or((target_route, 6000.0), |here| (here, pull_over));
            let position = route_site(ctx, route, distance, 500)?;
            resolve_site(ctx, config, target, position, false)
        }
        AmbushSite::Position { position } => {
            resolve_site(ctx, config, target, position.map(|v| v as f32), true)
        }
        AmbushSite::RouteAhead { distance, offset } => {
            let position = route_site(ctx, target.route?, f32::from(distance), offset)?;
            resolve_site(ctx, config, target, position, false)
        }
    }
}
fn route_site(
    ctx: &Context<'_>,
    route: RoutePosition,
    distance: f32,
    offset: i16,
) -> Option<[f32; 3]> {
    let ahead = ctx.geometry().ahead(route, distance)?;
    Some([
        ahead.position[0] - ahead.tangent[2] * f32::from(offset),
        ahead.position[1],
        ahead.position[2] + ahead.tangent[0] * f32::from(offset),
    ])
}
fn resolve_site(
    ctx: &Context<'_>,
    config: &Ambush,
    target: &Observation,
    position: [f32; 3],
    authored: bool,
) -> Option<[i32; 3]> {
    let point = supported_site(ctx, position, authored)?;
    let horizon = f64::from(config.setup_ms.saturating_add(config.wait_ms)) / 1000.0
        * f64::from(LEGACY_UPDATES_PER_SECOND);
    let (arrival, separation) = prediction::approach(target, point, horizon);
    let setup = distance(ctx.me.position, [point[0] as f32, point[2] as f32])
        / f64::from(ctx.me.max_speed().max(1.0))
        + f64::from(heading_error(ctx.me.pose, [point[0], point[2]]).unsigned_abs()) / 180.0
            * f64::from(LEGACY_UPDATES_PER_SECOND);
    let nearby =
        distance(ctx.me.position, [point[0] as f32, point[2] as f32]) <= f64::from(config.radius);
    (separation <= launch_reach(ctx, config, target) && (nearby || setup < arrival))
        .then_some(point)
}

fn supported_site(ctx: &Context<'_>, position: [f32; 3], authored: bool) -> Option<[i32; 3]> {
    // Only set up directly reachable spots on our own vertical level. This is
    // local interception, not a road-network pathfinder or bridge-level guess.
    let ceiling = if authored {
        position[1] + ctx.me.wheel_offset
    } else {
        ctx.me.position[1] + targeting::MAX_HEIGHT_GAP
    };
    let surface = ctx
        .geometry()
        .surface_below([position[0], ceiling, position[2]])?;
    if authored && (surface.position[1] - position[1]).abs() > targeting::MAX_HEIGHT_GAP {
        return None;
    }
    let point = [
        position[0],
        surface.position[1] + ctx.me.wheel_offset,
        position[2],
    ]
    .map(|v| v as i32);
    if (point[1] as f32 - ctx.me.position[1]).abs() > targeting::MAX_HEIGHT_GAP
        || ctx
            .geometry()
            .wall_clearance(ctx.me.position, point.map(|v| v as f32), ctx.me.radius)
            .is_some()
    {
        return None;
    }
    Some(point)
}
fn trigger(ctx: &Context<'_>, config: &Ambush, target: &Observation, point: [i32; 3]) -> bool {
    let horizon = f64::from(config.trigger_ms) / 1000.0 * f64::from(LEGACY_UPDATES_PER_SECOND);
    let (time, separation) = prediction::approach(target, point, horizon);
    let reach = launch_reach(ctx, config, target);
    separation <= reach
        && (time > 0.0
            || distance(ctx.me.position, [target.position[0], target.position[2]]) <= reach)
}

fn launch_reach(ctx: &Context<'_>, config: &Ambush, target: &Observation) -> f64 {
    let horizon = f64::from(config.trigger_ms) / 1000.0 * f64::from(LEGACY_UPDATES_PER_SECOND);
    f64::from(config.radius)
        + f64::from(ctx.me.radius + target.radius)
        + prediction::throttle_distance(ctx.me, horizon)
}
