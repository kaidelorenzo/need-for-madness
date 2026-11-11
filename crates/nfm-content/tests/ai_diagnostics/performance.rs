//! Whole-grid tick distributions. Timing never controls AI or pass/fail decisions.
#[path = "performance/batches.rs"]
mod batches;
#[path = "performance/scheduling.rs"]
mod scheduling;
use super::*;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tracing_subscriber::{
    Layer, filter::filter_fn, layer::Context, prelude::*, registry::LookupSpan,
};

#[derive(Clone, Default)]
struct PhaseTimes(Arc<Mutex<[Duration; 8]>>);
impl<S: tracing::Subscriber + for<'a> LookupSpan<'a>> Layer<S> for PhaseTimes {
    fn on_enter(&self, id: &tracing::span::Id, ctx: Context<'_, S>) {
        ctx.span(id)
            .unwrap()
            .extensions_mut()
            .insert(Instant::now());
    }
    fn on_exit(&self, id: &tracing::span::Id, ctx: Context<'_, S>) {
        let span = ctx.span(id).unwrap();
        let elapsed = span.extensions().get::<Instant>().unwrap().elapsed();
        let index = match span.metadata().name() {
            "ai_think" => 1,
            "ai_control" => 2,
            "physics_drive" | "physics_collide" => 3,
            "ground_steering" => 4,
            "clearance" => 5,
            "launch_query" => 6,
            "ground_qualification" => 7,
            _ => 0,
        };
        self.0.lock().unwrap()[index] += elapsed;
    }
}

pub(super) fn definition(
    stage: u8,
    model: nfm_sim::ai::config::GroundModel,
    cars: &[&str],
) -> RaceDefinition {
    let mut profile = Profile::advanced_racer();
    for controller in &mut profile.controllers {
        if let Controller::Drive(drive) = controller
            && let Some(prediction) = &mut drive.prediction
        {
            prediction.model = model;
        }
    }
    let base = RaceOptions {
        stage: stage.to_string(),
        tick_hz: 120,
        bots: 6,
        laps: Some(15),
        seed: 0,
        cars: cars.iter().map(|s| (*s).to_owned()).collect(),
        ai: vec![profile.clone()],
        ..Default::default()
    }
    .load(PlayerCount::new(1).unwrap())
    .unwrap();
    let mut track = base.track().clone();
    // Six opponents still race/collide as a pack; don't measure a parked human obstruction.
    track.grid[0].x = 100_000;
    RaceDefinition::new(track, base.cars().to_vec(), base.seed())
        .unwrap()
        .with_bots(6)
        .unwrap()
        .with_ai_profiles(&[profile])
        .unwrap()
        .with_tick_hz(120)
        .unwrap()
}

fn report(
    stage: u8,
    model: nfm_sim::ai::config::GroundModel,
    phase: &str,
    values: &mut [Duration],
) {
    values.sort_unstable();
    let percentile = |p: usize| values[(values.len() * p).div_ceil(100) - 1].as_secs_f64() * 1000.0;
    println!(
        "GRID_TICKS stage={stage} model={model:?} phase={phase} samples={} p50_ms={:.4} p95_ms={:.4} p99_ms={:.4} max_ms={:.4} over_1ms={:.4}",
        values.len(),
        percentile(50),
        percentile(95),
        percentile(99),
        percentile(100),
        f64::from(
            u32::try_from(
                values
                    .iter()
                    .filter(|t| **t > Duration::from_millis(1))
                    .count()
            )
            .unwrap()
        ) / f64::from(u32::try_from(values.len()).unwrap())
    );
}

#[test]
#[ignore = "full-grid release profiling; distributions are observations, not timing assertions"]
fn report_full_grid_tick_distribution() {
    run(nfm_sim::ai::config::GroundModel::Planar, &CAR_NAMES[..7]);
}
#[test]
#[ignore = "same full-grid workload with the expensive full-physics reference controller"]
fn report_reference_grid_tick_distribution() {
    run(nfm_sim::ai::config::GroundModel::Physics, &CAR_NAMES[..7]);
}
#[test]
#[ignore = "stock Tornado Shark grid complements mixed-grid measurements"]
fn report_tornado_grid_tick_distribution() {
    run(nfm_sim::ai::config::GroundModel::Planar, &[CAR_NAMES[0]; 7]);
}
fn run(model: nfm_sim::ai::config::GroundModel, cars: &[&str]) {
    println!(
        "GRID_SETUP profile={} hz=120 cars=7 bots=6 seconds=60 seed=0 warmup_ticks=1 cars={cars:?}",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );
    for stage in [1, 7, 17, 26] {
        run_stage(stage, model, cars);
    }
}
fn run_stage(stage: u8, model: nfm_sim::ai::config::GroundModel, cars: &[&str]) {
    let def = definition(stage, model, cars);
    let mut sim = Simulation::from_definition(&def);
    sim.step([Input::NEUTRAL]);
    let mut whole = Vec::new();
    let mut all_active = Vec::new();
    let mut active_bot_ticks = 0;
    let mut minimum_active = 6;
    for _ in 0..120 * 60 {
        let now = Instant::now();
        sim.step([Input::NEUTRAL]);
        let elapsed = now.elapsed();
        whole.push(elapsed);
        let active = sim
            .ai_observations()
            .iter()
            .filter(|c| !c.human && c.active)
            .count();
        if active == 6 {
            all_active.push(elapsed);
        }
        active_bot_ticks += active;
        minimum_active = minimum_active.min(active);
    }
    let expected = sim.snapshot();
    report(stage, model, "tick", &mut whole);
    if !all_active.is_empty() {
        report(stage, model, "all_bots_active_tick", &mut all_active);
    }
    println!(
        "GRID_OUTCOME stage={stage} model={model:?} min_active_bots={minimum_active} active_bot_seconds={:.3} cars={:?}",
        f64::from(u32::try_from(active_bot_ticks).unwrap()) / 120.0,
        expected
            .cars
            .iter()
            .skip(1)
            .map(|c| (
                c.id.0,
                c.progress.completed_laps,
                c.progress.next_checkpoint,
                c.physics.power,
                c.physics.hitmag
            ))
            .collect::<Vec<_>>()
    );

    // Separate instrumented replay: tracing overhead never contaminates the primary distribution.
    let times = PhaseTimes::default();
    let subscriber =
        tracing_subscriber::registry().with(times.clone().with_filter(filter_fn(|m| {
            m.target() == "nfm_sim::tick"
                || (m.target() == "nfm_sim::ai::search"
                    && matches!(
                        m.name(),
                        "ground_steering" | "clearance" | "launch_query" | "ground_qualification"
                    ))
        })));
    let mut replay = Simulation::from_definition(&def);
    let mut ai = Vec::new();
    let mut physics = Vec::new();
    let mut details: [Vec<Duration>; 6] = std::array::from_fn(|_| Vec::new());
    tracing::subscriber::with_default(subscriber, || {
        replay.step([Input::NEUTRAL]);
        *times.0.lock().unwrap() = [Duration::ZERO; 8];
        for _ in 0..120 * 60 {
            replay.step([Input::NEUTRAL]);
            let t = std::mem::replace(&mut *times.0.lock().unwrap(), [Duration::ZERO; 8]);
            ai.push(t[0] + t[1] + t[2]);
            physics.push(t[3]);
            for (samples, index) in details.iter_mut().zip([1, 2, 4, 5, 6, 7]) {
                samples.push(t[index]);
            }
        }
    });
    assert_eq!(
        expected,
        replay.snapshot(),
        "instrumentation must preserve every car and RNG state"
    );
    report(stage, model, "ai_instrumented", &mut ai);
    report(stage, model, "physics_instrumented", &mut physics);
    for (values, phase) in details.iter_mut().zip([
        "goals",
        "controls",
        "steering",
        "clearance",
        "launches",
        "qualification",
    ]) {
        report(stage, model, phase, values);
    }
}
