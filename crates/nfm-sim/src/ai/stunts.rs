//! Plan one airborne maneuver, then use angular feedback to prepare for landing.
//! Shared terrain forecasts inform timing; ordinary trick inputs provide airborne navigation.
mod attitude;
mod heuristic;
mod lift;
mod navigation;
mod obstacles;
pub(super) mod route;
#[cfg(test)]
mod tests;
use super::{
    Context, DriveGoal,
    config::{Maneuver, Stunts},
    input, ticks,
};
use crate::{digest::Digest, input::Input, race::LEGACY_UPDATES_PER_SECOND};
use attitude::{pitch_control, pitch_projection, upright_errors};
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum FlightState {
    #[default]
    Unchecked,
    Done,
    Searching {
        remaining: u32,
    },
    Lifting {
        remaining: u32,
    },
    Committed {
        damage: i32,
    },
    Preparing {
        remaining: u32,
        control: Input,
        maneuver: Maneuver,
        damage: i32,
    },
}
// Landing, attempted, return and translation flags are independent flight facts.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct StuntMemory {
    maneuver: Option<Maneuver>,
    next: usize,
    target_angle: i32,
    remaining: u32,
    landing: bool,
    attempted: bool,
    started: u8,
    landing_pose: Option<attitude::Upright>,
    returning: bool,
    tabletop_axes: u8,
    lift: bool,
    flight: FlightState,
    route: Option<super::execution::Execution>,
    route_search_in: u32,
}
/// Tick-local admission outcome, not a partially completed search.
enum Admission {
    NotChecked,
    Checked(Option<Input>),
}
impl StuntMemory {
    pub fn planned_flight(&self) -> Option<super::PlannedFlight<'_>> {
        self.route.as_ref().map(super::execution::Execution::view)
    }
    pub fn observe(&mut self, ctx: &Context<'_>) {
        self.remaining = self.remaining.saturating_sub(1);
        self.route_search_in = self.route_search_in.saturating_sub(1);
        if let FlightState::Searching { remaining } | FlightState::Lifting { remaining } =
            &mut self.flight
        {
            *remaining = remaining.saturating_sub(1);
        }
        if ctx.grounded() {
            self.maneuver = None;
            self.remaining = 0;
            self.landing = false;
            self.attempted = false;
            self.started = 0;
            self.returning = false;
            self.tabletop_axes = 0;
            self.lift = false;
            self.flight = FlightState::Unchecked;
            self.landing_pose = None;
        }
    }
    pub(super) fn control_with_planning(
        &mut self,
        ctx: &Context<'_>,
        config: &Stunts,
        task: Option<super::TaskPlan>,
        corridor: Option<u16>,
        controllers: Option<route::Controllers<'_>>,
        planning: bool,
    ) -> Option<Input> {
        let goal = task.map(|task| task.movement);
        let checkpoint = task
            .filter(|task| {
                matches!(
                    task.objective,
                    super::GoalKind::Race | super::GoalKind::Power(_)
                )
            })
            .and_then(|_| ctx.track.next_checkpoint(ctx.progress));
        if checkpoint.is_some()
            && let Some(control) = self.route.as_mut().and_then(|route| route.take(ctx))
        {
            return Some(control);
        }
        self.route = None;
        if let Some(source) = ctx.prediction {
            let expected = match self.flight {
                FlightState::Committed { damage } | FlightState::Preparing { damage, .. } => {
                    Some(damage)
                }
                _ => None,
            };
            if expected.is_some_and(|damage| source.dynamics.hitmag > damage) {
                // A hit invalidates the current maneuver and any reference safety proof.
                self.flight = FlightState::Done;
                self.maneuver = None;
                self.remaining = 0;
                self.landing = true;
                self.attempted = true;
                self.landing_pose = None;
                self.returning = false;
            }
        }
        let airborne_control = matches!(
            ctx.me.aerial_control,
            crate::air_control::AerialControl::Ready | crate::air_control::AerialControl::Trick
        );
        let admission = if planning && airborne_control {
            self.admit(ctx, config, goal, corridor, checkpoint, controllers)
        } else {
            Admission::NotChecked
        };
        if let Admission::Checked(Some(control)) = admission {
            return Some(control);
        }
        let checked_admission = matches!(admission, Admission::Checked(_));
        if !ctx.grounded()
            && airborne_control
            && let FlightState::Preparing {
                remaining,
                control,
                maneuver,
                ..
            } = &mut self.flight
        {
            if *remaining > 0 {
                *remaining -= 1;
                return Some(*control);
            }
            let maneuver = *maneuver;
            self.begin(ctx, config, maneuver, config.max_maneuver_ms);
            self.flight = FlightState::Committed {
                damage: ctx.prediction.map_or(0, |source| source.dynamics.hitmag),
            };
        }
        let control = self.control_inner(ctx, config, goal);
        if planning
            && checkpoint.is_some()
            && airborne_control
            && !ctx.grounded()
            && config.predict_maneuvers
            && self.maneuver.is_none()
            && !checked_admission
            && self.route_search_in == 0
            && let (Some(controllers), Some(baseline)) = (controllers, control)
        {
            self.route_search_in = controllers.period(ctx.hz);
            super::diagnostics::started(ctx, super::diagnostics::Check::Navigation);
            if let Some(mut route) = route::plan(ctx, config, controllers, self, baseline)
                && let Some(control) = route.take(ctx)
            {
                self.route = Some(route);
                return Some(control);
            }
        }

        if airborne_control
            && let (Some(goal), Some(control)) = (goal, control)
            && matches!(goal.kind, super::GoalKind::Repair(_))
        {
            return Some(navigation::intercept_control(ctx, goal, control));
        }
        control
    }
    fn admit(
        &mut self,
        ctx: &Context<'_>,
        config: &Stunts,
        goal: Option<DriveGoal>,
        corridor: Option<u16>,
        checkpoint: Option<&crate::race::Checkpoint>,
        controllers: Option<route::Controllers<'_>>,
    ) -> Admission {
        if !ctx.grounded()
            && config.predict_maneuvers
            && matches!(self.flight, FlightState::Unchecked | FlightState::Searching { remaining: 0 })
            && ctx.prediction.is_some()
            && (needs_power(ctx, config)
                || ctx
                    .geometry()
                    .landing(ctx.me)
                    .and_then(|landing| navigation::maneuver(ctx, config, goal, landing))
                    .is_some())
            && self.maneuver.is_none()
            && self.started < config.max_maneuvers
            && clearance(ctx) >= f64::from(config.min_height)
            // The coupled rollout starts with the current attitude and all
            // stored actuator channels. Let it qualify a moving takeoff;
            // requiring near-zero rotation here can exclude the entire jump.
            && ctx.geometry().landing(ctx.me).is_some_and(|landing| {
                landing.seconds * 1000.0 > f32::from(config.landing_margin_ms)
            })
            && goal.is_none_or(|g| !matches!(g.kind, super::GoalKind::Repair(_)))
        {
            self.flight = FlightState::Searching {
                remaining: ticks(config.landing_margin_ms, ctx.hz),
            };
            super::diagnostics::started(ctx, super::diagnostics::Check::Maneuver);
            if let Some(plan) =
                lift::plan(ctx, config, goal, corridor, self, checkpoint, controllers)
            {
                if let Some(mut route) = plan.route
                    && let Some(control) = route.take(ctx)
                {
                    self.route = Some(route);
                    return Admission::Checked(Some(control));
                }
                if let Some(preparation) = plan.preparation {
                    self.flight = FlightState::Preparing {
                        remaining: preparation.ticks,
                        control: preparation.control,
                        maneuver: plan.maneuver,
                        damage: ctx.prediction.map_or(0, |source| source.dynamics.hitmag),
                    };
                } else {
                    self.begin(ctx, config, plan.maneuver, config.max_maneuver_ms);
                    self.flight = FlightState::Committed {
                        damage: ctx.prediction.map_or(0, |source| source.dynamics.hitmag),
                    };
                }
            }
            return Admission::Checked(None);
        }
        Admission::NotChecked
    }
    #[allow(
        clippy::too_many_lines,
        reason = "Ordered maneuver admission, execution and landing arbitration"
    )]
    fn control_inner(
        &mut self,
        ctx: &Context<'_>,
        config: &Stunts,
        goal: Option<DriveGoal>,
    ) -> Option<Input> {
        // A fully checked maneuver above can deliberately traverse support.
        // This guard applies only to the unqualified heuristic controller.
        if ctx.can_drive() {
            return None;
        }
        let forecast = ctx.geometry().landing(ctx.me);
        match ctx.me.aerial_control {
            crate::air_control::AerialControl::Recovery { allowed } => {
                self.maneuver = None;
                self.remaining = 0;
                self.attempted = true;
                self.landing = true;
                let pose = *self
                    .landing_pose
                    .get_or_insert_with(|| attitude::nearest(ctx.me.attitude));
                let height = clearance(ctx);
                let control = attitude::recover(
                    ctx.me,
                    pose,
                    remaining_time(ctx, forecast, height),
                    forecast.map_or([0.0, 1.0, 0.0], |p| p.surface.normal),
                );
                // Omit latched directions for one source update to release
                // them. Handbrake is unnecessary in recovery and would brake
                // the drivetrain; trick lift/boost is unavailable in this mode.
                return Some(input(control.bits() & allowed));
            }
            crate::air_control::AerialControl::Unavailable
            | crate::air_control::AerialControl::ReleaseTrickButton => {
                return Some(Input::NEUTRAL);
            }
            crate::air_control::AerialControl::Ready | crate::air_control::AerialControl::Trick => {
            }
        }
        // Obstacle clearance takes priority over starting a scoring maneuver.
        // Balanced pitch inputs preserve the fixed-pose forecast; tilted/spinning
        // cars continue through the existing attitude/landing controller.
        if let Some(control) = self.avoid_wall(ctx, config, forecast) {
            return Some(control);
        }
        let point_intercept =
            goal.is_some_and(|goal| matches!(goal.kind, super::GoalKind::Repair(_)));
        if point_intercept || matches!(self.flight, FlightState::Lifting { remaining: 0 }) {
            self.lift = false;
        }
        let height = clearance(ctx);
        if height < 150.0
            && ctx.me.velocity[1] <= 0.0
            && self.maneuver.is_none()
            && stable_flight(ctx, 5.0, 0.5)
        {
            return None;
        }
        let airtime_ms = remaining_time(ctx, forecast, height);
        let admitted = !config.predict_maneuvers
            || ctx.prediction.is_none()
            || matches!(self.flight, FlightState::Committed { .. });
        let can_plan = admitted
            && !point_intercept
            && self.started < config.max_maneuvers
            // The motion estimate already starts from both actuator channels.
            // Requiring near-zero angular motion excludes useful moving
            // takeoffs before the estimate can qualify and brake them.
            && upright_errors(ctx.me.attitude).iter().all(|angle| angle.abs() < 45.0)
            && ((self.maneuver.is_none() && !self.attempted)
                || (self.landing && stable_flight(ctx, 15.0, 3.0)));
        let navigation = if can_plan {
            forecast.and_then(|landing| navigation::maneuver(ctx, config, goal, landing))
        } else {
            None
        };
        let needs_power = if config.predict_maneuvers {
            needs_power(ctx, config)
        } else {
            heuristic::needs_reward(ctx, config)
        };
        let choice = if can_plan && (needs_power || navigation.is_some()) {
            heuristic::choose(
                self,
                ctx,
                config,
                navigation,
                goal.zip(forecast)
                    .and_then(|(goal, landing)| navigation::landing_error(ctx, goal, landing)),
                airtime_ms,
            )
        } else {
            None
        };
        if matches!(choice, Some(heuristic::Choice::Lift)) {
            if !matches!(self.flight, FlightState::Lifting { .. }) {
                self.flight = FlightState::Lifting {
                    remaining: ticks(config.max_maneuver_ms, ctx.hz),
                };
            }
            self.lift = true;
            return Some(heuristic::lift_control(ctx, input(Input::HANDBRAKE)));
        }
        let choice = choice.and_then(|choice| match choice {
            heuristic::Choice::Maneuver {
                maneuver,
                milliseconds,
                lift,
            } => Some((maneuver, milliseconds, lift)),
            heuristic::Choice::Lift => None,
        });
        // Preserve the qualified takeoff while climbing to the configured
        // starting clearance. Falling through to lateral landing navigation
        // spends the lift window and seeds a competing rotation.
        if let Some((_, _, lift)) = choice
            && height < f64::from(config.min_height)
        {
            return Some(if lift {
                heuristic::lift_control(ctx, input(Input::HANDBRAKE))
            } else {
                attitude::recover(
                    ctx.me,
                    attitude::nearest(ctx.me.attitude),
                    airtime_ms,
                    [0.0, 1.0, 0.0],
                )
            });
        }
        // Only chain after returning upright with little angular motion. A fresh
        // maneuver must fit its own complete budget; never stretch the landing margin.
        if self.landing
            && self.started < config.max_maneuvers
            && stable_flight(ctx, 15.0, 3.0)
            && choice.is_some()
        {
            self.maneuver = None;
            self.landing_pose = None;
            self.attempted = false;
            self.landing = false;
        }
        if self.maneuver.is_none()
            && !self.attempted
            && !point_intercept
            && admitted
            // The motion estimate already starts from both actuator channels.
            // Requiring near-zero angular motion excludes useful moving
            // takeoffs before the estimate can qualify and brake them.
            && upright_errors(ctx.me.attitude).iter().all(|angle| angle.abs() < 45.0)
            && (navigation.is_some() || needs_power)
            && height >= f64::from(config.min_height)
            && let Some((maneuver, duration_ms, lift)) = choice
        {
            self.lift = lift;
            self.begin(ctx, config, maneuver, duration_ms);
            if !config.predict_maneuvers {
                self.flight = FlightState::Committed {
                    damage: ctx.prediction.map_or(0, |s| s.dynamics.hitmag),
                };
            }
        }
        if let Some(maneuver) = self.maneuver {
            let (angle, rate, sign) = axis(ctx, maneuver);
            if maneuver.tabletop() && !self.returning && maneuver.earned(ctx.me.stunt.tabletops) {
                self.returning = true;
                self.tabletop_axes |= if maneuver.roll() { 1 } else { 2 };
                self.target_angle -= sign * 180;
            }
            if point_intercept
                || self.remaining == 0
                || (airtime_ms <= f64::from(config.landing_margin_ms)
                    && (!config.predict_maneuvers
                        || !matches!(self.flight, FlightState::Committed { .. })))
                || ((!maneuver.tabletop() || self.returning)
                    && (self.target_angle as f32 - angle).abs()
                        < super::motion::MANEUVER_ANGLE_TOLERANCE
                    && rate.abs() < 3.0)
            {
                self.landing = true;
            }
            if !self.landing {
                let acceleration = super::motion::air_acceleration(ctx.me, maneuver);
                let error = self.target_angle as f32
                    - angle
                    - super::motion::stopping_rotation(rate, acceleration);
                let error = if maneuver.tabletop() && !self.returning {
                    sign as f32 * 360.0
                } else {
                    error
                };
                let control = if maneuver.roll() {
                    if error > 0.0 {
                        Input::LEFT
                    } else {
                        Input::RIGHT
                    }
                } else {
                    pitch_control(error, ctx.me.attitude[0], 5.0)
                };
                return Some(navigation::assist(
                    ctx,
                    config,
                    goal,
                    forecast,
                    if self.lift {
                        input(Input::HANDBRAKE | control | Input::UP | Input::DOWN)
                    } else {
                        input(Input::HANDBRAKE | control)
                    },
                ));
            }
        }
        // Landing recovery also runs when power is full and no trick was begun.
        let pose = *self
            .landing_pose
            .get_or_insert_with(|| attitude::nearest(ctx.me.attitude));
        let control = attitude::recover(
            ctx.me,
            pose,
            airtime_ms,
            forecast.map_or([0., 1., 0.], |landing| landing.surface.normal),
        );
        let control = navigation::landing_control(ctx, config, goal, forecast, control);
        Some(navigation::assist(
            ctx,
            config,
            goal,
            forecast,
            if self.lift {
                heuristic::lift_control(ctx, control)
            } else {
                control
            },
        ))
    }

    pub(super) fn install_plan(
        &mut self,
        ctx: &Context<'_>,
        config: &Stunts,
        source: &Self,
        planned: &Self,
    ) {
        if ctx.grounded()
            || self.started != source.started
            || self.maneuver != source.maneuver
            || !matches!(
                ctx.me.aerial_control,
                crate::air_control::AerialControl::Ready | crate::air_control::AerialControl::Trick
            )
        {
            return;
        }
        if let Some(route) = planned
            .route
            .clone()
            .and_then(|route| route.for_application(ctx))
        {
            self.route = Some(route);
            self.route_search_in = planned.route_search_in;
            return;
        }
        if self.maneuver.is_none() {
            match planned.flight {
                FlightState::Preparing {
                    remaining,
                    control,
                    maneuver,
                    damage,
                } => {
                    self.flight = FlightState::Preparing {
                        remaining,
                        control,
                        maneuver,
                        damage,
                    };
                }
                FlightState::Searching { remaining } => {
                    self.flight = FlightState::Searching { remaining }
                }
                _ => {
                    if let Some(maneuver) = planned.maneuver {
                        self.begin(ctx, config, maneuver, config.max_maneuver_ms);
                        // Lift and rotation duration belong to the same plan.
                        // Installing only the maneuver can remove the airtime
                        // on which the planner's rotation estimate depended.
                        self.lift = planned.lift;
                        self.remaining = planned.remaining;
                        self.flight = FlightState::Committed {
                            damage: ctx.prediction.map_or(0, |source| source.dynamics.hitmag),
                        };
                    }
                }
            }
        }
        self.route_search_in = planned.route_search_in;
    }

    fn begin(&mut self, ctx: &Context<'_>, config: &Stunts, maneuver: Maneuver, duration_ms: u16) {
        self.next = (self.next + 1) % config.maneuvers.len();
        self.maneuver = Some(maneuver);
        // Return to the launch pose even if a partial tabletop ends near inversion.
        self.landing_pose = Some(attitude::nearest(ctx.me.attitude));
        self.attempted = true;
        self.started += 1;
        self.remaining = ticks(duration_ms, ctx.hz);
        let (angle, _, sign) = axis(ctx, maneuver);
        let correction = upright_errors(ctx.me.attitude)[usize::from(!maneuver.roll())];
        self.returning = false;
        let turn = if maneuver.tabletop() { 180 } else { 360 };
        self.target_angle = (angle + correction + (sign * turn) as f32) as i32;
    }
    fn avoid_wall(
        &mut self,
        ctx: &Context<'_>,
        config: &Stunts,
        forecast: Option<super::perception::Landing>,
    ) -> Option<Input> {
        if !stable_flight(ctx, 15.0, 0.5) {
            return None;
        }
        let control = obstacles::control(ctx, config, forecast?)?;
        self.maneuver = None;
        self.remaining = 0;
        self.attempted = true;
        self.landing = true;
        self.landing_pose = None;
        Some(control)
    }

    pub fn digest(&self, d: &mut Digest) {
        d.u32(self.route_search_in);
        d.byte(u8::from(self.route.is_some()));
        if let Some(route) = &self.route {
            route.digest(d);
        }

        d.byte(self.maneuver.map_or(255, |m| m as u8));
        d.u64(self.next as u64);
        d.i32(self.target_angle);
        d.u32(self.remaining);
        d.byte(self.tabletop_axes);
        d.flag(self.lift);
        match self.flight {
            FlightState::Unchecked => d.byte(0),
            FlightState::Done => d.byte(1),
            FlightState::Searching { remaining } => {
                d.byte(4);
                d.u32(remaining);
            }
            FlightState::Committed { damage } => {
                d.byte(2);
                d.i32(damage);
            }
            FlightState::Lifting { remaining } => {
                d.byte(5);
                d.u32(remaining);
            }
            FlightState::Preparing {
                remaining,
                control,
                maneuver,
                damage,
            } => {
                d.byte(3);
                d.i32(damage);
                d.u32(remaining);
                d.byte(control.bits());
                d.byte(maneuver as u8);
            }
        }
        d.flag(self.returning);
        d.flag(self.landing);
        d.flag(self.attempted);
        d.byte(self.started);
        d.byte(self.landing_pose.map_or(2, |pose| pose as u8));
    }
}
/// Normal protection earned by a max-power landing, rounded down so the
/// predicted source award can actually satisfy the requested millisecond goal.
pub(super) fn normal_reserve_ms() -> u16 {
    u16::try_from((100_000.0 / LEGACY_UPDATES_PER_SECOND) as i32)
        .expect("source protection duration fits milliseconds")
}

fn stable_flight(ctx: &Context<'_>, angle: f32, rate: f32) -> bool {
    upright_errors(ctx.me.attitude)
        .iter()
        .all(|v| v.abs() < angle)
        && ctx.me.angular_rate().iter().all(|v| v.abs() < rate)
}

fn axis(ctx: &Context<'_>, maneuver: Maneuver) -> (f32, f32, i32) {
    if maneuver.roll() {
        (
            ctx.me.attitude[0],
            ctx.me.angular_rate()[0],
            maneuver.direction(),
        )
    } else {
        (
            ctx.me.attitude[1],
            ctx.me.angular_rate()[1] * pitch_projection(ctx.me.attitude[0]),
            maneuver.direction(),
        )
    }
}

fn clearance(ctx: &Context<'_>) -> f64 {
    f64::from(ctx.geometry().clearance(ctx.me).unwrap_or(0.0))
}

fn remaining_time(
    ctx: &Context<'_>,
    forecast: Option<super::perception::Landing>,
    height: f64,
) -> f64 {
    forecast.map_or_else(
        || {
            let vertical = f64::from(ctx.me.velocity[1]);
            ((vertical + libm::sqrt(vertical * vertical + 14.0 * height.max(0.0)))
                / 7.0
                / f64::from(LEGACY_UPDATES_PER_SECOND)
                * 1000.0)
                .max(0.0)
        },
        |landing| f64::from(landing.seconds) * 1000.0,
    )
}

pub(super) fn needs_power(ctx: &Context<'_>, config: &Stunts) -> bool {
    ctx.me.power < f32::from(config.power_below)
        || (config.reserve_below_ms > 0
            && ctx.me.power_reserve_seconds * 1000.0 < f32::from(config.reserve_below_ms))
}
