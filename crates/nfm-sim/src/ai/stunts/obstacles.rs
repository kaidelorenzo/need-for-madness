//! Keep a natural jump clear of solid walls using balanced pitch lift/boost.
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
        .min(f32::from(config.maneuver_ms) / 1000.0);
    if budget <= 0.0 {
        return None;
    }
    let candidate = input(Input::HANDBRAKE | Input::UP | Input::DOWN);
    for hold in [budget / 4.0, budget / 2.0, budget] {
        if let Some(projected) = view.landing_with_air_input(ctx.me, candidate, hold)
            && view.flight_is_clear(ctx.me, candidate, hold, projected.seconds, margin)
        {
            return Some(candidate);
        }
    }
    None
}
