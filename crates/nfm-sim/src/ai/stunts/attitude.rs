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

pub(super) fn recover(
    me: &Observation,
    pose: Upright,
    milliseconds: f64,
    normal: [f32; 3],
) -> Input {
    let [base_roll, base_pitch] = errors(me.attitude, pose);
    // Transform the support normal into the solver's raw heading frame.
    let raw_yaw = me.pose.yaw
        - if wrapped(me.attitude[1]).abs() > 90.0 {
            180.0
        } else {
            0.0
        };
    let yaw = raw_yaw.to_radians();
    let right = normal[0] * libm::cosf(yaw) - normal[2] * libm::sinf(yaw);
    let forward = -normal[0] * libm::sinf(yaw) - normal[2] * libm::cosf(yaw);
    let roll_offset = libm::asinf(right.clamp(-1.0, 1.0)).to_degrees()
        * if pose == Upright::HalfTurn { 1.0 } else { -1.0 };
    let pitch_offset = libm::atan2f(-forward, normal[1]).to_degrees();
    let roll = wrapped(base_roll + roll_offset);
    let pitch = wrapped(base_pitch + pitch_offset);
    // Approach the target within the flight time that is actually left. A
    // fixed damping horizon can leave a persistent tilt until ground contact.
    let updates =
        (milliseconds / 1000.0 * f64::from(crate::race::LEGACY_UPDATES_PER_SECOND)) as f32;

    let tolerance = updates.clamp(1.0, 5.0);
    let roll_error =
        roll - crate::ai::motion::stopping_rotation(me.angular_rate()[0], 2.0 * me.handling.airs);
    let pitch_error = pitch
        - crate::ai::motion::stopping_rotation(me.angular_rate()[1], 0.5 * me.handling.airs)
            * pitch_projection(me.attitude[0]);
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sloped_landing_targets_preserve_equivalent_upright_orientations() {
        use crate::{definition::RaceDefinition, race::Simulation, roster::PlayerCount};
        let definition = RaceDefinition::practice(PlayerCount::new(1).unwrap());
        let mut sim = Simulation::from_definition(&definition);
        let normal = [
            0.5,
            libm::cosf(30_f32.to_radians()) * libm::cosf(20_f32.to_radians()),
            libm::cosf(30_f32.to_radians()) * libm::sinf(20_f32.to_radians()),
        ];
        for (roll, pitch) in [(-30., 20.), (210., 200.)] {
            let mut state = sim.snapshot();
            let car = &mut state.cars[0];
            car.body.y = -8000.0;
            car.body.xz = 0.0;
            car.body.xy = -roll;
            car.body.zy = pitch;
            car.physics.pxy = -roll;
            car.physics.pzy = pitch;
            car.physics.lcomp = 0.0;
            car.physics.rcomp = 0.0;
            car.physics.ucomp = 0.0;
            car.physics.dcomp = 0.0;
            sim.restore(&state);
            sim.step([Input::NEUTRAL]);
            let me = &sim.ai_observations()[0];
            let input = recover(me, nearest(me.attitude), 500.0, normal);
            assert_eq!(
                input.bits(),
                Input::HANDBRAKE,
                "aligned pose ({roll},{pitch})"
            );
        }
    }
}
