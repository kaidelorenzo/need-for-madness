//! Shared engagement admission and deterministic opportunity ranking. These are
//! policy estimates, not collision forecasts or permission to skip checkpoints.
use super::{
    Context, Observation,
    config::{Combat, TargetGroup, TargetRule},
    distance, heading_error, prediction,
};
use crate::race::LEGACY_UPDATES_PER_SECOND;

pub(super) const MAX_HEIGHT_GAP: f32 = 600.0;

pub(super) fn available(ctx: &Context<'_>, config: &Combat) -> bool {
    ctx.me.power >= f32::from(config.min_power) && ctx.me.damage <= config.max_damage
}
pub(super) fn opponent(ctx: &Context<'_>, config: &Combat, car: &Observation) -> bool {
    car.id != ctx.me.id
        && car.active
        && (config.target_group != TargetGroup::Humans || car.human)
        && config.target_player.is_none_or(|id| car.id.0 == id)
}

pub(super) fn eligible(ctx: &Context<'_>, config: &Combat, car: &Observation) -> bool {
    in_reach(ctx, config, car) && viable_exchange(ctx, config, car, false)
}

pub(super) fn viable_exchange(
    ctx: &Context<'_>,
    config: &Combat,
    car: &Observation,
    starting: bool,
) -> bool {
    // A committed exchange can spend its configured damage budget without
    // cancelling after each small scratch.
    let damage = if starting { ctx.me.damage } else { 0 };
    !config.target.evaluates_exchange() || exchange_with_damage(ctx.me, car, damage)
}

pub(super) fn in_reach(ctx: &Context<'_>, config: &Combat, car: &Observation) -> bool {
    opponent(ctx, config, car)
        && (car.position[1] - ctx.me.position[1]).abs() < MAX_HEIGHT_GAP
        && distance(ctx.me.position, [car.position[0], car.position[2]])
            <= f64::from(config.max_distance)
        && (config.target != TargetRule::RaceThreat || race_threat(ctx, car))
}

/// Same scalar comparison used to assign authority when a car pair first overlaps.
pub(super) fn contact_momentum(car: &Observation) -> f32 {
    (car.power * car.speed * car.handling.moment).abs()
}

/// A symmetric exchange estimate, not a collision forecast: remaining damage
/// capacity divided by received-damage multiplier, times outgoing push strength.
/// Opportunistic policies should not deliberately trade a fragile car for a
/// healthy heavy opponent. The same opponent can become worthwhile when damaged.
/// Cross multiplication also handles custom zero damage multipliers finitely.
pub(super) fn favorable_exchange(me: &Observation, other: &Observation) -> bool {
    exchange_with_damage(me, other, me.damage)
}
fn exchange_with_damage(me: &Observation, other: &Observation, own_damage: u8) -> bool {
    let capacity = |car: &Observation, damage: u8| {
        f64::from(car.handling.maxmag)
            * f64::from(100 - damage.min(100))
            * f64::from(car.handling.moment)
            * f64::from(car.handling.push).abs()
    };
    capacity(me, own_damage) * f64::from(other.handling.dammult)
        >= capacity(other, other.damage) * f64::from(me.handling.dammult)
}

/// An admission estimate for a new pursuit. A committed attack or ambush has
/// its own duration/progress bounds; a disappearing point-interception root
/// must not invalidate a nearby passing target before its launch decision.
pub(super) fn interceptible(ctx: &Context<'_>, config: &Combat, car: &Observation) -> bool {
    match prediction::intercept_time(ctx.me, car) {
        Some(time) => config.max_intercept_ms.is_none_or(|limit| {
            time / f64::from(LEGACY_UPDATES_PER_SECOND) * 1000.0 <= f64::from(limit)
        }),
        None => config.max_intercept_ms.is_none() && !config.target.evaluates_exchange(),
    }
}
pub(super) fn acquire(ctx: &Context<'_>, config: &Combat, car: &Observation) -> bool {
    in_reach(ctx, config, car)
        && viable_exchange(ctx, config, car, true)
        && can_start(ctx, config, car)
}

pub(super) fn can_start(ctx: &Context<'_>, config: &Combat, car: &Observation) -> bool {
    heading_error(
        ctx.me.pose,
        [car.position[0] as i32, car.position[2] as i32],
    )
    .unsigned_abs()
        <= u32::from(config.attack_angle)
        && config.start_gap.as_ref().is_none_or(|range| {
            ctx.route_gap(car.id).is_some_and(|gap| {
                range.min.is_none_or(|min| gap >= min as f32)
                    && range.max.is_none_or(|max| gap <= max as f32)
            })
        })
}
pub(super) fn rank(
    ctx: &Context<'_>,
    config: &Combat,
    a: &Observation,
    b: &Observation,
) -> std::cmp::Ordering {
    let score = match config.target {
        TargetRule::Nearest => distance(ctx.me.position, [a.position[0], a.position[2]])
            .total_cmp(&distance(ctx.me.position, [b.position[0], b.position[2]])),
        TargetRule::Leader => leader_order(ctx, a, b),
        TargetRule::RaceThreat => leader_order(ctx, a, b)
            .then_with(|| opportunity(ctx, a).total_cmp(&opportunity(ctx, b))),
        TargetRule::Finish => {
            // Prioritize a finishing blow without chasing every scratched car.
            let priority = |car: &Observation| car.damage >= 60;
            priority(b).cmp(&priority(a)).then_with(|| {
                let cost = |car: &Observation| opportunity(ctx, car) - f64::from(car.damage) / 50.0;
                cost(a).total_cmp(&cost(b))
            })
        }
        TargetRule::Weakest => b.damage.cmp(&a.damage),
        TargetRule::Opportunity => opportunity(ctx, a).total_cmp(&opportunity(ctx, b)),
    };
    let preference = if config.target_group == TargetGroup::PreferHumans {
        b.human.cmp(&a.human)
    } else {
        std::cmp::Ordering::Equal
    };
    preference.then(score).then(a.id.cmp(&b.id))
}
fn opportunity(ctx: &Context<'_>, car: &Observation) -> f64 {
    let travel = prediction::intercept_time(ctx.me, car).unwrap_or(f64::INFINITY)
        / f64::from(LEGACY_UPDATES_PER_SECOND);
    let turn = heading_error(
        ctx.me.pose,
        [car.position[0] as i32, car.position[2] as i32],
    )
    .unsigned_abs();
    // One second for a half-turn is a ranking penalty, not a steering simulation.
    travel + f64::from(turn) / 180.0
}

fn leader_order(ctx: &Context<'_>, a: &Observation, b: &Observation) -> std::cmp::Ordering {
    let rank = |id| {
        ctx.standings()
            .iter()
            .position(|player| *player == id)
            .unwrap_or(usize::MAX)
    };
    rank(a.id).cmp(&rank(b.id)).then_with(|| {
        b.progress
            .cmp(&a.progress)
            .then(a.checkpoint_distance.total_cmp(&b.checkpoint_distance))
    })
}

/// Opportunistic contact should advance the current checkpoint leg. A final
/// rival ahead changes the winning route: wasting them can end the race.
fn race_threat(ctx: &Context<'_>, car: &Observation) -> bool {
    let ahead = ctx.me.route.zip(car.route).map_or_else(
        || {
            car.progress > ctx.me.progress
                || (car.progress == ctx.me.progress
                    && car.checkpoint_distance < ctx.me.checkpoint_distance)
        },
        |(here, target)| target.distance > here.distance,
    );
    if !ahead {
        return false;
    }
    if !ctx
        .cars
        .iter()
        .any(|other| other.active && other.id != ctx.me.id && other.id != car.id)
    {
        return true;
    }
    let (Some(here), Some(target)) = (
        ctx.me.route,
        ctx.geometry()
            .project(car.position, ctx.me.pose.yaw, ctx.progress),
    ) else {
        return false;
    };
    // This is contact reach around the racing path, not permission to roam the
    // entire road corridor. An already displaced car may improve its offset.
    target.distance > here.distance
        && target.distance <= here.distance + here.distance_to_gate
        && target.lateral_offset.abs() <= here.lateral_offset.abs().max(ctx.me.radius + car.radius)
}
