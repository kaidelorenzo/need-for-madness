//! Keep a natural jump clear of solid walls using pitch lift/boost.
//! No ground jump, extra impulse, attitude teleport or full-pose rollout.
use super::super::{Context, config::Stunts, input};
use crate::input::Input;

pub(super) fn control(
    ctx: &Context<'_>,
    config: &Stunts,
    landing: super::super::perception::Landing,
) -> Option<Input> {
    let view = ctx.geometry();
    let margin = ctx.me.radius.max(ctx.me.wheel_offset);
    if view.flight_is_clear(ctx.me, Input::NEUTRAL, 0.0, landing.seconds, margin) {
        return None;
    }
    let budget = (landing.seconds - f32::from(config.landing_margin_ms) / 1000.0)
        .min(f32::from(config.max_maneuver_ms) / 1000.0);
    if budget <= 0.0 {
        return None;
    }
    // Try balanced movement first. Individual directions also pitch the car;
    // keep their fixed-pose forecast brief and let attitude feedback reassess.
    for buttons in [Input::UP | Input::DOWN, Input::UP, Input::DOWN] {
        let candidate = input(Input::HANDBRAKE | buttons);
        let duration = if buttons == Input::UP | Input::DOWN {
            budget
        } else {
            budget.min(0.1)
        };
        for hold in [duration / 4.0, duration / 2.0, duration] {
            if let Some(projected) = view.landing_with_air_input(ctx.me, candidate, hold)
                && view.flight_is_clear(ctx.me, candidate, hold, projected.seconds, margin)
            {
                return Some(candidate);
            }
        }
    }
    None
}
