//! Goal-independent control synthesis. Planners refine one intent before input arbitration.
use super::{Context, DriveGoal, config::Driving, heading_error, input, planning};
use crate::input::Input;

pub(super) fn control(ctx: &Context<'_>, config: &Driving, goal: DriveGoal) -> Input {
    if !ctx.grounded() {
        return Input::NEUTRAL;
    }
    let mut plan = planning::Plan::new(ctx, config, goal);
    for policy in &config.policies {
        planning::apply(ctx, config, goal, policy, &mut plan);
    }
    let error = heading_error(ctx.me.pose, plan.target);
    let steering = if error > i32::from(config.steering_deadzone) {
        Input::LEFT
    } else if error < -i32::from(config.steering_deadzone) {
        Input::RIGHT
    } else {
        0
    };
    let throttle = if ctx.me.speed > plan.speed + 3.0 {
        Input::DOWN
    } else if ctx.me.speed < plan.speed - 3.0 {
        Input::UP
    } else {
        0
    };
    input(throttle | steering | if plan.handbrake { Input::HANDBRAKE } else { 0 })
}
