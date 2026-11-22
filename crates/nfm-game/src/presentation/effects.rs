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
pub(super) use particles::{EffectAssets, RaceParticle, animate, prepare};
use particles::{Emitter, Kind};

#[derive(Resource, Default)]
pub(super) struct EffectObserver {
    frame: Option<u32>,
    round: u32,
    ambient_step: Option<u64>,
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
    let dust_due = due(observer.ambient_step, step, 2);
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
    for current in &race.current.cars {
        let id = usize::from(current.id.0);
        let Some(previous) = race.previous.cars.get(id) else {
            continue;
        };
        let center = super::position(current) + Vec3::Y * 0.35;
        let seed = frame ^ (u32::from(current.id.0) * 0x9e37);
        if fresh {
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
            if current.progress.repair.repairs > previous.progress.repair.repairs {
                emitter.burst(center, seed, 24, Kind::Repair);
                emitter.burst(center, seed, 1, Kind::RepairFlash);
            }
            if current.physics.is_destroyed() && !previous.physics.is_destroyed() {
                emitter.burst(center, seed, 1, Kind::Flash);
                emitter.burst(center, seed.rotate_left(13), 12, Kind::Fragment(id));
                emitter.burst(center, seed.rotate_left(5), 16, Kind::Spark);
            }
            if current.physics.wtouch && !previous.physics.wtouch {
                let landing_speed = previous.physics.motion_velocity()[1];
                if landing_speed > 30.0 {
                    wheel_burst(&mut emitter, current, seed, Kind::Dust);
                }
            }
        }
        let ambient_seed = seed
            ^ u32::try_from(step & u64::from(u32::MAX))
                .expect("masked visual seed")
                .wrapping_mul(0x85eb_ca6b);
        let velocity = current.physics.wheel_velocity_sum();
        let moving =
            Vec2::new(velocity[0], velocity[2]).length_squared() > (40.0 * 4.0_f32).powi(2);
        if dust_due && !race.is_finished() && current.physics.wtouch && moving {
            if current.physics.capsized {
                wheel_burst(&mut emitter, current, ambient_seed, Kind::Spark);
            } else if current.physics.skid != 0
                || current.physics.skid_events > previous.physics.skid_events
            {
                let kind = if current.physics.skid_surface == 0 {
                    Kind::TireSmoke
                } else {
                    Kind::Dust
                };
                wheel_burst(&mut emitter, current, ambient_seed, kind);
            } else if current.physics.skid_surface != 0 {
                wheel_burst(&mut emitter, current, ambient_seed, Kind::Dust);
            }
        }
        // Java's wall scrape sparks are independent of damage. Use the existing
        // contact observation, bounded by the same presentation cadence as dust.
        if dust_due && moving && current.touching_wall() && !current.physics.is_destroyed() {
            wheel_burst(&mut emitter, current, ambient_seed, Kind::Spark);
        }
        if fire_due && current.physics.is_destroyed() {
            emitter.burst(center, ambient_seed, 2, Kind::Smoke);
            emitter.burst(center, ambient_seed.rotate_left(11), 2, Kind::Fire);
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

fn due(previous: Option<u64>, current: u64, interval: u64) -> bool {
    previous.is_none_or(|previous| current / interval > previous / interval)
}
fn wheel_burst(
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
    for (index, (&x, &z)) in geometry.keyx.iter().zip(&geometry.keyz).enumerate() {
        let point = position + rotation * super::model_position([x, geometry.grat, z]);
        emitter.burst_moving(
            point + Vec3::Y * 0.08,
            seed.wrapping_add(u32::try_from(index).expect("four wheels") * 101),
            1,
            kind,
            drift,
        );
    }
}
