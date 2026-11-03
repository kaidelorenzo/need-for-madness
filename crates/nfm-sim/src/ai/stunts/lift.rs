//! Admit maneuvers using actual coupled motion, including lift from Down.
//! Optional preparation can buy airtime; only source-awarded landing power counts.
use super::{Context, DriveGoal, FlightState, Input, Maneuver, StuntMemory, Stunts, input, ticks};
pub(super) const PREPARE_MS: u16 = 250;
pub(super) struct FlightPlan {
    pub maneuver: Maneuver,
    pub preparation: Option<Preparation>,
    pub route: Option<super::super::execution::Execution>,
}
/// A checked control hold; its duration is part of the plan, not a live timer policy.
#[derive(Clone, Copy)]
pub(super) struct Preparation {
    pub control: Input,
    pub ticks: u32,
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct Outcome {
    power: f32,
    reserve: f32,
    damage: i32,
    progress: f64,
    ticks: u32,
}
impl Outcome {
    fn meets_target(self, config: &Stunts) -> bool {
        self.power >= f32::from(config.power_below)
            && self.reserve * 1000.0 >= f32::from(config.reserve_below_ms)
    }
    fn sufficient(self, config: &Stunts) -> bool {
        self.meets_target(config) && self.damage == 0
    }
    fn better(self, other: Self) -> bool {
        self.power
            .total_cmp(&other.power)
            .then_with(|| self.reserve.total_cmp(&other.reserve))
            .then_with(|| other.damage.cmp(&self.damage))
            .then_with(|| self.progress.total_cmp(&other.progress))
            .then_with(|| other.ticks.cmp(&self.ticks))
            .is_gt()
    }
}
/// Search holds on the existing 250 ms planning scale, up to the configured
/// commitment budget. Quantize each duration separately; doubling rounded tick
/// counts would make the available actions depend unnecessarily on tick rate.
fn preparations(max_ms: u16, hz: u32) -> impl Iterator<Item = Option<Preparation>> {
    std::iter::once(None).chain(
        std::iter::successors(Some(PREPARE_MS), |hold| hold.checked_mul(2))
            .take_while(move |hold| *hold <= max_ms)
            .flat_map(move |hold| {
                [Input::UP | Input::DOWN, Input::DOWN, Input::UP].map(|buttons| {
                    Some(Preparation {
                        control: input(Input::HANDBRAKE | buttons),
                        ticks: ticks(hold, hz),
                    })
                })
            }),
    )
}
/// The controls before a maneuver begins are identical for every candidate.
/// Keep their complete state locally, including observation clocks and RNG.
#[derive(Clone)]
struct Prelude<'motion, 'gate> {
    forecast: crate::forecast::MotionForecast<'motion>,
    progress: crate::race::Progress,
    commands: Vec<super::super::execution::Command>,
    controller: StuntMemory,
    gate: Option<super::super::checkpoint::Passage<'gate>>,
}
enum PreparationCache<'motion, 'gate> {
    Fresh,
    Rejected,
    Ready(Box<Prelude<'motion, 'gate>>),
}
impl PreparationCache<'_, '_> {
    fn reject_unprepared(&mut self) {
        if matches!(self, Self::Fresh) {
            *self = Self::Rejected;
        }
    }
}
#[allow(
    clippy::too_many_lines,
    reason = "Keep ordered candidate admission and its trace in one scope"
)]
pub(super) fn plan(
    ctx: &Context<'_>,
    config: &Stunts,
    goal: Option<DriveGoal>,
    corridor: Option<u16>,
    memory: &StuntMemory,
    checkpoint: Option<&crate::race::Checkpoint>,
    controllers: Option<super::route::Controllers<'_>>,
) -> Option<FlightPlan> {
    let scoring = super::needs_power(ctx, config)
        || goal.is_some_and(|goal| matches!(goal.kind, crate::ai::GoalKind::Power(_)));
    let search = tracing::trace_span!(
        target: crate::ai::diagnostics::TARGET,
        "flight_search",
        kind="maneuver",
        purpose=if scoring { "power" } else { "navigation" },
        player=ctx.me.id.0,
        tick=ctx.progress.elapsed_ticks,
        hz=ctx.hz,
        accepted=false,
        goal_met=false,
    );
    let _search = search.enter();
    let initial = ctx.forecast()?;
    let duration = ticks(PREPARE_MS, ctx.hz);
    let horizon = ticks(
        config
            .max_maneuver_ms
            .saturating_mul(u16::from(config.max_maneuvers))
            .saturating_add(1000)
            .min(8000),
        ctx.hz,
    );
    let start = match config.selection {
        super::super::config::ManeuverSelection::Cycle => memory.next,
        super::super::config::ManeuverSelection::Ordered
        | super::super::config::ManeuverSelection::Reward => 0,
    };
    let navigation = ctx
        .geometry()
        .landing(ctx.me)
        .and_then(|landing| super::navigation::maneuver(ctx, config, goal, landing));
    let mut best_plan = None;
    let mut best_outcome: Option<Outcome> = None;
    let preparations: Vec<_> = preparations(config.max_maneuver_ms, ctx.hz).collect();
    let mut prefixes: Vec<_> = preparations
        .iter()
        .map(|_| PreparationCache::Fresh)
        .collect();
    // A navigation suggestion may already occur in the configured repertoire.
    // Failed trials also simulate motion; do not run them twice.
    for maneuver in super::super::distinct(
        navigation.into_iter().chain(
            (0..config.maneuvers.len())
                .filter(|_| scoring)
                .map(|offset| config.maneuvers[(start + offset) % config.maneuvers.len()]),
        ),
    ) {
        let mut best = None;
        let mut chosen = None;
        for (preparation, prefix) in preparations.iter().copied().zip(&mut prefixes) {
            // A checked, damage-free goal needs no further search. Otherwise
            // compare short holds, escalating only while the target is unmet.
            if best.is_some_and(|outcome: Outcome| outcome.sufficient(config))
                || (preparation.is_some_and(|p| p.ticks > duration)
                    && best.is_some_and(|outcome: Outcome| outcome.meets_target(config)))
            {
                break;
            }
            if matches!(prefix, PreparationCache::Rejected) {
                continue;
            }
            if let Some((candidate, route)) = rollout(
                ctx,
                config,
                goal,
                corridor,
                memory,
                initial.clone(),
                maneuver,
                preparation.map(|p| p.control),
                preparation.map_or(0, |p| p.ticks),
                horizon,
                checkpoint,
                controllers,
                prefix,
                |candidate| {
                    (candidate.power > ctx.me.power
                        || candidate.reserve > ctx.me.power_reserve_seconds
                        || navigation == Some(maneuver))
                        && best.is_none_or(|current| candidate.better(current))
                },
            ) {
                best = Some(candidate);
                chosen = Some(FlightPlan {
                    maneuver,
                    preparation,
                    route,
                });
                // This request is for a particular steering correction. Once
                // that maneuver has a safe checked route, unrelated power
                // optimization cannot improve the navigation decision.
                if !scoring {
                    search.record("accepted", true);
                    search.record("goal_met", candidate.meets_target(config));
                    return chosen;
                }
            }
        }
        // Ordered/cycling profiles retain their preference. Reward profiles compare
        // navigation proposals with all other checkpoint-safe landing awards.
        if let Some(outcome) = best {
            if outcome.sufficient(config)
                || config.selection != super::super::config::ManeuverSelection::Reward
                || (navigation == Some(maneuver)
                    && goal.is_some_and(|goal| {
                        !matches!(
                            goal.kind,
                            super::super::GoalKind::Race | super::super::GoalKind::Power(_)
                        )
                    }))
            {
                search.record("accepted", chosen.is_some());
                search.record("goal_met", outcome.meets_target(config));
                return chosen;
            }
            if best_outcome.is_none_or(|previous| outcome.better(previous)) {
                best_outcome = Some(outcome);
                best_plan = chosen;
            }
        }
    }
    search.record("accepted", best_plan.is_some());
    search.record(
        "goal_met",
        best_outcome.is_some_and(|outcome| outcome.meets_target(config)),
    );
    best_plan
}
#[allow(clippy::too_many_arguments, clippy::too_many_lines)] // One finite policy rollout, with no recursive planning.
fn rollout<'motion, 'gate>(
    ctx: &Context<'_>,
    config: &Stunts,
    goal: Option<DriveGoal>,
    corridor: Option<u16>,
    memory: &StuntMemory,
    forecast: crate::forecast::MotionForecast<'motion>,
    maneuver: Maneuver,
    preparation: Option<Input>,
    duration: u32,
    horizon: u32,
    checkpoint: Option<&'gate crate::race::Checkpoint>,
    controllers: Option<super::route::Controllers<'_>>,
    prefix: &mut PreparationCache<'motion, 'gate>,
    accept: impl Fn(Outcome) -> bool,
) -> Option<(Outcome, Option<super::super::execution::Execution>)> {
    let (start, prepared) = match prefix {
        PreparationCache::Rejected => return None,
        PreparationCache::Ready(prepared) => (duration, prepared.as_ref().clone()),
        PreparationCache::Fresh => {
            let gate = checkpoint.map(|gate| {
                super::super::checkpoint::Passage::on_track(ctx, gate, forecast.body())
            });
            (
                0,
                Prelude {
                    forecast,
                    progress: ctx.progress.clone(),
                    commands: Vec::new(),
                    controller: memory.clone(),
                    gate,
                },
            )
        }
    };
    let Prelude {
        mut forecast,
        mut progress,
        mut commands,
        mut controller,
        mut gate,
    } = prepared;
    let mut stage = if start < duration {
        crate::ai::diagnostics::WorkSpan::new(
            tracing::trace_span!(target: crate::ai::diagnostics::TARGET,"preparation",steps=tracing::field::Empty),
        )
    } else {
        crate::ai::diagnostics::WorkSpan::new(
            tracing::trace_span!(target: crate::ai::diagnostics::TARGET,"maneuver",steps=tracing::field::Empty),
        )
    };
    let mut started = false;
    for tick in start..horizon {
        if tick == duration && start < duration {
            drop(stage);
            stage = crate::ai::diagnostics::WorkSpan::new(tracing::trace_span!(
                target: crate::ai::diagnostics::TARGET,
                "maneuver",
                steps=tracing::field::Empty,
            ));
        }
        if tick == duration && matches!(prefix, PreparationCache::Fresh) {
            *prefix = PreparationCache::Ready(Box::new(Prelude {
                forecast: forecast.clone(),
                progress: progress.clone(),
                commands: commands.clone(),
                controller: controller.clone(),
                gate: gate.clone(),
            }));
        }
        let mut observation = ctx.me.with_motion(&forecast);
        observation.route =
            ctx.geometry()
                .project(observation.position, observation.pose.yaw, &progress);
        let predicted = Context {
            prediction: None,
            me: &observation,
            progress: &progress,
            ..*ctx
        };
        if tick > 0 {
            controller.observe(&predicted);
        }
        if preparation.is_some() && tick < duration && observation.contact.supported() {
            prefix.reject_unprepared();
            return None;
        }
        let control = if progress.finished_at.is_some() {
            Input::NEUTRAL
        } else if tick < duration
            && let Some(control) = preparation
        {
            control
        } else {
            if !started {
                controller.begin(&predicted, config, maneuver, config.max_maneuver_ms);
                controller.flight = FlightState::Committed {
                    damage: ctx.prediction?.dynamics.hitmag,
                };
                started = true;
            }
            controller
                .control_inner(&predicted, config, goal)
                .unwrap_or(Input::NEUTRAL)
        };
        commands.push(super::super::execution::Command {
            input: control,
            motion: forecast.source().key(),
            checkpoint: progress.next_checkpoint,
            lap: progress.completed_laps,
        });
        stage.step();
        forecast.step_race(
            control,
            &mut progress,
            ctx.progress.elapsed_ticks.saturating_add(tick),
        );
        if gate
            .as_mut()
            .is_some_and(|gate| gate.misses(ctx, &forecast))
        {
            prefix.reject_unprepared();
            return None;
        }
        if forecast.wall_contact()
            || (i64::from(forecast.dynamics().hitmag) - i64::from(ctx.prediction?.dynamics.hitmag))
                * 100
                > i64::from(ctx.me.handling.maxmag) * i64::from(config.max_landing_damage_percent)
            || forecast.dynamics().is_destroyed()
        {
            prefix.reject_unprepared();
            return None;
        }
        if forecast.dynamics().mtouch && forecast.dynamics().trcnt == 10 {
            drop(stage);
            let outcome =
                tracing::trace_span!(target: crate::ai::diagnostics::TARGET,"landing_check")
                    .in_scope(|| {
                        landing_outcome(
                            ctx,
                            &forecast,
                            goal,
                            corridor,
                            tick + 1,
                            observation.pose.yaw,
                        )
                    })?;
            // Resource/ranking rejection cannot be rescued by a ground
            // continuation. Apply resource and ranking bounds
            // before paying to verify that continuation.
            if !accept(outcome) {
                return None;
            }
            // The scoring flight itself is already checked through its upright
            // landing/award. Keep that prefix if the next checkpoint is farther
            // away than the continuation horizon instead of discarding the
            // forecast's commands and executing a different feedback sequence.
            let route = if checkpoint.is_some()
                && let Some(controllers) = controllers
            {
                let landing_commands = commands.clone();
                match super::route::continue_after_landing(
                    ctx,
                    config,
                    controllers,
                    memory,
                    super::route::Prefix {
                        forecast,
                        progress,
                        commands,
                    },
                    horizon - tick - 1,
                ) {
                    Ok(route) => Some(route),
                    Err(super::route::Failure::Horizon) => {
                        super::super::execution::Execution::new(landing_commands)
                    }
                    Err(super::route::Failure::Bypass | super::route::Failure::Unsafe) => {
                        return None;
                    }
                }
            } else {
                None
            };
            return Some((outcome, route));
        }
    }
    prefix.reject_unprepared();
    None
}

fn landing_outcome(
    ctx: &Context<'_>,
    forecast: &crate::forecast::MotionForecast<'_>,
    goal: Option<DriveGoal>,
    corridor: Option<u16>,
    elapsed: u32,
    heading: f32,
) -> Option<Outcome> {
    if forecast.dynamics().capsized {
        return None;
    }
    let p = forecast.position();
    let route_distance = if let Some(route) = ctx.geometry().project(p, heading, ctx.progress) {
        // A power award is not useful if the flight abandons the
        // racing corridor. When already displaced, allow a landing
        // which improves that displacement rather than demanding an
        // immediately perfect return to the road.
        if goal.is_some_and(|g| {
            matches!(
                g.kind,
                super::super::GoalKind::Race | super::super::GoalKind::Power(_)
            )
        }) && corridor.is_some_and(|width| {
            let initial_offset = ctx.me.route.map_or(0.0, |p| p.lateral_offset.abs());
            route.lateral_offset.abs() > f32::from(width).max(initial_offset)
        }) {
            return None;
        }
        f64::from(route.distance - route.lateral_offset.abs())
    } else if let Some(goal) = goal {
        -super::super::distance(p, [goal.target[0] as f32, goal.target[2] as f32])
    } else {
        0.0
    };
    Some(Outcome {
        power: forecast.dynamics().power,
        damage: forecast
            .dynamics()
            .hitmag
            .saturating_sub(ctx.prediction?.dynamics.hitmag),
        reserve: (forecast.dynamics().xtpower as f32
            - forecast.integration().power_boost_remainder)
            .max(0.0)
            / crate::race::LEGACY_UPDATES_PER_SECOND,
        progress: route_distance,
        ticks: elapsed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_damage_free_resource_goal_is_sufficient_to_stop_searching() {
        let config = Stunts {
            power_below: 98,
            reserve_below_ms: 2000,
            ..Stunts::default()
        };
        let sufficient = Outcome {
            power: 98.0,
            reserve: 4.0,
            damage: 0,
            progress: 0.0,
            ticks: 1,
        };
        assert!(sufficient.sufficient(&config));
        assert!(
            !Outcome {
                power: 95.0,
                ..sufficient
            }
            .sufficient(&config)
        );
        assert!(
            !Outcome {
                reserve: 0.0,
                ..sufficient
            }
            .sufficient(&config)
        );
        assert!(
            !Outcome {
                damage: 1,
                ..sufficient
            }
            .sufficient(&config)
        );
    }
    #[test]
    fn preparation_holds_use_wall_time_and_the_existing_commitment_budget() {
        for hz in [21, 120] {
            let holds: Vec<_> = preparations(2200, hz).collect();
            assert!(holds[0].is_none());
            assert_eq!(holds.len(), 13);
            for (group, milliseconds) in holds[1..]
                .as_chunks::<3>()
                .0
                .iter()
                .zip([250, 500, 1000, 2000])
            {
                for (hold, buttons) in
                    group
                        .iter()
                        .zip([Input::UP | Input::DOWN, Input::DOWN, Input::UP])
                {
                    let hold = hold.unwrap();
                    assert_eq!(hold.ticks, ticks(milliseconds, hz));
                    assert_eq!(hold.control, input(Input::HANDBRAKE | buttons));
                }
            }
            assert_eq!(preparations(249, hz).count(), 1);
            assert_eq!(preparations(250, hz).count(), 4);
        }
    }
}

#[cfg(test)]
#[path = "lift/preparation_tests.rs"]
mod preparation_tests;
