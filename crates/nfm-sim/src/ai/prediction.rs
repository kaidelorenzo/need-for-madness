//! Cheap deterministic motion estimates shared by tactical decisions. Times use
//! authored updates; linear motion and instantaneous powered speed are optimistic.
use super::Observation;

/// Optimistic interception under the powered-speed/momentum envelope, before
/// applying the configured horizon. Does not certify acceleration or steering.
pub(super) fn intercept_time(me: &Observation, target: &Observation) -> Option<f64> {
    let delta = [
        f64::from(target.position[0] - me.position[0]),
        f64::from(target.position[2] - me.position[2]),
    ];
    let velocity = [f64::from(target.velocity[0]), f64::from(target.velocity[2])];
    // Current power limits sustainable acceleration; existing momentum can
    // exceed that limit after a jump or collision. This remains an optimistic
    // envelope, not an acceleration/steering or collision forecast.
    let speed = f64::from(
        me.powered_speed()
            .max(libm::hypotf(me.velocity[0], me.velocity[2])),
    )
    .max(1.0);
    let a = velocity[0] * velocity[0] + velocity[1] * velocity[1] - speed * speed;
    let b = 2.0 * (delta[0] * velocity[0] + delta[1] * velocity[1]);
    let c = delta[0] * delta[0] + delta[1] * delta[1];
    if c < 1.0 {
        return Some(0.0);
    }
    if a.abs() < 1e-6 {
        return (b < -1e-6).then(|| -c / b);
    }
    let discriminant = b * b - 4.0 * a * c;
    if discriminant < 0.0 {
        return None;
    }
    let root = libm::sqrt(discriminant);
    [(-b - root) / (2.0 * a), (-b + root) / (2.0 * a)]
        .into_iter()
        .filter(|time| *time >= 0.0)
        .min_by(f64::total_cmp)
}

/// Closest linear approach to a fixed position, bounded by a source-update horizon.
pub(super) fn approach(car: &Observation, point: [i32; 3], horizon: f64) -> (f64, f64) {
    let delta = [
        f64::from(car.position[0]) - f64::from(point[0]),
        f64::from(car.position[2]) - f64::from(point[2]),
    ];
    let velocity = [f64::from(car.velocity[0]), f64::from(car.velocity[2])];
    let (time, separation) = closest_approach(delta, velocity, horizon);
    (
        time,
        libm::sqrt(separation[0] * separation[0] + separation[1] * separation[1]),
    )
}

/// Relative linear closest approach, shared by collision avoidance and ambushes.
/// Returns source-update time and the horizontal separation vector.
pub(super) fn closest_approach(
    delta: [f64; 2],
    velocity: [f64; 2],
    horizon: f64,
) -> (f64, [f64; 2]) {
    let speed2 = velocity[0] * velocity[0] + velocity[1] * velocity[1];
    let time = if speed2 > 1.0 {
        (-(delta[0] * velocity[0] + delta[1] * velocity[1]) / speed2).clamp(0.0, horizon)
    } else {
        0.0
    };
    let separation = [delta[0] + velocity[0] * time, delta[1] + velocity[1] * time];
    (time, separation)
}

/// Straight-line throttle distance over at most three seconds, starting at the
/// observed speed/power. Uses source acceleration tiers, excluding steering,
/// traction, future resource changes and collisions; not a reachability guarantee.
pub(super) fn throttle_distance(car: &Observation, updates: f64) -> f64 {
    use crate::{input::Input, legacy_physics::VehicleDynamics, race::LEGACY_UPDATES_PER_SECOND};
    let mut dynamics = VehicleDynamics {
        speed: car.speed.max(0.0),
        power: car.power,
        ..Default::default()
    };
    let mut remaining = updates.clamp(0.0, 3.0 * f64::from(LEGACY_UPDATES_PER_SECOND));
    let mut distance = 0.0;
    while remaining > f64::EPSILON {
        let dt = remaining.min(1.0);
        let before = f64::from(dynamics.speed);
        dynamics.accelerate(
            Input::from_bits(Input::UP).expect("known control"),
            car.handling,
        );
        let after = before + (f64::from(dynamics.speed) - before) * dt;
        distance += before.midpoint(after) * dt;
        dynamics.speed = after as f32;
        remaining -= dt;
    }
    distance
}
