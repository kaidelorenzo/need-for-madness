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
    let error = landing_error(ctx, goal, landing)?;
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

pub(super) fn landing_error(ctx: &Context<'_>, goal: DriveGoal, landing: Landing) -> Option<f32> {
    if matches!(goal.kind, GoalKind::Repair(_)) {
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
    Some(
        (landing.surface.position[0] - target[0]) * libm::cosf(yaw)
            - (landing.surface.position[2] - target[2]) * libm::sinf(yaw),
    )
}

/// Small translation corrections do not require a whole scoring roll.
pub(super) fn landing_control(
    ctx: &Context<'_>,
    config: &Stunts,
    goal: Option<DriveGoal>,
    landing: Option<Landing>,
    baseline: Input,
) -> Input {
    let Some((goal, landing)) = goal.zip(landing) else {
        return baseline;
    };
    if config.predict_maneuvers || landing.seconds * 1000.0 <= f32::from(config.landing_margin_ms) {
        return baseline;
    }
    let Some(error) = landing_error(ctx, goal, landing) else {
        return baseline;
    };
    if error.abs() <= 2.0 * ctx.me.radius {
        return baseline;
    }
    let direction = error.signum();
    let deviation = -super::attitude::upright_errors(ctx.me.attitude)[0];
    let stopping =
        crate::ai::motion::stopping_rotation(ctx.me.angular_rate()[0], ctx.me.handling.airs * 2.0);
    if direction * (deviation + stopping) >= 45.0 {
        return baseline;
    }
    let candidate = super::input(
        (baseline.bits() & !(Input::LEFT | Input::RIGHT))
            | Input::HANDBRAKE
            | if direction > 0.0 {
                Input::LEFT
            } else {
                Input::RIGHT
            },
    );
    let hold = (landing.seconds - f32::from(config.landing_margin_ms) / 1000.0).min(0.25);
    let preserves_gate = |control| {
        super::super::checkpoint::flight_is_preserved(
            ctx,
            goal.kind,
            control,
            hold,
            landing.seconds,
        )
    };
    if preserves_gate(candidate) || !preserves_gate(baseline) {
        candidate
    } else {
        baseline
    }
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
    if matches!(goal.kind, GoalKind::Repair(_)) {
        return control;
    }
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
            && super::super::checkpoint::flight_is_preserved(
                ctx,
                goal.kind,
                candidate,
                duration,
                projected.seconds,
            )
        {
            best = candidate;
            best_landing = projected;
        }
    }
    best
}

/// Reassessed every tick using the actual pose and ballistic point interception.
pub(super) fn intercept_control(ctx: &Context<'_>, goal: DriveGoal, baseline: Input) -> Input {
    let view = ctx.geometry();
    let landing = view.landing(ctx.me);
    let horizon = landing.map_or(1.0, |l| l.seconds).max(0.1);
    intercept(ctx, goal, baseline, 0.1, horizon)
}

fn intercept(ctx: &Context<'_>, goal: DriveGoal, control: Input, hold: f32, horizon: f32) -> Input {
    let target = goal.target.map(|v| v as f32);
    let Some(baseline) = ctx.me.flight_approach(target, control, hold, horizon) else {
        return control;
    };
    let is_clear = |input| {
        ctx.geometry().flight_is_clear(
            ctx.me,
            input,
            hold,
            horizon,
            ctx.me.radius.max(ctx.me.wheel_offset),
        )
    };
    let mut best = (control, baseline.distance, is_clear(control));
    for buttons in [
        0,
        Input::UP | Input::DOWN,
        Input::DOWN,
        Input::UP,
        Input::UP | Input::DOWN | Input::LEFT,
        Input::UP | Input::DOWN | Input::RIGHT,
    ] {
        let clear = Input::UP
            | Input::DOWN
            | if buttons & (Input::LEFT | Input::RIGHT) != 0 {
                Input::LEFT | Input::RIGHT
            } else {
                0
            };
        let candidate = super::input((control.bits() & !clear) | buttons);
        if let Some(approach) = ctx.me.flight_approach(target, candidate, hold, horizon) {
            let safe = is_clear(candidate);
            if (safe && !best.2) || (safe == best.2 && approach.distance + 1.0 < best.1) {
                best = (candidate, approach.distance, safe);
            }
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
                    && after.landing_deviation(candidate.surface.position)
                        <= before.landing_deviation(baseline.surface.position) + ctx.me.radius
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
    fn a_lateral_landing_correction_respects_the_required_gate() {
        use crate::{
            ai::perception::TrackIndex,
            race::{Axis, Checkpoint, Track},
        };
        let mut sim = Simulation::default();
        sim.step([Input::NEUTRAL; 2]);
        let state = sim.snapshot();
        let mut me = sim.ai_observations()[0].clone();
        me.position = [600.0, 400.0, 0.0];
        me.pose.yaw = 0.0;
        me.velocity = [0.0, 0.0, -100.0];
        me.attitude = [0.0; 2];
        me.air_control = [0.0; 4];
        me.handling.airc = 80;
        me.radius = 100.0;
        let track = Track {
            checkpoints: vec![Checkpoint {
                x: 0,
                y: 250,
                z: 350,
                axis: Axis::Z,
            }],
            route: vec![],
            ..Track::default()
        };
        let index = TrackIndex::new(&track);
        let ctx = Context {
            planning_lead: 0,
            prediction: None,
            progress: &state.cars[0].progress,
            track: &track,
            index: &index,
            hz: 120,
            me: &me,
            cars: &[],
            race: &state.race,
        };
        let landing = ctx.geometry().landing(&me);
        assert!(landing.is_some());
        let stunts = Stunts {
            landing_margin_ms: 100,
            ..Default::default()
        };
        let goal = DriveGoal {
            approach: None,
            target: [1600, 0, -1500],
            next: None,
            speed_limit: None,
            kind: GoalKind::Power(0),
        };
        assert_eq!(
            landing_control(&ctx, &stunts, Some(goal), landing, Input::NEUTRAL),
            Input::NEUTRAL,
        );
        let inside = DriveGoal {
            target: [0, 0, -1500],
            ..goal
        };
        assert_ne!(
            landing_control(&ctx, &stunts, Some(inside), landing, Input::NEUTRAL),
            Input::NEUTRAL,
        );
    }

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
            planning_lead: 0,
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

#[cfg(test)]
mod clearance_tests {
    use super::*;
    use crate::{
        ai::perception::TrackIndex,
        legacy_physics::Tracker,
        race::{Simulation, Track},
    };
    #[test]
    fn interception_prefers_a_clear_path_over_a_closer_point_inside_an_obstacle() {
        let mut sim = Simulation::default();
        sim.step([Input::NEUTRAL; 2]);
        let state = sim.snapshot();
        let mut me = sim.ai_observations()[0].clone();
        me.position = [0.0, 500.0, 0.0];
        me.pose.position = me.position;
        me.pose.yaw = 0.0;
        me.attitude = [0.0; 2];
        me.velocity = [0.0, 0.0, -100.0];
        me.radius = 50.0;
        let strength = me.handling.airc as f32;
        let crossing = 800.0 / (100.0 + strength);
        let height = 500.0 + strength * crossing - 3.5 * crossing * crossing;
        let track = Track {
            trackers: vec![Tracker {
                source_object: None,
                x: 0,
                y: 250 - height as i32,
                z: 800,
                radx: 1000,
                rady: 10,
                radz: 10,
                xy: 0,
                zy: 90,
                skid: 0,
                damage: 1,
                notwall: false,
            }],
            ..Default::default()
        };
        let index = TrackIndex::new(&track);
        let ctx = Context {
            planning_lead: 0,
            prediction: None,
            progress: &state.cars[0].progress,
            track: &track,
            index: &index,
            hz: 120,
            me: &me,
            cars: &[],
            race: &state.race,
        };
        let boost = super::super::input(Input::HANDBRAKE | Input::UP | Input::DOWN);
        let shift = [0.0, me.handling.airc as f32, -(me.handling.airc as f32)];
        let time = 0.5 * crate::race::LEGACY_UPDATES_PER_SECOND;
        let target = std::array::from_fn(|a| {
            (me.position[a] + (me.velocity[a] + shift[a]) * time
                - if a == 1 { 3.5 * time * time } else { 0.0 }) as i32
        });
        let goal = DriveGoal {
            approach: None,
            target,
            next: None,
            speed_limit: None,
            kind: GoalKind::Repair(0),
        };
        assert!(
            !ctx.geometry()
                .flight_is_clear(&me, boost, 0.5, 0.6, me.radius)
        );
        let chosen = intercept(&ctx, goal, super::super::input(Input::HANDBRAKE), 0.5, 0.6);
        assert!(
            ctx.geometry()
                .flight_is_clear(&me, chosen, 0.5, 0.6, me.radius),
            "closer does not justify a collision"
        );
    }
}
