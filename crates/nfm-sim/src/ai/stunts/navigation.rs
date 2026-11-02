//! Mad.drive's left/right trick inputs translate the chassis as well as rolling it.
//! Predict that authored displacement to choose a useful complete roll, not a yaw teleport.
//! Source: <https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/Mad.java#L409>
use super::super::{
    Context, DriveGoal, GoalKind,
    config::{Maneuver, Stunts},
    perception::Landing,
};
use crate::input::Input;
pub(super) fn maneuver(
    ctx: &Context<'_>,
    config: &Stunts,
    goal: Option<DriveGoal>,
    landing: Landing,
) -> Option<Maneuver> {
    let goal = goal?;
    if matches!(goal.kind, GoalKind::Repair(_)) {
        // A ring is a point interception, not a reason to begin a full roll.
        return None;
    }
    let target = if goal.kind == GoalKind::Race {
        ctx.geometry()
            .project(landing.surface.position, ctx.me.pose.yaw, ctx.progress)?
            .center
    } else {
        goal.target.map(|v| v as f32)
    };
    let yaw = ctx.me.pose.yaw.to_radians();
    let error = (landing.surface.position[0] - target[0]) * libm::cosf(yaw)
        - (landing.surface.position[2] - target[2]) * libm::sinf(yaw);
    // The chassis radius provides a useful dead band, independent of tick rate.
    if error.abs() < 2.0 * ctx.me.radius {
        return None;
    }
    config
        .maneuvers
        .iter()
        .copied()
        .filter_map(|maneuver| {
            if !maneuver.roll() || maneuver.tabletop() {
                return None;
            }
            let direction = -maneuver.direction() as f32;
            let powered = crate::ai::motion::maneuver(
                ctx.me,
                ctx.hz,
                maneuver,
                360.0,
                config.max_maneuver_ms,
            )?
            .input_seconds;
            let shift = ctx.me.handling.airc as f32
                * crate::race::LEGACY_UPDATES_PER_SECOND
                * powered as f32;
            let after = (error + direction * shift).abs();
            (after < error.abs()).then_some((maneuver, after))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(maneuver, _)| maneuver)
}

/// Compare brief pitch holds with the existing control. Up+Down can
/// provide lift and (without lateral input) forward translation while their
/// pitch rates balance. Never replace a requested pitch/landing correction.
pub(super) fn assist(
    ctx: &Context<'_>,
    config: &Stunts,
    goal: Option<DriveGoal>,
    landing: Option<Landing>,
    control: Input,
) -> Input {
    let Some(goal) = goal else { return control };
    let Some(landing) = landing else {
        return control;
    };
    if control.bits() & (Input::UP | Input::DOWN | Input::LEFT | Input::RIGHT) != 0
        || super::attitude::upright_errors(ctx.me.attitude)
            .iter()
            .any(|v| v.abs() > 15.0)
        || ctx.me.angular_rate().iter().any(|v| v.abs() > 0.5)
    {
        return control;
    }
    let hold = (landing.seconds - f32::from(config.landing_margin_ms) / 1000.0).min(0.25);
    if hold <= 0.0 {
        return control;
    }
    if matches!(goal.kind, GoalKind::Repair(_)) {
        return intercept(ctx, goal, control, hold.min(0.1), landing.seconds);
    }
    let view = ctx.geometry();
    let Some(mut best_landing) = view.landing_with_air_input(ctx.me, control, hold) else {
        return control;
    };
    let mut best = control;
    for buttons in [Input::UP | Input::DOWN, Input::UP, Input::DOWN] {
        let candidate = super::input(control.bits() | buttons);
        // Single directions rotate pitch as well as translating the chassis.
        let duration = if buttons == Input::UP | Input::DOWN {
            hold
        } else {
            hold.min(0.1)
        };
        if let Some(projected) = view.landing_with_air_input(ctx.me, candidate, duration)
            && improves(ctx, goal, best_landing, projected)
            && view.flight_is_clear(
                ctx.me,
                candidate,
                duration,
                projected.seconds,
                ctx.me.radius.max(ctx.me.wheel_offset),
            )
        {
            best = candidate;
            best_landing = projected;
        }
    }
    best
}

/// Short coupled-physics corrections for point interception. Unlike balanced
/// fixed-attitude estimates this can act while takeoff pitch is still settling.
pub(super) fn intercept_motion(ctx: &Context<'_>, goal: DriveGoal, baseline: Input) -> Input {
    let Some(initial) = ctx.forecast() else {
        return baseline;
    };
    let target = goal.target.map(|v| v as f32);
    let horizon = ctx
        .geometry()
        .landing(ctx.me)
        .map_or(1.0, |l| l.seconds)
        .max(0.1);
    let hold = super::super::ticks(100, ctx.hz);
    let mut best = None;
    for control in [
        baseline,
        super::super::input(Input::HANDBRAKE),
        super::super::input(Input::HANDBRAKE | Input::UP),
        super::super::input(Input::HANDBRAKE | Input::DOWN),
        super::super::input(Input::HANDBRAKE | Input::UP | Input::DOWN),
        super::super::input(Input::HANDBRAKE | Input::UP | Input::DOWN | Input::LEFT),
        super::super::input(Input::HANDBRAKE | Input::UP | Input::DOWN | Input::RIGHT),
    ] {
        let mut future = initial.clone();
        let blocked = (0..hold).any(|_| {
            future.step(control);
            future.wall_contact()
                || future.dynamics().hitmag > initial.dynamics().hitmag
                || future.dynamics().is_destroyed()
        });
        if blocked {
            continue;
        }
        let car = ctx.me.with_motion(&future);
        let Some(approach) = car.flight_approach(target, Input::NEUTRAL, 0.0, horizon) else {
            continue;
        };
        if best.is_none_or(|(_, distance)| approach.distance + 1.0 < distance) {
            best = Some((control, approach.distance));
        }
    }
    best.map_or(baseline, |p| p.0)
}

fn intercept(ctx: &Context<'_>, goal: DriveGoal, control: Input, hold: f32, horizon: f32) -> Input {
    let target = goal.target.map(|v| v as f32);
    let Some(baseline) = ctx.me.flight_approach(target, control, hold, horizon) else {
        return control;
    };
    let mut best = (control, baseline.distance);
    for buttons in [
        Input::UP | Input::DOWN,
        Input::DOWN,
        Input::UP,
        Input::UP | Input::DOWN | Input::LEFT,
        Input::UP | Input::DOWN | Input::RIGHT,
    ] {
        let candidate = super::input(control.bits() | buttons);
        if let Some(approach) = ctx.me.flight_approach(target, candidate, hold, horizon)
            && approach.distance + 1.0 < best.1
        {
            best = (candidate, approach.distance);
        }
    }
    best.0
}

fn improves(ctx: &Context<'_>, goal: DriveGoal, baseline: Landing, candidate: Landing) -> bool {
    if goal.kind == GoalKind::Race {
        let view = ctx.geometry();
        let project = |landing: Landing| {
            view.project(landing.surface.position, ctx.me.pose.yaw, ctx.progress)
        };
        match (project(baseline), project(candidate)) {
            (Some(before), Some(after)) => {
                after.distance > before.distance + 1.0
                    && after.lateral_offset.abs() <= before.lateral_offset.abs() + ctx.me.radius
            }
            _ => false,
        }
    } else {
        let distance = |landing: Landing| {
            let x = landing.surface.position[0] - goal.target[0] as f32;
            let z = landing.surface.position[2] - goal.target[2] as f32;
            x * x + z * z
        };
        distance(candidate) < distance(baseline)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{definition::RaceDefinition, race::Simulation, roster::PlayerCount};

    #[test]
    fn interception_can_choose_forward_or_lift_without_the_other() {
        let definition = RaceDefinition::practice(PlayerCount::new(1).unwrap());
        let mut sim = Simulation::from_definition(&definition);
        let mut state = sim.snapshot();
        state.cars[0].body.y = -2000.0;
        state.cars[0].physics.mtouch = false;
        state.cars[0].physics.wtouch = false;
        state.cars[0].physics.gtouch = false;
        sim.restore(&state);
        sim.step([Input::NEUTRAL]);
        let observation = &sim.ai_observations()[0];
        let index = crate::ai::perception::TrackIndex::new(definition.track());
        let ctx = Context {
            prediction: None,
            progress: &state.cars[0].progress,
            track: definition.track(),
            hz: 120,
            index: &index,
            race: &state.race,
            cars: std::slice::from_ref(observation),
            me: observation,
        };
        for buttons in [Input::UP, Input::DOWN] {
            // Put a repair target on exactly one candidate's short trajectory.
            // Extra forward travel or extra lift should miss it.
            let strength = observation.handling.airc as f32;
            let direction = if buttons == Input::UP {
                [0.0, 0.0, -strength]
            } else {
                [0.0, strength, 0.0]
            };
            let updates = 0.1 * crate::race::LEGACY_UPDATES_PER_SECOND;
            let target = std::array::from_fn(|axis| {
                (observation.position[axis]
                    + (observation.velocity[axis] + direction[axis]) * updates
                    - if axis == 1 {
                        3.5 * updates * updates
                    } else {
                        0.0
                    }) as i32
            });
            let goal = DriveGoal {
                approach: None,
                target,
                kind: GoalKind::Repair(0),
                next: None,
                speed_limit: None,
            };
            let chosen = intercept(&ctx, goal, super::super::input(Input::HANDBRAKE), 0.1, 0.2);
            assert_eq!(chosen.bits(), Input::HANDBRAKE | buttons);
        }
    }
}
