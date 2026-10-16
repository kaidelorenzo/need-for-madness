//! Translate any navigation/combat/repair intent into the same vehicle controls.
use super::{Context, DriveGoal, config::Driving, distance, heading_error, input};
use crate::input::Input;
pub(super) fn control(ctx: &Context<'_>, config: &Driving, goal: DriveGoal) -> Input {
    let target = [goal.target[0], goal.target[2]];
    let error = heading_error(ctx.me.pose, target);
    let limit = if error.unsigned_abs() > u32::from(config.corner_angle)
        || distance(ctx.me.position, target) < f64::from(config.slow_distance)
    {
        config.corner_speed
    } else {
        config.cruise_speed
    };
    let throttle = if ctx.me.speed > f32::from(limit) {
        Input::DOWN
    } else {
        Input::UP
    };
    let steering = if error > i32::from(config.steering_deadzone) {
        Input::LEFT
    } else if error < -i32::from(config.steering_deadzone) {
        Input::RIGHT
    } else {
        0
    };
    input(throttle | steering)
}
