//! Receding-horizon input selection with planar estimates or the full-physics reference.
pub(super) mod planar;
#[cfg(test)]
pub(crate) mod trace;
use super::{Context, GoalKind, config::Lookahead, input, planning::Plan, ticks};
use crate::{forecast::MotionForecast, input::Input};
use tracing::{Instrument, instrument::WithSubscriber};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ControlPlan {
    first: Input,
    later: Input,
    switch_after: u32,
    elapsed: u32,
    brake_first: bool,
    traffic_brake: bool,
}
impl ControlPlan {
    fn new(first: Input, later: Input, switch_after: u32) -> Self {
        Self {
            first,
            later,
            switch_after,
            elapsed: 0,
            brake_first: false,
            traffic_brake: false,
        }
    }
    pub fn rewind(&mut self) {
        self.elapsed = self.elapsed.saturating_sub(1);
    }
    pub fn brakes_for_traffic(self) -> bool {
        self.traffic_brake
    }
    pub fn take(&mut self, speed: f32, limit: f32) -> Input {
        let control = if self.elapsed < self.switch_after {
            self.first
        } else {
            self.later
        };
        let stopping = self.brake_first && self.elapsed < self.switch_after;
        let limit = if stopping { 0.0 } else { limit };
        self.elapsed = self.elapsed.saturating_add(1);
        // Steering is planned; throttle remains feedback-controlled each tick.
        // Down is also reverse, so a held braking sample must stop at its limit.
        let bits = control.bits() & !(Input::UP | Input::DOWN);
        if stopping && speed.abs() <= 3.0 {
            return input(bits | Input::HANDBRAKE);
        }
        input(
            bits | if speed > limit + 3.0 {
                Input::DOWN
            } else {
                Input::UP
            },
        )
    }
    pub fn digest(self, d: &mut crate::digest::Digest) {
        d.byte(self.first.bits());
        d.byte(self.later.bits());
        d.u32(self.switch_after);
        d.u32(self.elapsed);
        d.flag(self.brake_first);
        d.flag(self.traffic_brake);
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
struct Hazards {
    contact: bool,
    traffic: bool,
}
#[derive(Default)]
struct Checks<'a> {
    bound: Option<(bool, i32)>,
    traffic: Option<&'a planar::traffic::Forecast<'a>>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct Score {
    hazards: Hazards,
    damage: i32,
    /// First-contact speed for planar estimates; source forecasts use actual damage.
    impact_speed: f32,
    bypassed_gate: bool,
    missed_gate: bool,
    distance: f64,
}
impl Score {
    fn traffic_only(self) -> bool {
        self.hazards.traffic && !self.hazards.contact && !self.bypassed_gate
    }
    fn safety(self) -> (bool, i32) {
        (self.hazards.contact || self.hazards.traffic, self.damage)
    }
    fn better(self, other: Self) -> bool {
        self.safety()
            .cmp(&other.safety())
            .then_with(|| self.impact_speed.total_cmp(&other.impact_speed))
            .then_with(|| self.bypassed_gate.cmp(&other.bypassed_gate))
            .then_with(|| self.missed_gate.cmp(&other.missed_gate))
            .then_with(|| self.distance.total_cmp(&other.distance))
            .is_lt()
    }
}

/// Fast steering cannot start full-physics qualification or search for routes.
pub(super) fn feedback(
    ctx: &Context<'_>,
    config: &Lookahead,
    path: &Plan,
    kind: GoalKind,
    baseline: Input,
) -> Option<ControlPlan> {
    let _span = tracing::trace_span!(target: crate::ai::diagnostics::TARGET,
        "steering_feedback", tick=ctx.progress.elapsed_ticks, player=ctx.me.id.0)
    .entered();
    planar::feedback(ctx, config, path, kind, baseline)
}

pub(super) fn control(
    ctx: &Context<'_>,
    config: &Lookahead,
    path: &Plan,
    kind: GoalKind,
    baseline: Input,
) -> Option<ControlPlan> {
    let span = tracing::trace_span!(target: crate::ai::diagnostics::TARGET,
        "ground_steering", tick=ctx.progress.elapsed_ticks, player=ctx.me.id.0,
        candidates=tracing::field::Empty, horizon=tracing::field::Empty);
    let _entered = span.enter();
    if config.model == super::config::GroundModel::Planar {
        return planar::control(ctx, config, path, kind, baseline);
    }
    let initial = ctx.forecast()?;
    let first = ticks(config.replan_ms, ctx.hz);
    let horizon = ticks(config.horizon_ms, ctx.hz);
    let corridor = Corridor::new(ctx, path, kind);
    let checkpoint = ctx
        .track
        .next_checkpoint(ctx.progress)
        .filter(|_| kind == GoalKind::Race)
        .map(|gate| (gate, ctx));
    let traffic = planar::traffic::Forecast::new(ctx, path);
    let candidates = candidates(baseline, first, horizon, kind);
    span.record("candidates", candidates.len());
    span.record("horizon", horizon);
    // Each rollout owns an independent cloned forecast. A dedicated pool
    // avoids nesting work in Bevy's ECS pool, while collecting by candidate
    // index keeps the final comparison and selected control deterministic.
    let mut scored = super::parallel::POOL.scope(|scope| {
        for (index, candidate) in candidates.iter().copied().enumerate() {
            let initial = &initial;
            let speed_limit = path.speed;
            let traffic = &traffic;
            scope.spawn(
                async move {
                    let score = evaluate(
                        initial,
                        candidate,
                        horizon,
                        corridor,
                        speed_limit,
                        checkpoint,
                        Checks {
                            traffic: Some(traffic),
                            ..Default::default()
                        },
                    );
                    (index, candidate, score)
                }
                .in_current_span()
                .with_current_subscriber(),
            );
        }
    });
    scored.sort_by_key(|(index, _, _)| *index);
    let mut best: Option<(ControlPlan, Score)> = None;
    let mut baseline_safe = false;
    for (_, candidate, score) in scored {
        let Some(score) = score else {
            continue;
        };
        if candidate.first == baseline && candidate.later == baseline && !candidate.brake_first {
            baseline_safe = score.safety() == (false, 0) && !score.bypassed_gate;
        }
        if best.is_none_or(|(_, previous)| score.better(previous)) {
            best = Some((candidate, score));
        }
    }
    let (moving, score) = best?;
    let initial_cost = corridor.distance(ctx.me.position, false).0;
    // A short horizon can prefer less backward movement over beginning a
    // necessary turn. For advisory racing lines, retain feasible feedback if
    // no candidate improves the current cost. Literal resource approaches
    // keep their own alignment constraints. Ground steering additionally needs
    // actual wheel contact and an uncapsized chassis in the source solver.
    if baseline_safe
        && ctx.me.contact.wheel_support
        && !ctx.me.contact.capsized
        && checkpoint.is_some()
        && !score.bypassed_gate
        && score.missed_gate
        && score.distance >= initial_cost
    {
        return None;
    }
    if score.safety() == (false, 0) && !score.bypassed_gate {
        return Some(moving);
    }
    // Braking can avoid a physical hazard or an imminent missed checkpoint.
    // Do not stop merely to improve distance to a guidance point: necessary
    // turnarounds can initially move farther away from it.
    let brake = input(Input::DOWN | (baseline.bits() & (Input::LEFT | Input::RIGHT)));
    let mut braking = ControlPlan::new(brake, brake, horizon);
    braking.brake_first = true;
    braking.traffic_brake = score.traffic_only();
    let Some(stopped) = evaluate(
        &initial,
        braking,
        horizon,
        corridor,
        path.speed,
        checkpoint,
        Checks {
            bound: Some(score.safety()),
            traffic: Some(&traffic),
        },
    ) else {
        return Some(moving);
    };
    if stopped.better(score) {
        Some(braking)
    } else {
        Some(moving)
    }
}
fn candidates(baseline: Input, first: u32, horizon: u32, kind: GoalKind) -> Vec<ControlPlan> {
    super::distinct(candidate_plans(baseline, first, horizon, kind))
}

fn candidate_plans(baseline: Input, first: u32, horizon: u32, kind: GoalKind) -> Vec<ControlPlan> {
    let throttle = baseline.bits() & !(Input::LEFT | Input::RIGHT);
    let baseline_steer = baseline.bits() & (Input::LEFT | Input::RIGHT);
    let steering = [baseline_steer, 0, Input::LEFT, Input::RIGHT];
    let mut candidates = Vec::with_capacity(16);
    for (index, &steer) in steering.iter().enumerate() {
        if steering[..index].contains(&steer) {
            continue;
        }
        for later in [0, Input::LEFT, Input::RIGHT] {
            candidates.push(ControlPlan::new(
                input(throttle | steer),
                input(throttle | later),
                first,
            ));
        }
    }
    // Search frequency is not actuator resolution. A pulse can release before
    // the next search, preserving fine steering even with an amortized budget.
    for duration in [1, (first / 2).max(1)] {
        for steer in [Input::LEFT, Input::RIGHT] {
            candidates.push(ControlPlan::new(
                input(throttle | steer),
                input(throttle),
                duration,
            ));
        }
    }
    // A brief slowdown can make a missed gate reachable without a full stop.
    // Forecast and compare it as an ordinary control sequence; pulses which
    // would park the car are rejected below.
    if kind == GoalKind::Race {
        for steer in [0, Input::LEFT, Input::RIGHT] {
            let mut pulse = ControlPlan::new(
                input(Input::DOWN | steer),
                input(Input::UP | steer),
                first.min(horizon.saturating_sub(1)),
            );
            pulse.brake_first = true;
            candidates.push(pulse);
        }
    }
    candidates
}

fn evaluate(
    initial: &MotionForecast<'_>,
    mut plan: ControlPlan,
    horizon: u32,
    path: Corridor,
    speed_limit: f32,
    checkpoint: Option<(&crate::race::Checkpoint, &Context<'_>)>,
    checks: Checks<'_>,
) -> Option<Score> {
    let mut forecast = initial.clone();
    let mut blocked = false;
    let mut unsafe_traffic = false;
    let mut reached_gate = checkpoint.is_none();
    let mut passage = checkpoint
        .map(|(gate, ctx)| super::checkpoint::Passage::on_track(ctx, gate, initial.body()));
    let mut bypassed_gate = false;
    // Only a gate at this corner forbids advancing to the outgoing leg.
    // Other corners are disposable guidance, but collecting the real gate is
    // still valuable even when an obstacle planner supplied this path.
    #[allow(
        clippy::float_cmp,
        reason = "Both gate coordinates and corridor corners originate from integer authored positions"
    )]
    let gate_at_corner =
        checkpoint.is_some_and(|(gate, _)| path.corner == [gate.x as f32, -gate.z as f32]);
    let mut deviation = 0.0_f64;
    let rolling_slowdown = plan.brake_first && plan.switch_after < horizon;
    let metric = path.metric();
    for tick in 0..horizon {
        let from = forecast.position();
        forecast.step(plan.take(forecast.dynamics().speed, speed_limit));
        unsafe_traffic |= checks
            .traffic
            .is_some_and(|screen| screen.blocked(from, forecast.position(), tick));
        if rolling_slowdown && tick < plan.switch_after && forecast.dynamics().speed <= 3.0 {
            return None;
        }
        blocked |= forecast.wall_contact() || forecast.dynamics().is_destroyed();
        // Contact is sticky and damage cannot decrease in an isolated motion
        // forecast (repair rules are outside it). This is a monotonic lower
        // bound: once worse than an existing candidate, this branch cannot win.
        let damage = forecast
            .dynamics()
            .hitmag
            .saturating_sub(initial.dynamics().hitmag)
            .max(0);
        if checks
            .bound
            .is_some_and(|limit| (blocked || unsafe_traffic, damage) > limit)
        {
            return None;
        }
        if let (Some(passage), Some((_, ctx))) = (&mut passage, checkpoint) {
            bypassed_gate |= passage.misses(ctx, &forecast);
        }
        reached_gate |= checkpoint.is_some_and(|(gate, _)| {
            crate::rules::crossed_checkpoint(forecast.body(), forecast.dynamics(), gate)
        });
        deviation = deviation.max(
            metric
                .distance(forecast.position(), !gate_at_corner || reached_gate)
                .1,
        );
    }
    let (remaining, lateral) =
        metric.distance(forecast.position(), !gate_at_corner || reached_gate);
    Some(Score {
        hazards: Hazards {
            contact: blocked || forecast.dynamics().capsized,
            traffic: unsafe_traffic,
        },
        impact_speed: 0.0,
        bypassed_gate,
        missed_gate: !reached_gate,
        damage: forecast
            .dynamics()
            .hitmag
            .saturating_sub(initial.dynamics().hitmag)
            .max(0),
        distance: remaining + lateral + deviation,
    })
}
#[derive(Clone, Copy)]
struct Corridor {
    origin: [f32; 2],
    corner: [f32; 2],
    end: [f32; 2],
}
impl Corridor {
    fn new(ctx: &Context<'_>, path: &Plan, kind: GoalKind) -> Self {
        let resource = matches!(kind, GoalKind::Power(_) | GoalKind::Repair(_));
        Self {
            origin: if kind == GoalKind::Race || resource {
                [ctx.me.position[0], ctx.me.position[2]]
            } else {
                path.origin
            },
            // Resource entries are advisory. The path follower has already
            // rounded their corner; evaluating the old sharp polyline fights
            // that steering target. Required race gates retain actual arrival.
            corner: if resource { path.target } else { path.arrival }.map(|v| v as f32),
            end: path.next.unwrap_or(path.arrival).map(|v| v as f32),
        }
    }

    fn metric(self) -> CorridorMetric {
        let incoming = SegmentMetric::new(self.origin, self.corner);
        let outgoing = SegmentMetric::new(self.corner, self.end);
        // The source uses hypot here and sqrt(length²) in projection. Keep
        // those distinct operations: they need not round to the same bit.
        let tail_length = libm::hypot(outgoing.delta[0], outgoing.delta[1]);
        CorridorMetric {
            incoming,
            outgoing,
            tail_length,
        }
    }

    fn distance(self, position: [f32; 3], may_use_outgoing: bool) -> (f64, f64) {
        self.metric().distance(position, may_use_outgoing)
    }
}

/// Geometry shared by all samples of a candidate, not simulation state.
struct CorridorMetric {
    incoming: SegmentMetric,
    outgoing: SegmentMetric,
    tail_length: f64,
}
impl CorridorMetric {
    /// A pending gate keeps the incoming leg active until collection. Avoid
    /// evaluating an outgoing projection that cannot participate in the score.
    fn distance(&self, position: [f32; 3], may_use_outgoing: bool) -> (f64, f64) {
        let first = self.incoming.project(position);
        if !may_use_outgoing {
            return (first.0 + self.tail_length, first.1);
        }
        let second = self.outgoing.project(position);
        if first.1 < second.1 {
            (first.0 + self.tail_length, first.1)
        } else {
            second
        }
    }
}
struct SegmentMetric {
    start: [f32; 2],
    delta: [f64; 2],
    length2: f64,
    length: f64,
}
impl SegmentMetric {
    fn new(start: [f32; 2], end: [f32; 2]) -> Self {
        // Preserve subtraction in f32 before widening, as in the live score.
        let delta = [f64::from(end[0] - start[0]), f64::from(end[1] - start[1])];
        let length2 = delta[0] * delta[0] + delta[1] * delta[1];
        Self {
            start,
            delta,
            length2,
            length: libm::sqrt(length2),
        }
    }
    fn project(&self, position: [f32; 3]) -> (f64, f64) {
        let offset = [
            f64::from(position[0] - self.start[0]),
            f64::from(position[2] - self.start[1]),
        ];
        let fraction = if self.length2 > 0.0 {
            ((offset[0] * self.delta[0] + offset[1] * self.delta[1]) / self.length2).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let lateral = libm::hypot(
            offset[0] - fraction * self.delta[0],
            offset[1] - fraction * self.delta[1],
        );
        (self.length * (1.0 - fraction), lateral)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ai::{
            config::{Lookahead, Profile},
            perception::TrackIndex,
        },
        car::CarDefinition,
        definition::RaceDefinition,
        forecast::MotionSource,
        race::{Simulation, Track},
    };

    #[test]
    fn cached_corridor_geometry_preserves_score_bits_and_gate_choices() {
        let reference = |path: Corridor, position: [f32; 3], may_use_outgoing: bool| {
            let project = |start: [f32; 2], end: [f32; 2]| {
                let delta = [f64::from(end[0] - start[0]), f64::from(end[1] - start[1])];
                let offset = [
                    f64::from(position[0] - start[0]),
                    f64::from(position[2] - start[1]),
                ];
                let length2 = delta[0] * delta[0] + delta[1] * delta[1];
                let fraction = if length2 > 0.0 {
                    ((offset[0] * delta[0] + offset[1] * delta[1]) / length2).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                let lateral = libm::hypot(
                    offset[0] - fraction * delta[0],
                    offset[1] - fraction * delta[1],
                );
                (libm::sqrt(length2) * (1.0 - fraction), lateral)
            };
            let first = project(path.origin, path.corner);
            let second = project(path.corner, path.end);
            if !may_use_outgoing || first.1 < second.1 {
                (
                    first.0
                        + libm::hypot(
                            f64::from(path.end[0] - path.corner[0]),
                            f64::from(path.end[1] - path.corner[1]),
                        ),
                    first.1,
                )
            } else {
                second
            }
        };
        for [origin, corner, end] in [
            [[0.0, 0.0], [0.0, -5000.0], [5000.0, -5000.0]],
            [[-1234.25, 271.5], [341.125, -732.25], [8152.5, 962.125]],
            [[0.0, 0.0]; 3],
            [[1.0, 2.0], [1.0, 2.0], [-8100.0, 350.25]],
            [[2.0, 1.0], [-8100.0, 350.25], [-8100.0, 350.25]],
        ] {
            let path = Corridor {
                origin,
                corner,
                end,
            };
            let metric = path.metric();
            for x in -40..=40 {
                for z in -40..=40 {
                    for outgoing in [false, true] {
                        let position = [x as f32 * 311.25, 123.0, z as f32 * 271.125];
                        let actual = metric.distance(position, outgoing);
                        let expected = reference(path, position, outgoing);
                        assert_eq!(
                            (actual.0.to_bits(), actual.1.to_bits()),
                            (expected.0.to_bits(), expected.1.to_bits())
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn duplicate_short_pulses_do_not_change_the_solver_selected_control() {
        for hz in [21, 120] {
            let definition = RaceDefinition::practice(crate::roster::PlayerCount::new(1).unwrap())
                .with_tick_hz(hz)
                .unwrap();
            let simulation = Simulation::from_definition(&definition);
            let initial = simulation.forecast(crate::race::PlayerId(0)).unwrap();
            let path = Corridor {
                origin: [0.0, 0.0],
                corner: [0.0, -5000.0],
                end: [2000.0, -5000.0],
            };
            let horizon = ticks(600, hz);
            for first in [1, 2, ticks(150, hz)] {
                for steer in [0, Input::LEFT, Input::RIGHT] {
                    let baseline = input(Input::UP | steer);
                    let raw = candidate_plans(baseline, first, horizon, GoalKind::Race);
                    let unique = candidates(baseline, first, horizon, GoalKind::Race);
                    let choose = |plans: &[ControlPlan]| {
                        let mut best: Option<(ControlPlan, Score)> = None;
                        let mut evaluations = 0;
                        for &plan in plans {
                            evaluations += 1;
                            if let Some(score) = evaluate(
                                &initial,
                                plan,
                                horizon,
                                path,
                                500.0,
                                None,
                                Checks::default(),
                            ) && best.is_none_or(|(_, old)| score.better(old))
                            {
                                best = Some((plan, score));
                            }
                        }
                        (
                            best.map(|(plan, score)| {
                                (
                                    plan,
                                    score.safety(),
                                    score.bypassed_gate,
                                    score.missed_gate,
                                    score.distance.to_bits(),
                                )
                            }),
                            evaluations,
                        )
                    };
                    let (reference, before) = choose(&raw);
                    let (optimized, after) = choose(&unique);
                    assert_eq!(reference, optimized, "{hz} Hz first={first} steer={steer}");
                    assert!(after <= before);
                    if first <= 2 {
                        assert_eq!(
                            before - after,
                            if first == 1 { 4 } else { 2 },
                            "duplicate short pulses need no forecast"
                        );
                    }
                    println!("GROUND_SEARCH,{hz},{first},{steer},before={before},after={after}");
                }
            }
        }
    }

    #[test]
    fn avoiding_a_gate_bypass_precedes_short_term_route_distance() {
        let approach = Score {
            impact_speed: 0.0,
            hazards: Hazards::default(),
            damage: 0,
            bypassed_gate: false,
            missed_gate: true,
            distance: 1000.0,
        };
        let bypass = Score {
            bypassed_gate: true,
            distance: 1.0,
            ..approach
        };
        let collected = Score {
            missed_gate: false,
            distance: 2000.0,
            ..approach
        };
        assert!(approach.better(bypass));
        assert!(collected.better(approach));
        assert!(
            bypass.better(Score {
                hazards: Hazards {
                    contact: true,
                    ..Default::default()
                },
                ..collected
            }),
            "checkpoint priority cannot justify a physical hazard"
        );
    }

    #[test]
    fn an_outgoing_road_is_not_progress_past_an_uncleared_gate() {
        let path = Corridor {
            origin: [0.0, 0.0],
            corner: [0.0, -5000.0],
            end: [5000.0, -5000.0],
        };
        let after_gate = [4000.0, 0.0, -5000.0];
        let before_gate = [0.0, 0.0, -4500.0];
        let cost = |p, crossed| {
            let (remaining, lateral) = path.distance(p, crossed);
            remaining + lateral
        };
        assert!(cost(after_gate, true) < cost(before_gate, true));
        assert!(
            cost(after_gate, false) > cost(before_gate, false),
            "a missed gate must still be approached"
        );
    }

    #[test]
    fn a_temporary_detour_does_not_hide_a_reachable_checkpoint() {
        for hz in [21, 120] {
            let definition = definition(hz);
            let mut sim = Simulation::from_definition(&definition);
            sim.step([Input::NEUTRAL]);
            let template = sim.ai_observations()[0].clone();
            let mut start = sim.snapshot();
            start.cars[1].body.x = 100_000.0;
            start.cars[0].body.x = 650.0;
            start.cars[0].body.z = 13_200.0;
            start.cars[0].physics.speed = 200.0;
            start.cars[0].physics.scz.fill(200.0);
            sim.restore(&start);
            let snapshot = sim.snapshot();
            let car = &snapshot.cars[0];
            let source = MotionSource {
                body: &car.body,
                dynamics: &car.physics,
                integration: &car.integration,
                random: &snapshot.random,
                timing: sim.motion_timing(),
            };
            let me = template
                .with_motion(&source.capture(definition.track(), definition.cars()[0].spec()));
            let index = TrackIndex::new(definition.track());
            let ctx = Context {
                planning_lead: 0,
                prediction: Some(source),
                me: &me,
                cars: std::slice::from_ref(&me),
                track: definition.track(),
                index: &index,
                progress: &car.progress,
                race: &snapshot.race,
                hz,
            };
            // The local path would pull us sideways past the edge of a gate
            // which ordinary inputs can collect during this same horizon.
            let path = Plan {
                kind: GoalKind::Race,
                origin: [650.0, -13_200.0],
                target: [4000, -13_200],
                arrival: [2000, -13_200],
                next: Some([4000, -13_200]),
                speed: 500.0,
                handbrake: false,
                checked: None,
                traffic: None,
                traffic_screen: None,
            };
            let settings = Lookahead::default();
            let mut plan = control(
                &ctx,
                &settings,
                &path,
                GoalKind::Race,
                input(Input::UP | Input::RIGHT),
            )
            .unwrap();
            for _ in 0..ticks(settings.horizon_ms, hz) {
                let speed = sim.snapshot().cars[0].physics.speed;
                sim.step([plan.take(speed, path.speed)]);
            }
            assert_eq!(
                sim.snapshot().cars[0].progress.next_checkpoint,
                1,
                "{hz} Hz: actual gate collection must outrank a disposable detour"
            );
        }
    }

    #[test]
    fn a_safety_stop_still_avoids_a_barrier_that_moving_candidates_hit() {
        for hz in [21, 120] {
            let track = Track {
                trackers: [-90, 90]
                    .map(|angle| crate::legacy_physics::Tracker {
                        source_object: None,
                        x: 0,
                        y: 0,
                        z: 600,
                        radx: 5000,
                        rady: 1000,
                        radz: 40,
                        xy: 0,
                        zy: angle,
                        skid: 0,
                        damage: 3,
                        notwall: false,
                    })
                    .to_vec(),
                laps: 15,
                ..Track::default()
            };
            let definition = RaceDefinition::new(track, vec![CarDefinition::tornado(); 2], 0)
                .unwrap()
                .with_bots(1)
                .unwrap()
                .with_ai_profiles(&[Profile {
                    goals: vec![],
                    controllers: vec![],
                }])
                .unwrap()
                .with_tick_hz(hz)
                .unwrap();
            let mut sim = Simulation::from_definition(&definition);
            sim.step([Input::NEUTRAL]);
            let template = sim.ai_observations()[0].clone();
            let mut initial = sim.snapshot();
            initial.cars[0].body.x = 0.0;
            initial.cars[0].body.z = 0.0;
            initial.cars[0].physics.speed = 60.0;
            initial.cars[0].physics.scz.fill(60.0);
            initial.cars[1].body.x = 100_000.0;
            sim.restore(&initial);
            let state = sim.snapshot();
            let car = &state.cars[0];
            let source = MotionSource {
                body: &car.body,
                dynamics: &car.physics,
                integration: &car.integration,
                random: &state.random,
                timing: sim.motion_timing(),
            };
            let me = template
                .with_motion(&source.capture(definition.track(), definition.cars()[0].spec()));
            let index = TrackIndex::new(definition.track());
            let ctx = Context {
                planning_lead: 0,
                prediction: Some(source),
                me: &me,
                cars: std::slice::from_ref(&me),
                track: definition.track(),
                index: &index,
                progress: &car.progress,
                race: &state.race,
                hz,
            };
            let path = Plan {
                kind: GoalKind::Race,
                origin: [0.0, 0.0],
                target: [0, -5000],
                arrival: [0, -5000],
                next: None,
                speed: 500.0,
                handbrake: false,
                checked: None,
                traffic: None,
                traffic_screen: None,
            };
            let settings = Lookahead::default();
            let mut plan =
                control(&ctx, &settings, &path, GoalKind::Race, input(Input::UP)).unwrap();
            assert!(
                plan.brake_first,
                "{hz} Hz collision avoidance should still choose a stop"
            );
            for _ in 0..ticks(settings.horizon_ms, hz) {
                let speed = sim.snapshot().cars[0].physics.speed;
                sim.step([plan.take(speed, path.speed)]);
                assert!(!sim.snapshot().cars[0].touching_wall());
            }
        }
    }

    #[test]
    fn pruning_only_discards_rollouts_with_safety_costs_that_cannot_win() {
        for hz in [21, 120] {
            let definition = RaceDefinition::new(
                Track {
                    trackers: [-90, 90]
                        .map(|angle| crate::legacy_physics::Tracker {
                            source_object: None,
                            x: 0,
                            y: 0,
                            z: 600,
                            radx: 5000,
                            rady: 1000,
                            radz: 40,
                            xy: 0,
                            zy: angle,
                            skid: 0,
                            damage: 3,
                            notwall: false,
                        })
                        .to_vec(),
                    ..Track::default()
                },
                vec![CarDefinition::tornado()],
                0,
            )
            .unwrap()
            .with_tick_hz(hz)
            .unwrap();
            let mut sim = Simulation::from_definition(&definition);
            let original = sim.snapshot();
            let corridor = Corridor {
                origin: [0.0, 0.0],
                corner: [0.0, -5000.0],
                end: [0.0, -5000.0],
            };
            for speed in [0.0, 60.0, 200.0] {
                for z in [0.0, 1000.0] {
                    let mut state = original.clone();
                    state.cars[0].body.x = 0.0;
                    state.cars[0].body.z = z;
                    state.cars[0].physics.speed = speed;
                    state.cars[0].physics.scz.fill(speed);
                    sim.restore(&state);
                    let initial = sim.forecast(crate::race::PlayerId(0)).unwrap();
                    for steering in [0, Input::LEFT, Input::RIGHT] {
                        let plan = ControlPlan::new(
                            input(Input::UP | steering),
                            input(Input::UP),
                            ticks(150, hz),
                        );
                        let horizon = ticks(450, hz);
                        let complete = evaluate(
                            &initial,
                            plan,
                            horizon,
                            corridor,
                            500.0,
                            None,
                            Checks::default(),
                        )
                        .unwrap();
                        for bound in [(false, 0), (false, 100), (true, 0)] {
                            match evaluate(
                                &initial,
                                plan,
                                horizon,
                                corridor,
                                500.0,
                                None,
                                Checks {
                                    bound: Some(bound),
                                    ..Default::default()
                                },
                            ) {
                                Some(result) => assert_eq!(result, complete),
                                None => assert!(
                                    complete.safety() > bound,
                                    "a potentially winning rollout must finish"
                                ),
                            }
                        }
                    }
                }
            }
        }
    }

    fn definition(hz: u32) -> RaceDefinition {
        let track = Track {
            trackers: vec![],
            laps: 15,
            ..Track::default()
        };
        RaceDefinition::new(track, vec![CarDefinition::tornado(); 2], 0)
            .unwrap()
            .with_bots(1)
            .unwrap()
            .with_ai_profiles(&[Profile {
                goals: vec![],
                controllers: vec![],
            }])
            .unwrap()
            .with_tick_hz(hz)
            .unwrap()
    }

    #[test]
    fn resource_steering_scores_the_refined_guide_and_racing_keeps_the_real_gate() {
        let def = definition(120);
        let mut sim = Simulation::from_definition(&def);
        sim.step([Input::NEUTRAL]);
        let snapshot = sim.snapshot();
        let me = sim.ai_observations()[0].clone();
        let index = TrackIndex::new(def.track());
        let ctx = Context {
            planning_lead: 0,
            prediction: None,
            me: &me,
            cars: std::slice::from_ref(&me),
            track: def.track(),
            progress: &snapshot.cars[0].progress,
            race: &snapshot.race,
            index: &index,
            hz: 120,
        };
        let path = Plan {
            kind: GoalKind::Race,
            origin: [-9000.0, 0.0],
            target: [0, 3000],
            arrival: [0, 5000],
            next: Some([5000, 5000]),
            speed: 200.0,
            handbrake: false,
            checked: None,
            traffic: None,
            traffic_screen: None,
        };
        for kind in [GoalKind::Repair(0), GoalKind::Power(0)] {
            let corridor = Corridor::new(&ctx, &path, kind);
            assert_eq!(corridor.corner, [0.0, 3000.0]);
            assert_eq!(corridor.origin, [me.position[0], me.position[2]]);
        }
        assert_eq!(
            Corridor::new(&ctx, &path, GoalKind::Race).corner,
            [0.0, 5000.0]
        );
    }

    #[test]
    fn foresight_starts_turning_early_and_reduces_actual_corner_overshoot() {
        for hz in [21, 120] {
            let definition = definition(hz);
            let mut outcomes = Vec::new();
            for predictive in [false, true] {
                let mut sim = Simulation::from_definition(&definition);
                sim.step([Input::NEUTRAL]);
                let template = sim.ai_observations()[0].clone();
                let mut initial = sim.snapshot();
                initial.cars[1].body.x = 100_000.0;
                initial.cars[0].body.x = 0.0;
                initial.cars[0].body.z = 3500.0;
                initial.cars[0].physics.speed = 200.0;
                initial.cars[0].physics.scz.fill(200.0);
                sim.restore(&initial);
                let index = TrackIndex::new(definition.track());
                let settings = Lookahead::default();
                let period = ticks(settings.replan_ms, hz);
                let mut cached = None;
                let mut maximum = 0.0_f64;
                let mut started_turn = false;
                for tick in 0..hz * 2 {
                    let state = sim.snapshot();
                    let car = &state.cars[0];
                    let source = MotionSource {
                        body: &car.body,
                        dynamics: &car.physics,
                        integration: &car.integration,
                        random: &state.random,
                        timing: sim.motion_timing(),
                    };
                    let forecast = source.capture(definition.track(), definition.cars()[0].spec());
                    let me = template.with_motion(&forecast);
                    let ctx = Context {
                        planning_lead: 0,
                        prediction: Some(source),
                        me: &me,
                        cars: std::slice::from_ref(&me),
                        track: definition.track(),
                        index: &index,
                        progress: &car.progress,
                        race: &state.race,
                        hz,
                    };
                    let passed = car.body.z >= 5000.0;
                    let path = Plan {
                        kind: GoalKind::Race,
                        origin: if passed { [0.0, -5000.0] } else { [0.0, 0.0] },
                        target: if passed { [5000, -5000] } else { [0, -5000] },
                        next: (!passed).then_some([5000, -5000]),
                        arrival: if passed { [5000, -5000] } else { [0, -5000] },
                        speed: 500.0,
                        handbrake: false,
                        checked: None,
                        traffic: None,
                        traffic_screen: None,
                    };
                    let baseline =
                        input(Input::UP | super::super::motion::steer(&me, path.target, 3));
                    let chosen = if predictive {
                        if tick % period == 0 {
                            cached = control(&ctx, &settings, &path, GoalKind::Race, baseline);
                        }
                        cached
                            .as_mut()
                            .map_or(baseline, |plan| plan.take(me.speed, path.speed))
                    } else {
                        baseline
                    };
                    started_turn |= !passed && chosen.pressed(Input::RIGHT);
                    sim.step([chosen]);
                    let actual = sim.snapshot();
                    let p = actual.cars[0].world_pose().position;
                    maximum = maximum.max(
                        Corridor {
                            origin: [0.0, 0.0],
                            corner: [0.0, -5000.0],
                            end: [10000.0, -5000.0],
                        }
                        .distance(p, true)
                        .1,
                    );
                }
                println!(
                    "CORNER hz={hz} predictive={predictive} maximum_error={maximum:.1} early_turn={started_turn}"
                );
                outcomes.push((maximum, started_turn));
            }
            assert!(
                outcomes[1].1,
                "driver should begin steering before the corner"
            );
            assert!(
                outcomes[1].0 < outcomes[0].0,
                "{hz} Hz reactive/predictive corner error: {outcomes:?}"
            );
        }
    }
    #[test]
    fn a_zero_clearance_limit_is_not_an_explicit_stop_and_pulses_release_on_time() {
        let forward = input(Input::UP | Input::LEFT);
        let later = input(Input::UP);
        let mut pulse = ControlPlan::new(forward, later, 1);
        assert!(pulse.take(0.0, 0.0).pressed(Input::UP));
        assert!(!pulse.take(0.0, 0.0).pressed(Input::LEFT));
        let mut braking = ControlPlan::new(forward, later, 10);
        braking.brake_first = true;
        assert!(braking.take(0.0, 0.0).pressed(Input::HANDBRAKE));
        assert!(!braking.take(-1.0, 0.0).pressed(Input::DOWN));
    }
}

#[cfg(test)]
mod turnaround_tests {
    use super::*;
    use crate::{
        ai::{
            Context,
            config::{Lookahead, Profile},
            perception::TrackIndex,
        },
        car::CarDefinition,
        definition::RaceDefinition,
        forecast::MotionSource,
        race::{Simulation, Track},
    };

    #[test]
    fn a_waypoint_behind_the_car_does_not_make_parking_the_cheapest_racing_line() {
        for hz in [21, 120] {
            let definition = RaceDefinition::new(
                Track {
                    trackers: vec![],
                    laps: 15,
                    ..Track::default()
                },
                vec![CarDefinition::tornado(); 2],
                0,
            )
            .unwrap()
            .with_bots(1)
            .unwrap()
            .with_ai_profiles(&[Profile {
                goals: vec![],
                controllers: vec![],
            }])
            .unwrap()
            .with_tick_hz(hz)
            .unwrap();
            let mut sim = Simulation::from_definition(&definition);
            sim.step([Input::NEUTRAL]);
            let template = sim.ai_observations()[0].clone();
            let mut initial = sim.snapshot();
            initial.cars[0].body.x = 0.0;
            initial.cars[0].body.z = 0.0;
            initial.cars[1].body.x = 100_000.0;
            sim.restore(&initial);
            let index = TrackIndex::new(definition.track());
            let settings = Lookahead::default();
            let period = ticks(settings.replan_ms, hz);
            let path = Plan {
                kind: GoalKind::Race,
                origin: [0.0, 0.0],
                target: [0, 8000],
                arrival: [0, 8000],
                next: None,
                speed: 500.0,
                handbrake: false,
                checked: None,
                traffic: None,
                traffic_screen: None,
            };
            let mut cached = None;
            let mut initially_farther = false;
            for tick in 0..hz * 3 {
                let state = sim.snapshot();
                let car = &state.cars[0];
                let source = MotionSource {
                    body: &car.body,
                    dynamics: &car.physics,
                    integration: &car.integration,
                    random: &state.random,
                    timing: sim.motion_timing(),
                };
                let me = template
                    .with_motion(&source.capture(definition.track(), definition.cars()[0].spec()));
                let ctx = Context {
                    planning_lead: 0,
                    prediction: Some(source),
                    me: &me,
                    cars: std::slice::from_ref(&me),
                    track: definition.track(),
                    index: &index,
                    progress: &car.progress,
                    race: &state.race,
                    hz,
                };
                let baseline = input(Input::UP | crate::ai::motion::steer(&me, path.target, 3));
                if tick % period == 0 {
                    cached = control(&ctx, &settings, &path, GoalKind::Race, baseline);
                }
                let chosen = cached
                    .as_mut()
                    .map_or(baseline, |plan| plan.take(me.speed, path.speed));
                assert!(
                    !chosen.pressed(Input::HANDBRAKE),
                    "an empty turnaround must not park"
                );
                initially_farther |= crate::ai::distance(me.position, [0.0, 8000.0]) > 8100.0;
                sim.step([chosen]);
            }
            let position = sim.snapshot().cars[0].world_pose().position;
            assert!(
                initially_farther,
                "turning initially moves away from the point"
            );
            assert!(
                crate::ai::distance(position, [0.0, 8000.0]) < 8000.0,
                "{hz} Hz turnaround makes progress: {position:?}"
            );
        }
    }
}
