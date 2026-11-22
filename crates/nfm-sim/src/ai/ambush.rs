//! Approach -> wait -> intercept. Shared target validity stays separate from
//! pursuit admission: an ambush forecasts the target passing its chosen site.
//! Java's stage-26 M A S H E E N waits at authored locations and launches on
//! player approach. Here locations, deadlines and admission are reusable data.
//! <https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Control.java#L1639>
use super::{
    Context, DriveGoal, GoalKind, Observation,
    combat::CombatMemory,
    config::{Ambush, AmbushSite},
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
        if self.phase == Phase::Idle {
            if !self.attack.ready() || !ctx.grounded() {
                return None;
            }
            let (target, point) = choose(ctx, config)?;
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
        // An actual stopping envelope, shared through the ordinary speed-cap intent.
        let stopping_speed = libm::sqrt(
            2.0 * f64::from(ctx.me.braking().max(1.0))
                * (distance - f64::from(config.radius)).max(0.0),
        ) as i32;
        Some(DriveGoal {
            approach: None,
            target: point,
            next: None,
            speed_limit: Some(if waiting {
                0
            } else {
                u16::try_from(stopping_speed).unwrap_or(u16::MAX)
            }),
            kind: GoalKind::Ambush(id),
        })
    }
    pub fn digest(&self, d: &mut Digest) {
        match self.phase {
            Phase::Idle => d.byte(0),
            Phase::Approach { target, point } | Phase::Wait { target, point } => {
                d.byte(if matches!(self.phase, Phase::Wait { .. }) {
                    2
                } else {
                    1
                });
                d.byte(target.0);
                for axis in point {
                    d.i32(axis);
                }
            }
            Phase::Attack => d.byte(3),
        }
        d.u32(self.remaining);
        self.attack.digest(d);
    }
}
fn choose(ctx: &Context<'_>, config: &Ambush) -> Option<(PlayerId, [i32; 3])> {
    ctx.cars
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
                distance(ctx.me.position, [a[0] as f32, a[2] as f32])
                    .total_cmp(&distance(ctx.me.position, [b[0] as f32, b[2] as f32]))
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
