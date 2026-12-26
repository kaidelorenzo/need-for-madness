//! Procedural race effects derived from snapshots and render time.
//!
//! References: [dust/sparks](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/ContO.java#L1908),
//! [fragments/destruction](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Plane.java#L283),
//! [repair flash](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/ContO.java#L1578).
mod particles;
pub(super) mod sky;
#[cfg(test)]
mod tests;
use crate::race::Race;
use bevy::prelude::*;
use nfm_sim::race::{CarSnapshot, Track};
pub(super) use particles::{EffectAssets, RaceParticle, animate, prepare};
use particles::{Emitter, Kind};
pub(super) use particles::{puff_mesh, translucent};

#[derive(Resource, Default)]
pub(super) struct EffectObserver {
    frame: Option<u32>,
    round: u32,
    ambient_step: Option<u64>,
    observed: Vec<CarEffects>,
}

#[derive(Default)]
struct CarEffects {
    repairs: Option<u32>,
    skids: Option<u32>,
    destroyed: Option<bool>,
}
pub(super) fn emit(
    mut commands: Commands,
    race: Res<Race>,
    time: Res<Time>,
    assets: Res<EffectAssets>,
    mut observer: ResMut<EffectObserver>,
    particles: Query<Entity, With<RaceParticle>>,
) {
    let restarted = observer.round != race.current.race.restart.round;
    if restarted {
        observer.round = race.current.race.restart.round;
        observer.frame = None;
        observer.ambient_step = None;
        observer.observed.clear();
        for entity in &particles {
            commands.entity(entity).despawn();
        }
    }
    let frame = race.current.frame;
    let fresh = observer.frame.is_none_or(|seen| frame > seen);
    if fresh {
        observer.frame = Some(frame);
    }
    // Continuous dust, scrape sparks and wreck fires use presentation time,
    // including after the race stops. Never require an exact simulation modulus.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let step = (time.elapsed_secs_f64() * 30.0) as u64;
    let scrape_due = due(observer.ambient_step, step, 2);
    let driving_dust_due = due(observer.ambient_step, step, 5);
    let fire_due = due(observer.ambient_step, step, 3);
    observer.ambient_step = Some(step);
    let count = if restarted {
        0
    } else {
        particles.iter().count()
    };
    let mut emitter = Emitter {
        commands: &mut commands,
        assets: &assets,
        remaining: particles::LIMIT.saturating_sub(count),
    };
    observer
        .observed
        .resize_with(race.current.cars.len(), CarEffects::default);
    for current in &race.current.cars {
        let id = usize::from(current.id.0);
        let Some(previous) = race.previous.cars.get(id) else {
            continue;
        };
        let seed = frame ^ (u32::from(current.id.0) * 0x9e37);
        let active = !race.is_finished() && !current.physics.is_destroyed();
        let position_delta = super::physical_position(current) - super::physical_position(previous);
        #[allow(clippy::cast_precision_loss)] // Only the distance between two recent snapshots.
        let ticks = frame.saturating_sub(race.previous.frame).max(1) as f32;
        #[allow(clippy::cast_precision_loss)] // Validated simulation rates are small.
        let ticks_per_second = race.definition.tick_hz() as f32;
        let chassis_speed = position_delta.x.hypot(position_delta.z) * ticks_per_second / ticks;
        let surface = || {
            race.definition
                .track()
                .surface_skid([current.body.x, current.body.z])
        };
        if fresh {
            emit_events(
                &mut emitter,
                current,
                previous,
                race.definition.track(),
                &mut observer.observed[id],
                active.then_some(chassis_speed),
                seed,
            );
        }
        let ambient_seed = seed
            ^ u32::try_from(step & u64::from(u32::MAX))
                .expect("masked visual seed")
                .wrapping_mul(0x85eb_ca6b);
        if active && chassis_speed > 8.4 {
            if current.physics.wtouch {
                if current.physics.capsized {
                    if scrape_due {
                        wheel_puff(&mut emitter, current, ambient_seed, Kind::Spark);
                    }
                } else if driving_dust_due && matches!(surface(), 1..=4) {
                    wheel_puff(&mut emitter, current, ambient_seed, Kind::Dust);
                }
            }
            if scrape_due && let Some(contact) = current.wall_contact() {
                let point = contact_position(contact.point);
                let normal = Vec3::from_array(nfm_sim::world::velocity(contact.normal));
                emitter.burst_moving(
                    point + normal * 0.03,
                    ambient_seed,
                    3,
                    Kind::WallSpark,
                    normal * 4.0 + Vec3::Y * 4.0,
                );
            }
        }
        if fire_due && current.physics.is_destroyed() {
            let center = super::position(current) + Vec3::Y * 0.35;
            emitter.burst(center, ambient_seed, 2, Kind::Smoke);
            emitter.burst(center, ambient_seed.rotate_left(11), 2, Kind::Fire);
        }
    }
}
fn emit_events(
    emitter: &mut Emitter<'_, '_, '_>,
    current: &CarSnapshot,
    previous: &CarSnapshot,
    track: &Track,
    history: &mut CarEffects,
    active_chassis_speed: Option<f32>,
    seed: u32,
) {
    let id = usize::from(current.id.0);
    let center = super::position(current) + Vec3::Y * 0.35;
    let repaired = current.progress.repair.repairs
        > history
            .repairs
            .replace(current.progress.repair.repairs)
            .unwrap_or(previous.progress.repair.repairs);
    let skidded = current.physics.skid_events
        != history
            .skids
            .replace(current.physics.skid_events)
            .unwrap_or(previous.physics.skid_events);
    let damage = current
        .physics
        .hitmag
        .saturating_sub(previous.physics.hitmag);
    if damage > 0 {
        let count = usize::try_from((damage / 35).clamp(4, 18)).expect("positive count");
        let impact = impact_origin(previous, current).unwrap_or(center);
        emitter.burst(impact, seed, count, Kind::Spark);
        if damage >= 80 {
            emitter.burst(impact, seed.rotate_left(7), 3, Kind::Fragment(id));
        }
    }
    if repaired {
        emitter.burst(center, seed, 24, Kind::Repair);
        emitter.burst(center, seed, 1, Kind::RepairFlash);
    }
    let destroyed = current.physics.is_destroyed();
    let was_destroyed = history
        .destroyed
        .replace(destroyed)
        .unwrap_or_else(|| previous.physics.is_destroyed());
    if destroyed && !was_destroyed {
        emitter.burst(center, seed, 1, Kind::Flash);
        emitter.burst(center, seed.rotate_left(13), 12, Kind::Fragment(id));
        emitter.burst(center, seed.rotate_left(5), 16, Kind::Spark);
    }
    if let Some(chassis_speed) = active_chassis_speed
        && current.physics.wtouch
        && !current.physics.capsized
    {
        if !previous.physics.wtouch && previous.physics.motion_velocity()[1] > 30.0 {
            let kind = if track.surface_skid([current.body.x, current.body.z]) == 0 {
                Kind::TireSmoke
            } else {
                Kind::Dust
            };
            wheel_puff(emitter, current, seed, kind);
            wheel_puff(emitter, current, seed ^ 1, kind);
        } else if skidded && chassis_speed > 1.0 {
            let kind = if current.physics.skid_surface == 0 {
                Kind::TireSmoke
            } else {
                Kind::Dust
            };
            wheel_puff(emitter, current, seed, kind);
        }
    }
}

/// Damage fragments and sparks originate at the crumpled geometry, as Java's
/// per-face impacts do. Snapshot differences also handle custom car geometry;
/// a non-deforming damage event retains the ordinary chassis-center fallback.
fn impact_origin(
    previous: &nfm_sim::race::CarSnapshot,
    current: &nfm_sim::race::CarSnapshot,
) -> Option<Vec3> {
    if std::sync::Arc::ptr_eq(&previous.body.polygons, &current.body.polygons) {
        return None;
    }
    let mut sum = Vec3::ZERO;
    let mut weight = 0.0;
    for (before, after) in previous
        .body
        .polygons
        .iter()
        .zip(current.body.polygons.iter())
    {
        for (before, after) in before.vertices.iter().zip(&after.vertices) {
            let amount = (IVec3::from_array(*after).as_vec3()
                - IVec3::from_array(*before).as_vec3())
            .length();
            if amount > 0.0 {
                sum += super::model_position(*after) * amount;
                weight += amount;
            }
        }
    }
    (weight > 0.0).then(|| super::position(current) + super::rotation(current) * (sum / weight))
}

fn contact_position(point: [f32; 3]) -> Vec3 {
    let origin = super::world_position([0; 3]);
    origin + Vec3::from_array(nfm_sim::world::velocity(point)) * super::LEGACY_SCALE
}

fn due(previous: Option<u64>, current: u64, interval: u64) -> bool {
    previous.is_none_or(|previous| current / interval > previous / interval)
}
fn wheel_puff(
    emitter: &mut Emitter<'_, '_, '_>,
    car: &nfm_sim::race::CarSnapshot,
    seed: u32,
    kind: Kind,
) {
    let geometry = car.body.geometry;
    let position = super::position(car);
    let rotation = super::rotation(car);
    let [x, _, z] = car.physics.motion_velocity();
    let drift = Vec3::new(x, 0.0, -z) * (nfm_sim::race::LEGACY_UPDATES_PER_SECOND / 100.0 * 0.12);
    let wheel = (seed & 3) as usize;
    let point = position
        + rotation
            * super::model_position([geometry.keyx[wheel], geometry.grat, geometry.keyz[wheel]]);
    emitter.burst_moving(point + Vec3::Y * 0.08, seed, 1, kind, drift);
}
