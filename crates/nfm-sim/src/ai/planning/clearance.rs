//! Exact rolling reuse of a clearance forecast inside one private candidate.
//! A changed motion/random state or changed future controls rebuilds the proof.
use super::{Context, Driving, Plan};
use crate::{
    forecast::{MotionForecast, MotionSource},
    input::Input,
    legacy_physics::{Body, Integration, PhysicsRandom, Step, VehicleDynamics},
    world::WorldPose,
};
use std::collections::VecDeque;

#[derive(Default)]
pub(in crate::ai) struct ClearanceCache {
    trace: Option<Trace>,
}
struct Sample {
    key: u64,
    random: PhysicsRandom,
    pose: WorldPose,
    speed: f32,
    input: Input,
}
struct State {
    body: Body,
    dynamics: VehicleDynamics,
    integration: Integration,
    random: PhysicsRandom,
    timing: Step,
}
impl State {
    fn capture(source: MotionSource<'_>) -> Self {
        Self {
            body: source.body.clone(),
            dynamics: source.dynamics.clone(),
            integration: source.integration.clone(),
            random: source.random.clone(),
            timing: source.timing,
        }
    }
    fn source(&self) -> MotionSource<'_> {
        MotionSource {
            body: &self.body,
            dynamics: &self.dynamics,
            integration: &self.integration,
            random: &self.random,
            timing: self.timing,
        }
    }
}
struct Trace {
    ticks: u32,
    radius: u32,
    failed: bool,
    samples: VecDeque<Sample>,
    end: State,
    #[cfg(test)]
    simulated: usize,
}
impl ClearanceCache {
    pub fn endpoint(
        &mut self,
        ctx: &Context<'_>,
        driving: &Driving,
        horizon_ms: u16,
        plan: &Plan,
    ) -> Option<[f32; 3]> {
        let source = ctx.prediction?;
        let ticks = super::super::ticks(horizon_ms, ctx.hz);
        let mut trace = self.trace.take();
        if trace
            .as_mut()
            .is_some_and(|trace| !trace.reuse(ctx, driving, ticks, plan))
        {
            trace = None;
        }
        let proof = trace.get_or_insert_with(|| Trace {
            ticks,
            radius: ctx.me.radius.to_bits(),
            failed: false,
            samples: VecDeque::with_capacity(ticks as usize),
            end: State::capture(source),
            #[cfg(test)]
            simulated: 0,
        });
        let position = proof
            .extend(ctx, driving, plan)
            .map(|()| proof.end.body.world_pose().position);
        self.trace = trace;
        position
    }
}
impl Trace {
    fn reuse(&mut self, ctx: &Context<'_>, driving: &Driving, ticks: u32, plan: &Plan) -> bool {
        let Some(source) = ctx.prediction else {
            return false;
        };
        let timing = self.end.timing;
        if self.ticks != ticks
            || self.radius != ctx.me.radius.to_bits()
            || timing.authored_dt.to_bits() != source.timing.authored_dt.to_bits()
            || timing.experimental_scaling != source.timing.experimental_scaling
            || timing.scheduled_roughness != source.timing.scheduled_roughness
            || timing.java_bug_fixes != source.timing.java_bug_fixes
        {
            return false;
        }
        let key = source.key();
        let Some(skip) = self
            .samples
            .iter()
            .position(|sample| sample.key == key && &sample.random == source.random)
        else {
            return false;
        };
        self.samples.drain(..skip);
        let mut car = ctx.me.clone();
        let changed = self.samples.iter().position(|sample| {
            // Pose/speed are the observed inputs of the shared drive primitive.
            car.pose = sample.pose;
            car.position = sample.pose.position;
            car.speed = sample.speed;
            control(&car, driving, plan) != sample.input
        });
        tracing::trace!(target: crate::ai::diagnostics::TARGET, matched_steps = changed.unwrap_or(self.samples.len()), retained_steps = self.samples.len(), changed_controls = changed.is_some(), "clearance reuse");
        changed.is_none()
    }
    fn extend(&mut self, ctx: &Context<'_>, driving: &Driving, plan: &Plan) -> Option<()> {
        if self.failed {
            return None;
        }
        let mut forecast = self.end.source().capture(ctx.track, ctx.me.handling);
        let remaining = self.ticks as usize - self.samples.len();
        let safe = advance(
            ctx,
            driving,
            plan,
            &mut forecast,
            remaining,
            |forecast, input, car| {
                self.samples.push_back(Sample {
                    key: forecast.source().key(),
                    random: forecast.source().random.clone(),
                    pose: car.pose,
                    speed: car.speed,
                    input,
                });
                #[cfg(test)]
                {
                    self.simulated += 1;
                }
            },
        )
        .is_some();
        if !safe {
            self.failed = true;
            return None;
        }
        self.end = State::capture(forecast.source());
        Some(())
    }
}
/// Caches belong to a single immutable track/car candidate, never the live AI.
pub(in crate::ai) fn endpoint(
    ctx: &Context<'_>,
    driving: &Driving,
    horizon_ms: u16,
    plan: &Plan,
    cache: Option<&mut ClearanceCache>,
) -> Option<[f32; 3]> {
    if let Some(cache) = cache {
        return cache.endpoint(ctx, driving, horizon_ms, plan);
    }
    let mut forecast = ctx.forecast()?;
    advance(
        ctx,
        driving,
        plan,
        &mut forecast,
        super::super::ticks(horizon_ms, ctx.hz) as usize,
        |_, _, _| {},
    )?;
    Some(forecast.position())
}
fn advance(
    ctx: &Context<'_>,
    driving: &Driving,
    plan: &Plan,
    forecast: &mut MotionForecast<'_>,
    steps: usize,
    mut visit: impl FnMut(&MotionForecast<'_>, Input, &super::super::Observation),
) -> Option<()> {
    let mut work = crate::ai::diagnostics::WorkSpan::new(
        tracing::trace_span!(target: crate::ai::diagnostics::TARGET, "clearance", steps=tracing::field::Empty),
    );
    let damage = ctx.prediction?.dynamics.hitmag;
    for _ in 0..steps {
        let previous = forecast.position();
        let car = ctx.me.with_motion(forecast);
        let input = control(&car, driving, plan);
        visit(forecast, input, &car);
        work.step();
        forecast.step(input);
        if !safe_step(ctx, forecast, previous, damage) {
            return None;
        }
    }
    Some(())
}
fn control(car: &crate::ai::Observation, driving: &Driving, plan: &Plan) -> Input {
    // A local steering target is a point on a path, not a place to turn around.
    // Continue along the outgoing leg once the incoming corner plane is crossed.
    // Literal destinations with no outgoing leg retain their point feedback.
    let incoming = std::array::from_fn::<_, 2, _>(|axis| {
        f64::from(plan.arrival[axis]) - f64::from(plan.origin[axis])
    });
    let position = [car.position[0], car.position[2]];
    let along = (0..2)
        .map(|axis| (f64::from(position[axis]) - f64::from(plan.arrival[axis])) * incoming[axis])
        .sum::<f64>();
    let target = plan
        .next
        .filter(|_| incoming.iter().any(|v| v.abs() > 0.0) && along >= 0.0)
        .unwrap_or(plan.target);
    super::super::motion::drive(
        car,
        target,
        plan.speed,
        driving.steering_deadzone,
        plan.handbrake,
    )
}
fn safe_step(
    ctx: &Context<'_>,
    forecast: &MotionForecast<'_>,
    previous: [f32; 3],
    damage: i32,
) -> bool {
    !forecast.wall_contact()
        && ctx
            .geometry()
            .wall_clearance(previous, forecast.position(), ctx.me.radius)
            .is_none()
        && forecast.dynamics().hitmag <= damage
        && !forecast.dynamics().capsized
        && !forecast.dynamics().is_destroyed()
}

#[cfg(test)]
mod tests;
