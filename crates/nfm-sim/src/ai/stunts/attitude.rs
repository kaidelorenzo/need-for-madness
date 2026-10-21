//! Feedback in the solver's coupled roll/pitch axes. No vehicle state is changed.
//! Pitch/heading coupling follows [Mad.drive](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L409).
use crate::{ai::Observation, input::Input};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Upright {
    Level,
    HalfTurn,
}

fn wrapped(angle: f32) -> f32 {
    (angle + 180.0).rem_euclid(360.0) - 180.0
}

/// Both (0, 0) and (180, 180) put the wheels underneath the car.
/// Choose the nearer equivalent pose rather than commanding another half tumble.
pub(super) fn upright_errors([roll, pitch]: [f32; 2]) -> [f32; 2] {
    errors([roll, pitch], nearest([roll, pitch]))
}

pub(super) fn nearest(angles: [f32; 2]) -> Upright {
    let cost = |pose| errors(angles, pose).iter().map(|v| v * v).sum::<f32>();
    if cost(Upright::HalfTurn) < cost(Upright::Level) {
        Upright::HalfTurn
    } else {
        Upright::Level
    }
}

fn errors([roll, pitch]: [f32; 2], pose: Upright) -> [f32; 2] {
    let target = match pose {
        Upright::Level => 0.0,
        Upright::HalfTurn => 180.0,
    };
    [wrapped(target - roll), wrapped(target - pitch)]
}

pub(super) fn pitch_projection(roll: f32) -> f32 {
    libm::cosf(roll.to_radians())
}

pub(super) fn pitch_control(error: f32, roll: f32, tolerance: f32) -> u8 {
    let projection = pitch_projection(roll);
    // At a quarter roll, pitch input mostly changes yaw. Level the bank first
    // instead of steering away from the road during a landing correction.
    if projection.abs() < 0.5 {
        0
    } else if error * projection > tolerance {
        Input::DOWN
    } else if error * projection < -tolerance {
        Input::UP
    } else {
        0
    }
}

pub(super) fn recover(me: &Observation, pose: Upright, milliseconds: f64) -> Input {
    let [roll, pitch] = errors(me.attitude, pose);
    // Approach the target within the flight time that is actually left. A
    // fixed damping horizon can leave a persistent tilt until ground contact.
    let updates =
        (milliseconds / 1000.0 * f64::from(crate::race::LEGACY_UPDATES_PER_SECOND)) as f32;
    let response = (updates * 0.5).clamp(1.0, 6.0);
    let tolerance = updates.clamp(1.0, 5.0);
    let roll_error = roll - me.angular_rate[0] * response;
    let pitch_error = pitch - me.angular_rate[1] * pitch_projection(me.attitude[0]) * response;
    let steering = if roll_error > tolerance {
        Input::LEFT
    } else if roll_error < -tolerance {
        Input::RIGHT
    } else {
        0
    };
    super::input(
        Input::HANDBRAKE | steering | pitch_control(pitch_error, me.attitude[0], tolerance),
    )
}
