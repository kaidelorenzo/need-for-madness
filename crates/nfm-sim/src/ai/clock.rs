//! Shared slow-loop clock. Frozen inputs and application ticks are rollback state;
//! task handles and completion timing are disposable runtime state.
#[cfg(test)]
mod tests;
use super::{AiState, Brain, Context, Perception, TaskPlan, perception::TrackIndex};
use crate::{
    components::FixedStep,
    race::{Frame, PlayerId, Simulation, Snapshot, TickRate, Track},
};
use bevy_ecs::prelude::*;
use bevy_tasks::{Task, futures_lite::future::block_on};
use std::{collections::BTreeMap, sync::Arc};
use tracing::{Instrument, instrument::WithSubscriber};

#[derive(Resource, Clone, Debug, PartialEq)]
pub struct PlanningClock {
    interval: u16,
    last_applied: Option<u32>,
    pending: Option<Arc<Source>>,
}
impl Default for PlanningClock {
    fn default() -> Self {
        Self {
            interval: 6,
            last_applied: None,
            pending: None,
        }
    }
}
impl PlanningClock {
    /// Discard pending work after editing a diagnostic scenario snapshot.
    /// Normal rollback must preserve this clock unchanged.
    pub fn reset(&mut self) {
        self.last_applied = None;
        self.pending = None;
    }

    pub(crate) fn compatible(&self, other: &Self) -> bool {
        self.interval == other.interval
    }
    pub(crate) fn set_interval(&mut self, ticks: u16) {
        self.interval = ticks;
    }
    pub(crate) fn digest(&self, digest: &mut crate::digest::Digest) {
        digest.u32(u32::from(self.interval));
        digest.flag(self.last_applied.is_some());
        if let Some(frame) = self.last_applied {
            digest.u32(frame);
        }
        digest.flag(self.pending.is_some());
        if let Some(source) = &self.pending {
            digest.u32(source.apply_at);
            digest.u64(source.key);
        }
    }
}

pub(super) struct Source {
    pub(super) state: Snapshot,
    observations: Arc<[super::Observation]>,
    inputs: Arc<[crate::input::Input]>,
    timing: crate::legacy_physics::Step,
    hz: u32,
    elapsed: u32,
    apply_at: u32,
    key: u64,
}
impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlanningSource")
            .field("frame", &self.state.frame)
            .field("apply_at", &self.apply_at)
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}
impl PartialEq for Source {
    fn eq(&self, other: &Self) -> bool {
        self.apply_at == other.apply_at && self.key == other.key
    }
}
pub(super) struct Environment {
    pub track: Arc<Track>,
    pub index: TrackIndex,
}
pub(super) struct Update {
    pub state: AiState,
    pub task: Option<TaskPlan>,
    pub base: AiState,
    pub leg: (u8, usize),
    pub damage: i32,
    pub motion: u64,
    pub immediate: Option<crate::input::Input>,
}
struct Job {
    key: u64,
    task: Task<Vec<(PlayerId, Update)>>,
}
#[derive(Resource, Default)]
pub(crate) struct Runtime {
    pub(super) environment: Option<Arc<Environment>>,
    job: Option<Job>,
    pub(super) ready: BTreeMap<PlayerId, Update>,
    pub(super) controls: BTreeMap<PlayerId, crate::input::Input>,
    #[cfg(test)]
    pub(crate) hold: Option<async_channel::Receiver<()>>,
}
impl Runtime {
    pub(crate) fn invalidate(&mut self) {
        self.ready.clear();
        self.controls.clear();
        // A job for an identical frozen source is reusable after rollback.
        // complete() compares its key before either using or replacing it.
    }
}

fn start(world: &mut World, source: Arc<Source>) {
    let key = source.key;
    let batch = tracing::trace_span!(target: super::diagnostics::TARGET,
        "planning_batch", source_tick=source.state.frame, apply_tick=source.apply_at,
        key, completed=tracing::field::Empty);
    // Construct the retained batch span first, so background children cannot
    // extend the synchronous dispatch interval's lifetime.
    let _dispatch = tracing::trace_span!(target: super::diagnostics::TARGET,
        "planning_dispatch", source_tick=source.state.frame, key)
    .entered();
    let environment = world
        .resource::<Runtime>()
        .environment
        .clone()
        .expect("AI perception prepared");
    let profiles: Vec<_> = world
        .query::<(&PlayerId, &Brain)>()
        .iter(world)
        .map(|(id, brain)| (*id, brain.0.clone()))
        .collect();
    #[cfg(test)]
    let hold = if source.apply_at == source.state.frame {
        None
    } else {
        world.resource_mut::<Runtime>().hold.take()
    };
    let task = super::parallel::POOL.spawn(
        async move {
            #[cfg(test)]
            if let Some(hold) = hold {
                hold.recv().await.expect("planning test gate");
            }
            // Spawn every owned car plan before awaiting any result. The batch
            // coordinator yields while they run instead of blocking a worker in
            // a nested scoped executor. Only collection order is serialized.
            let mut tasks = Vec::with_capacity(profiles.len());
            for (id, profile) in profiles {
                let source = source.clone();
                let environment = environment.clone();
                tasks.push(
                    super::parallel::POOL.spawn(
                        async move { (id, plan(&source, &environment, id, &profile)) }
                            .in_current_span()
                            .with_current_subscriber(),
                    ),
                );
            }
            let mut results = Vec::with_capacity(tasks.len());
            for task in tasks {
                results.push(task.await);
            }
            results.sort_by_key(|(id, _)| *id);
            tracing::Span::current().record("completed", true);
            results
        }
        .instrument(batch)
        .with_current_subscriber(),
    );
    world.resource_mut::<Runtime>().job = Some(Job { key, task });
}

/// Only a designated application tick can wait for a planning batch.
#[tracing::instrument(
    target = "nfm_sim::tick",
    name = "planning_complete",
    skip_all,
    level = "trace"
)]
pub(crate) fn complete(world: &mut World) {
    // Establish an initial plan before driving; later batches have a full interval of lead time.
    if world.resource::<PlanningClock>().last_applied.is_none()
        || (world.resource::<PlanningClock>().interval == 1
            && world.resource::<PlanningClock>().pending.is_none())
    {
        launch_at(world, true);
    }
    let pending = world.resource::<PlanningClock>().pending.clone();
    let Some(source) = pending else {
        world.resource_mut::<Runtime>().job = None;
        return;
    };
    if world
        .resource::<crate::rules::RaceState>()
        .outcome
        .is_finished()
    {
        world.resource_mut::<PlanningClock>().pending = None;
        world.resource_mut::<Runtime>().job = None;
        return;
    }
    if world
        .resource::<Runtime>()
        .job
        .as_ref()
        .is_none_or(|job| job.key != source.key)
    {
        start(world, source.clone());
    }
    if world.resource::<Frame>().0 >= source.apply_at {
        let job = world
            .resource_mut::<Runtime>()
            .job
            .take()
            .expect("planning task");
        let _span = tracing::trace_span!(target: super::diagnostics::TARGET, "planning_application", source_tick = source.state.frame, apply_tick = source.apply_at, key=source.key, ready=job.task.is_finished()).entered();
        let ready = block_on(job.task);
        world.resource_mut::<Runtime>().ready = ready.into_iter().collect();
        let mut clock = world.resource_mut::<PlanningClock>();
        clock.pending = None;
        clock.last_applied = Some(source.apply_at);
    }
}

/// Every car uses the same cadence and the same frozen source tick.
#[tracing::instrument(
    target = "nfm_sim::tick",
    name = "planning_launch",
    skip_all,
    level = "trace"
)]
pub(crate) fn launch(world: &mut World) {
    launch_at(world, false);
}
fn launch_at(world: &mut World, initial: bool) {
    let frame = world.resource::<Frame>().0;
    let clock = world.resource::<PlanningClock>();
    if (!initial && clock.interval == 1)
        || clock.pending.is_some()
        || (!initial && !frame.is_multiple_of(u32::from(clock.interval)))
        || world
            .resource::<crate::rules::RaceState>()
            .outcome
            .is_finished()
        || world.query::<&Brain>().iter(world).next().is_none()
    {
        return;
    }
    let mut entities: Vec<_> = world
        .query::<(Entity, &PlayerId)>()
        .iter(world)
        .map(|(entity, id)| (*id, entity))
        .collect();
    entities.sort_by_key(|(id, _)| *id);
    let capture_span =
        tracing::trace_span!(target: super::diagnostics::TARGET, "planning_source").entered();
    let entities: Vec<_> = entities.into_iter().map(|(_, entity)| entity).collect();
    let state = {
        let _span =
            tracing::trace_span!(target: super::diagnostics::TARGET, "planning_snapshot").entered();
        Simulation::capture(world, &entities)
    };
    let clock = world.resource::<PlanningClock>();
    let apply_at = frame.saturating_add(if initial {
        0
    } else {
        u32::from(clock.interval)
    });
    let elapsed = clock
        .last_applied
        .map_or(1, |previous| apply_at.saturating_sub(previous).max(1));
    let timing = world.resource::<FixedStep>().0;
    let hz = world.resource::<TickRate>().0;
    let mut key = crate::digest::Digest::new();
    let state_digest = {
        let _span =
            tracing::trace_span!(target: super::diagnostics::TARGET, "planning_digest").entered();
        state.digest()
    };
    key.u64(state_digest);
    let inputs = world.resource::<crate::race::Controls>().0.clone();
    for input in &inputs {
        key.byte(input.bits());
    }
    key.u32(hz);
    key.u32(elapsed);
    key.float(timing.authored_dt);
    key.flag(timing.experimental_scaling);
    key.flag(timing.scheduled_roughness);
    key.flag(timing.java_bug_fixes);
    key.byte(match timing.wheel_rotation {
        crate::legacy_physics::WheelRotation::Compression => 0,
        crate::legacy_physics::WheelRotation::CompressionWithStretch => 1,
    });
    let observations = {
        let _span =
            tracing::trace_span!(target: super::diagnostics::TARGET, "planning_observations")
                .entered();
        world.resource::<Perception>().0.clone().into()
    };
    let source = Arc::new(Source {
        key: key.finish(),
        apply_at,
        elapsed,
        state,
        observations,
        inputs: inputs.into(),
        timing,
        hz,
    });
    drop(capture_span); // Do not parent background work to the capture timing span.
    start(world, source.clone());
    let mut clock = world.resource_mut::<PlanningClock>();
    clock.pending = Some(source);
}

/// Plan for the application pose, following the currently active fast controller
/// through the lead interval. This is a short single-car forecast, not a second
/// race simulation. Live contact/progress checks reject advice after divergence.
fn plan(
    source: &Arc<Source>,
    environment: &Environment,
    id: PlayerId,
    profile: &super::config::Profile,
) -> Update {
    let _span = tracing::trace_span!(target: super::diagnostics::TARGET,
        "ai_plan", source_tick=source.state.frame, apply_tick=source.apply_at, player=id.0)
    .entered();
    let car = &source.state.cars[usize::from(id.0)];
    let template = &source.observations[usize::from(id.0)];
    let mut state = car.ai.clone().expect("frozen AI roster");
    let mut progress = car.progress.clone();
    let mut forecast = crate::forecast::MotionSource {
        body: &car.body,
        dynamics: &car.physics,
        integration: &car.integration,
        random: &source.state.random,
        timing: source.timing,
    }
    .capture(&environment.track, template.handling);
    let observe = |forecast: &crate::forecast::MotionForecast<'_>,
                   progress: &crate::race::Progress| {
        let mut me = template.with_motion(forecast);
        me.route = environment
            .index
            .project(progress, me.position, me.pose.yaw);
        me.progress = usize::from(progress.completed_laps) * environment.track.checkpoints.len()
            + progress.next_checkpoint;
        me.checkpoint_distance = environment
            .track
            .next_checkpoint(progress)
            .map_or(0.0, |gate| {
                (f64::from(me.position[0]) - f64::from(gate.x))
                    .hypot(f64::from(me.position[2]) + f64::from(gate.z))
            });
        me
    };
    let lead = tracing::trace_span!(target: super::diagnostics::TARGET, "planning_lead").entered();
    for frame in source.state.frame..source.apply_at {
        let me = observe(&forecast, &progress);
        let ctx = context(source, environment, &me, &progress, forecast.source());
        // The source was captured after input arbitration and before movement.
        // Its controller memory already includes this first command.
        let input = if frame == source.state.frame {
            source.inputs[usize::from(id.0)]
        } else {
            let task = state.fast_plan(&ctx, profile);
            state.control_fast(&ctx, profile, task)
        };
        forecast.step_race(input, &mut progress, frame);
    }
    drop(lead);
    let _decision =
        tracing::trace_span!(target: super::diagnostics::TARGET, "planning_decision").entered();
    let me = observe(&forecast, &progress);
    let ctx = context(source, environment, &me, &progress, forecast.source());
    let base = state.clone();
    let task = state.select_plan_after(&ctx, profile, source.elapsed);
    let input = state.control(&ctx, profile, task);
    Update {
        state,
        task,
        base,
        leg: (progress.completed_laps, progress.next_checkpoint),
        damage: forecast.dynamics().hitmag,
        motion: forecast.source().key(),
        immediate: (source.apply_at == source.state.frame).then_some(input),
    }
}

fn context<'a>(
    source: &'a Source,
    environment: &'a Environment,
    me: &'a super::Observation,
    progress: &'a crate::race::Progress,
    motion: crate::forecast::MotionSource<'a>,
) -> Context<'a> {
    Context {
        planning_lead: source.apply_at - source.state.frame,
        prediction: Some(motion),
        progress,
        track: &environment.track,
        hz: source.hz,
        index: &environment.index,
        race: &source.state.race,
        cars: &source.observations,
        me,
    }
}

#[cfg(test)]
pub(crate) fn finish_for_test(world: &mut World) {
    let job = world.resource_mut::<Runtime>().job.take().unwrap();
    let ready = block_on(job.task);
    world.resource_mut::<Runtime>().job = Some(Job {
        key: job.key,
        task: super::parallel::POOL.spawn(async move { ready }),
    });
}
