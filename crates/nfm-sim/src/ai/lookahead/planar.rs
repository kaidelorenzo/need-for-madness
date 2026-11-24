//! Local steering estimate: authored wheel actuator, yaw and bounded tyre grip.
//! It predicts neither support/contact changes nor collisions, damage or stunts.
use super::{ControlPlan, Corridor, Score, candidates, input, ticks};
use crate::{
    ai::{Context, GoalKind, config::Lookahead, planning::Plan},
    input::Input,
};

struct Motion {
    body: crate::legacy_physics::Body,
    dynamics: crate::legacy_physics::VehicleDynamics,
    position: [f32; 3],
    velocity: [f32; 2],
    steering: f32,
    yaw: f32,
    yaw_sin_cos: [f32; 2],
    dt: f32,
    skid_retention: f32,
    pitch_projection: f32,
}
impl Motion {
    fn new(ctx: &Context<'_>) -> Option<Self> {
        let source = ctx.prediction?;
        let dt = crate::race::LEGACY_UPDATES_PER_SECOND / ctx.hz as f32;
        let yaw = ctx.me.pose.yaw;
        let radians = yaw.to_radians();
        Some(Self {
            body: source.body.clone(),
            dynamics: crate::legacy_physics::VehicleDynamics {
                speed: ctx.me.speed,
                power: ctx.me.power,
                ..Default::default()
            },
            position: ctx.me.position,
            velocity: [ctx.me.velocity[0], ctx.me.velocity[2]],
            steering: ctx.me.steering,
            yaw,
            yaw_sin_cos: [libm::sinf(radians), libm::cosf(radians)],
            dt,
            skid_retention: libm::powf(0.99, dt),
            // This local model holds pitch fixed throughout its forecast.
            pitch_projection: libm::cosf(ctx.me.attitude[1].to_radians()).abs(),
        })
    }
    fn step(&mut self, ctx: &Context<'_>, control: Input, surface: f32) {
        let h = self.dt;
        // Mad.drive predicts travel before updating tyre velocities with grip.
        // Keep that phase: the new velocity belongs to the following tick.
        for axis in 0..2 {
            self.position[axis * 2] += self.velocity[axis] * h;
        }
        let cd = ctx.me.handling;
        let speed = self.dynamics.speed;
        self.dynamics.accelerate(control, cd);
        self.dynamics.speed = speed + (self.dynamics.speed - speed) * h;
        let left = control.pressed(Input::LEFT);
        let right = control.pressed(Input::RIGHT);
        if right {
            self.steering = (self.steering - cd.turn as f32 * h).max(-36.0);
        }
        if left {
            self.steering = (self.steering + cd.turn as f32 * h).min(36.0);
        }
        if !left && !right {
            let release = if self.dynamics.speed.abs() < 10.0 {
                1.0
            } else {
                (cd.turn * 2) as f32
            } * h;
            self.steering -= self.steering.clamp(-release, release);
        }
        let denominator = crate::ai::motion::steering_denominator(self.dynamics.speed);
        let yaw_rate = self.steering / denominator;
        self.yaw += yaw_rate * h;
        let mut grip = cd.grip - yaw_rate.abs() * self.dynamics.speed / 250.0;
        if control.pressed(Input::HANDBRAKE) {
            grip -= yaw_rate.abs() * 4.0;
        }
        if grip < cd.grip {
            self.dynamics.speed *= self.skid_retention;
        }
        grip = (grip * surface).max(cd.minimum_grip) * h;
        let radians = self.yaw.to_radians();
        // Share this orientation with the footprint sweep after the step.
        self.yaw_sin_cos = [libm::sinf(radians), libm::cosf(radians)];
        // Canonical heading already includes the source inverted-pitch half-turn.
        let pitch = self.pitch_projection;
        let target = [
            -self.dynamics.speed * self.yaw_sin_cos[0] * pitch,
            -self.dynamics.speed * self.yaw_sin_cos[1] * pitch,
        ];
        self.dynamics.speed -= self.dynamics.speed.clamp(-0.5 * h, 0.5 * h);
        for (axis, desired) in target.into_iter().enumerate() {
            self.velocity[axis] += (desired - self.velocity[axis]).clamp(-grip, grip);
        }
        self.body.x = self.position[0];
        self.body.z = -self.position[2];
        self.dynamics.scx.fill(self.velocity[0]);
        self.dynamics.scz.fill(-self.velocity[1]);
    }
}

struct Environment<'a> {
    sweep: crate::ai::perception::GroundSweep<'a>,
    materials: Vec<crate::legacy_physics::Tracker>,
    traffic: traffic::Forecast<'a>,
}
impl<'a> Environment<'a> {
    fn grip_at(&self, position: [f32; 3]) -> f32 {
        let point = [position[0], -position[2]];
        let skid = crate::legacy_physics::surface_skid(&self.materials, point);
        crate::ai::perception::grip_scale(skid)
    }
    fn new(ctx: &'a Context<'_>, horizon_ms: u16) -> Option<Self> {
        let _span = tracing::trace_span!(target: crate::ai::diagnostics::TARGET,
            "planar_environment", tick=ctx.progress.elapsed_ticks, player=ctx.me.id.0)
        .entered();
        let speed = ctx
            .me
            .max_speed()
            .max(ctx.me.speed.abs())
            .max(ctx.me.velocity[0].hypot(ctx.me.velocity[2]));
        let range = speed * crate::race::LEGACY_UPDATES_PER_SECOND * f32::from(horizon_ms) / 1000.0;
        let geometry = ctx.prediction?.body.geometry;
        let footprint = geometry
            .keyx
            .into_iter()
            .zip(geometry.keyz)
            .map(|(x, z)| (x as f32).hypot(z as f32))
            .fold(ctx.me.radius, f32::max);
        let foot = [
            ctx.me.position[0],
            ctx.me.position[1] - ctx.me.wheel_offset,
            ctx.me.position[2],
        ];
        let sweep = ctx.geometry().ground_sweep(
            foot,
            range + footprint,
            ctx.me.radius + ctx.me.wheel_offset,
        );
        let materials = ctx
            .geometry()
            .material_window(ctx.me.position, range + footprint);
        Some(Self {
            sweep,
            materials,
            traffic: traffic::Forecast::empty(ctx.hz),
        })
    }
}

/// Ordinary feedback through a flat local ground estimate. No full vehicle forecasts.
pub(in crate::ai) fn feedback_endpoint(
    ctx: &Context<'_>,
    driving: &crate::ai::config::Driving,
    horizon_ms: u16,
    plan: &Plan,
) -> Option<[f32; 3]> {
    let environment = Environment::new(ctx, horizon_ms)?;
    let sweep = &environment.sweep;
    let mut motion = Motion::new(ctx)?;
    let mut car = ctx.me.clone();
    let mut previous = wheel_points(ctx, &motion);
    let mut passage = ctx
        .track
        .next_checkpoint(ctx.progress)
        .filter(|_| plan.kind == GoalKind::Race)
        .map(|gate| crate::ai::checkpoint::Passage::on_track(ctx, gate, &motion.body));
    for _ in 0..ticks(horizon_ms, ctx.hz) {
        car.position = motion.position;
        car.pose.position = motion.position;
        car.pose.yaw = motion.yaw;
        car.speed = motion.dynamics.speed;
        car.steering = motion.steering;
        car.velocity = [motion.velocity[0], 0.0, motion.velocity[1]];
        let control = crate::ai::planning::clearance::control(&car, driving, plan);
        motion.step(ctx, control, environment.grip_at(motion.position));
        let next = wheel_points(ctx, &motion);
        if sweep.blocked(previous, next, 0.0) {
            return None;
        }
        if passage
            .as_mut()
            .is_some_and(|p| p.misses_at(ctx, &motion.body, &motion.dynamics, motion.position))
        {
            return None;
        }
        previous = next;
    }
    Some(motion.position)
}

pub(super) fn control(
    ctx: &Context<'_>,
    config: &Lookahead,
    path: &Plan,
    kind: GoalKind,
    baseline: Input,
) -> Option<ControlPlan> {
    predict(ctx, config, path, kind, baseline, true)
}

pub(super) fn feedback(
    ctx: &Context<'_>,
    config: &Lookahead,
    path: &Plan,
    kind: GoalKind,
    baseline: Input,
) -> Option<ControlPlan> {
    let slope = ctx
        .geometry()
        .surface_below(ctx.me.position)
        .is_some_and(|s| s.normal[0] != 0.0 || s.normal[2] != 0.0);
    if !ctx.me.contact.wheel_support || slope {
        return None;
    }
    predict(ctx, config, path, kind, baseline, false)
}

fn predict(
    ctx: &Context<'_>,
    config: &Lookahead,
    path: &Plan,
    kind: GoalKind,
    baseline: Input,
    qualify: bool,
) -> Option<ControlPlan> {
    let first = ticks(config.replan_ms, ctx.hz);
    let horizon = ticks(config.horizon_ms, ctx.hz);
    let corridor = Corridor::new(ctx, path, kind);
    let mut environment = Environment::new(ctx, config.horizon_ms)?;
    environment.traffic = traffic::Forecast::new(ctx, path);
    let mut best: Option<(ControlPlan, Score)> = None;
    let mut baseline_safe = false;
    for candidate in candidates(baseline, first, horizon, kind)
        .into_iter()
        .filter(|p| !p.brake_first)
    {
        let Some(score) = evaluate(
            ctx,
            candidate,
            horizon,
            corridor,
            path.speed,
            kind,
            &environment,
        ) else {
            continue;
        };
        if candidate.first == baseline && candidate.later == baseline && !candidate.brake_first {
            baseline_safe = score.safety() == (false, 0) && !score.bypassed_gate;
        }
        if best.is_none_or(|(_, old)| score.better(old)) {
            best = Some((candidate, score));
        }
    }
    let (mut moving, mut score) = best?;
    if baseline_safe
        && ctx.me.contact.wheel_support
        && !ctx.me.contact.capsized
        && kind == GoalKind::Race
        && !score.bypassed_gate
        && score.missed_gate
        && score.distance >= corridor.distance(ctx.me.position, false).0
    {
        return None;
    }
    if score.safety() == (false, 0) && !score.bypassed_gate {
        return Some(moving);
    }
    if score.hazards.contact && !qualify {
        // The horizontal estimate cannot disprove a contact-dependent path.
        // Live obstacle feedback remains active; route qualification stays slow.
        return None;
    }
    if score.hazards.contact
        && qualify
        && let Some(plan) = qualify_feedback(
            ctx,
            baseline,
            first,
            horizon,
            corridor,
            path,
            &environment.traffic,
        )
    {
        return Some(plan);
    }
    // Slow down for a predicted physical hazard or a gate bypass, not merely
    // because a short horizon rewards parking instead of beginning a turn.
    let traffic_brake = score.traffic_only();
    for candidate in candidates(baseline, first, horizon, kind)
        .into_iter()
        .filter(|p| p.brake_first)
    {
        if let Some(stopped) = evaluate(
            ctx,
            candidate,
            horizon,
            corridor,
            path.speed,
            kind,
            &environment,
        ) && stopped.better(score)
        {
            moving = candidate;
            score = stopped;
        }
    }
    let brake = input(Input::DOWN | baseline.bits() & (Input::LEFT | Input::RIGHT));
    let mut braking = ControlPlan::new(brake, brake, horizon);
    braking.brake_first = true;
    let stopped = evaluate(
        ctx,
        braking,
        horizon,
        corridor,
        path.speed,
        kind,
        &environment,
    )?;
    let mut selected = if stopped.better(score) {
        braking
    } else {
        moving
    };
    selected.traffic_brake = selected.brake_first && traffic_brake;
    Some(selected)
}

/// Coupled terrain qualification is only available in the planning loop.
fn qualify_feedback(
    ctx: &Context<'_>,
    baseline: Input,
    first: u32,
    horizon: u32,
    corridor: Corridor,
    path: &Plan,
    traffic: &traffic::Forecast<'_>,
) -> Option<ControlPlan> {
    let candidate = ControlPlan::new(baseline, baseline, first);
    let initial = ctx.forecast()?;
    let checkpoint = ctx
        .track
        .next_checkpoint(ctx.progress)
        .filter(|_| path.kind == GoalKind::Race)
        .map(|gate| (gate, ctx));
    let actual = tracing::trace_span!(target: crate::ai::diagnostics::TARGET, "ground_qualification", steps=horizon)
        .in_scope(|| super::evaluate(&initial, candidate, horizon, corridor, path.speed, checkpoint,
            super::Checks { traffic: Some(traffic), ..Default::default() }))?;
    (actual.safety() == (false, 0) && !actual.bypassed_gate).then_some(candidate)
}

fn evaluate(
    ctx: &Context<'_>,
    mut plan: ControlPlan,
    horizon: u32,
    path: Corridor,
    speed_limit: f32,
    kind: GoalKind,
    environment: &Environment<'_>,
) -> Option<Score> {
    let mut work = crate::ai::diagnostics::WorkSpan::new(tracing::trace_span!(
        target: crate::ai::diagnostics::TARGET, "planar_candidate",
        tick=ctx.progress.elapsed_ticks, player=ctx.me.id.0,
        walls=environment.sweep.wall_count(), materials=environment.materials.len(),
        steps=tracing::field::Empty));
    let sweep = &environment.sweep;
    let mut motion = Motion::new(ctx)?;
    let gate = ctx
        .track
        .next_checkpoint(ctx.progress)
        .filter(|_| kind == GoalKind::Race);
    let mut passage = gate.map(|g| crate::ai::checkpoint::Passage::on_track(ctx, g, &motion.body));
    #[allow(
        clippy::float_cmp,
        reason = "Both coordinates come from the same authored integer corner"
    )]
    let gate_at_corner = gate.is_some_and(|g| path.corner == [g.x as f32, -g.z as f32]);
    let (mut blocked, mut bypassed, mut deviation) = (false, false, 0.0_f64);
    let mut impact_speed = 0.0;
    let mut unsafe_traffic = false;
    let mut collected = gate.is_none();
    let metric = path.metric();
    // Motion changes only in step(): the previous endpoint is the next
    // sweep's start, including its exact floating-point rotation results.
    let mut previous = wheel_points(ctx, &motion);
    for tick in 0..horizon {
        work.step();
        let control = plan.take(motion.dynamics.speed, speed_limit);
        let from = motion.position;
        motion.step(ctx, control, environment.grip_at(motion.position));
        unsafe_traffic |= environment.traffic.blocked(from, motion.position, tick);
        if plan.brake_first
            && plan.switch_after < horizon
            && tick < plan.switch_after
            && motion.dynamics.speed <= 3.0
        {
            return None;
        }
        let current = wheel_points(ctx, &motion);
        blocked |= sweep.blocked(previous, current, 0.0);
        previous = current;
        if blocked || unsafe_traffic {
            impact_speed = motion.velocity[0].hypot(motion.velocity[1]);
            // The model has no collision response: do not rank fictitious travel through the wall.
            break;
        }
        if let Some(p) = &mut passage {
            bypassed |= p.misses_at(ctx, &motion.body, &motion.dynamics, motion.position);
            collected |= p.collected();
        }
        deviation = deviation.max(
            metric
                .distance(motion.position, !gate_at_corner || collected)
                .1,
        );
    }
    let (remaining, lateral) = metric.distance(motion.position, !gate_at_corner || collected);
    #[cfg(test)]
    super::trace::record(super::trace::Sample {
        tick: ctx.progress.elapsed_ticks,
        first: plan.first.bits(),
        later: plan.later.bits(),
        endpoint: motion.position,
        velocity: motion.velocity,
        remaining,
        lateral,
        corner: path.corner,
        terminal: remaining + lateral,
        deviation,
        blocked,
        traffic_blocked: unsafe_traffic,
    });
    Some(Score {
        hazards: super::Hazards {
            contact: blocked,
            traffic: unsafe_traffic,
        },
        damage: 0,
        impact_speed,
        bypassed_gate: bypassed,
        missed_gate: !collected,
        distance: remaining + lateral + deviation,
    })
}

fn wheel_points(ctx: &Context<'_>, motion: &Motion) -> [[f32; 3]; 4] {
    let geometry = motion.body.geometry;
    let [sin, cos] = motion.yaw_sin_cos;
    std::array::from_fn(|k| {
        [
            motion.position[0] + geometry.keyx[k] as f32 * cos - geometry.keyz[k] as f32 * sin,
            motion.position[1] - ctx.me.wheel_offset,
            motion.position[2] - geometry.keyx[k] as f32 * sin - geometry.keyz[k] as f32 * cos,
        ]
    })
}

#[cfg(test)]
mod tests;

pub(super) mod traffic;
