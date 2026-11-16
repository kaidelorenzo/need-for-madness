//! Retain actual slow-tick states and replay them before this process exits.
use super::*;
use nfm_sim::race::Snapshot;
#[path = "thread_metrics.rs"]
mod thread_metrics;
use thread_metrics::Counters;

#[derive(Clone)]
struct CapturedTick {
    profile_window: Option<(Duration, Duration)>,
    tid: Option<u64>,
    before: Arc<Snapshot>,
    after: Arc<Snapshot>,
    wall: Duration,
    cpu: Option<Duration>,
    control: Option<Duration>,
    control_cpu: Option<Duration>,
    resources: Option<Counters>,
    phases: Option<[Option<StageTiming>; PHASES.len()]>,
}

#[derive(Clone, Copy)]
enum Metric {
    Control,
    Cpu,
}
#[derive(Clone, Copy)]
struct Sampling {
    stage: u8,
    paced: bool,
    instrumented: bool,
    retained: usize,
    resources: bool,
    secondary: Metric,
    wall_window: Option<(Duration, Duration)>,
}

// Sampling keeps only the synchronous tick's fixed set of stage intervals, not
// a growing history or a mutex shared with background planners. Per-car work and
// candidate histories are collected only on the later replays.
#[derive(Clone, Default)]
struct StageClock(Arc<Mutex<[Option<StageTiming>; PHASES.len()]>>);
#[derive(Clone, Copy)]
struct StageTiming {
    wall: Duration,
    cpu: Option<Duration>,
    ready: Option<bool>,
}
#[derive(Default)]
struct Readiness(Option<bool>);
impl tracing::field::Visit for Readiness {
    fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
        if field.name() == "ready" {
            self.0 = Some(value);
        }
    }
    fn record_debug(&mut self, _: &tracing::field::Field, _: &dyn std::fmt::Debug) {}
}
const PHASES: [&str; 21] = [
    "ai_control",
    "planning_application",
    "planning_source",
    "physics_drive",
    "physics_collide",
    "ai_think",
    "ai_sense",
    "planning_snapshot",
    "planning_digest",
    "planning_observations",
    "planning_dispatch",
    "race_neutralize",
    "race_progress",
    "race_frame",
    "race_repair",
    "race_stunts",
    "race_results",
    "ai_act",
    "simulation_step",
    "planning_complete",
    "planning_launch",
];
struct StageStarted {
    wall: Instant,
    cpu: Option<Duration>,
}
impl<S: tracing::Subscriber + for<'a> LookupSpan<'a>> Layer<S> for StageClock {
    fn on_new_span(
        &self,
        attrs: &tracing::span::Attributes<'_>,
        id: &tracing::span::Id,
        ctx: Context<'_, S>,
    ) {
        let mut readiness = Readiness::default();
        attrs.record(&mut readiness);
        ctx.span(id).unwrap().extensions_mut().insert(readiness);
    }
    fn on_enter(&self, id: &tracing::span::Id, ctx: Context<'_, S>) {
        ctx.span(id).unwrap().extensions_mut().insert(StageStarted {
            wall: Instant::now(),
            cpu: thread_cpu(),
        });
    }
    fn on_exit(&self, id: &tracing::span::Id, ctx: Context<'_, S>) {
        let span = ctx.span(id).unwrap();
        let extensions = span.extensions();
        let start = extensions.get::<StageStarted>().unwrap();
        let wall = start.wall.elapsed();
        let cpu = thread_cpu()
            .zip(start.cpu)
            .map(|(end, start)| end.saturating_sub(start));
        let index = PHASES
            .iter()
            .position(|name| *name == span.metadata().name())
            .unwrap();
        let ready = extensions.get::<Readiness>().and_then(|r| r.0);
        self.0.lock().unwrap()[index] = Some(StageTiming { wall, cpu, ready });
    }
}

fn stage_subscriber(clock: StageClock) -> impl tracing::Subscriber {
    tracing_subscriber::registry().with(clock.with_filter(filter_fn(|m| {
        (m.target() == "nfm_sim::tick" || m.target() == "nfm_sim::ai::search")
            && PHASES.contains(&m.name())
    })))
}

#[test]
fn control_timing_finishes_on_exit_even_if_the_span_is_retained() {
    if crate::run_tracing_capture_in_child() {
        return;
    }
    let clock = StageClock::default();
    tracing::subscriber::with_default(stage_subscriber(clock.clone()), || {
        let span = tracing::trace_span!(target: "nfm_sim::tick", "ai_control");
        {
            let _entered = span.enter();
            assert!(clock.0.lock().unwrap()[0].is_none());
        }
        assert!(
            clock.0.lock().unwrap()[0].is_some(),
            "retaining the span must not extend its measured execution"
        );
        drop(span);
    });
}

#[test]
fn planning_capture_distinguishes_waiting_from_ready_result_collection() {
    if crate::run_tracing_capture_in_child() {
        return;
    }
    let clock = StageClock::default();
    tracing::subscriber::with_default(stage_subscriber(clock.clone()), || {
        for ready in [false, true] {
            let span =
                tracing::trace_span!(target: "nfm_sim::ai::search", "planning_application", ready);
            let entered = span.enter();
            drop(entered);
            assert_eq!(clock.0.lock().unwrap()[1].unwrap().ready, Some(ready));
        }
    });
}

#[test]
#[ignore = "paced full-minute capture of original whole-tick and fast-control outliers, followed by exact snapshot replays"]
fn report_original_control_outliers() {
    capture_outliers(Sampling {
        stage: 17,
        paced: true,
        instrumented: true,
        retained: 1,
        resources: false,
        secondary: Metric::Control,
        wall_window: None,
    });
}

#[test]
#[ignore = "paced original-state capture without tracing during sampling; replay retained states with phase attribution"]
fn report_uninstrumented_outliers() {
    capture_outliers(Sampling {
        stage: 17,
        paced: true,
        instrumented: false,
        retained: 1,
        resources: false,
        secondary: Metric::Cpu,
        wall_window: None,
    });
}

#[test]
#[ignore = "three-stage original-state tail inventory with Linux task counters and exact replays"]
fn report_tail_inventory() {
    for stage in [7, 17, 26] {
        capture_outliers(Sampling {
            stage,
            paced: true,
            instrumented: true,
            retained: 3,
            resources: true,
            secondary: Metric::Cpu,
            wall_window: None,
        });
    }
}

#[test]
#[ignore = "unpaced Garden/stage-26 tails: capture exact states and distinguish planner waits from live work"]
fn report_unpaced_tail_inventory() {
    for stage in [17, 26] {
        capture_outliers(Sampling {
            stage,
            paced: false,
            instrumented: true,
            retained: 3,
            resources: false,
            secondary: Metric::Cpu,
            wall_window: None,
        });
    }
}

#[test]
#[ignore = "recurring 1–2 ms Garden/stage-26 ticks, excluding unrelated large spikes"]
fn report_recurring_tail_inventory() {
    for stage in [17, 26] {
        capture_outliers(Sampling {
            stage,
            paced: false,
            instrumented: true,
            retained: 3,
            resources: false,
            secondary: Metric::Cpu,
            wall_window: Some((Duration::from_millis(1), Duration::from_millis(2))),
        });
    }
}

#[test]
#[ignore = "one-minute Stage 7 capture with raw-monotonic windows for external CPU stack sampling"]
fn report_stage7_profile_windows() {
    capture_outliers(Sampling {
        stage: 7,
        paced: true,
        instrumented: true,
        retained: 3,
        resources: true,
        secondary: Metric::Cpu,
        wall_window: None,
    });
}

#[allow(
    clippy::unnecessary_wraps,
    reason = "The profiler clock is available only on Linux"
)]
fn profile_clock() -> Option<Duration> {
    #[cfg(target_os = "linux")]
    {
        Some(
            rustix::time::clock_gettime(rustix::time::ClockId::MonotonicRaw)
                .try_into()
                .unwrap(),
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

fn score(
    metric: Metric,
    control: Option<Duration>,
    cpu: Option<Duration>,
    wall: Duration,
) -> Duration {
    match metric {
        Metric::Control => control.or(cpu).unwrap_or(wall),
        Metric::Cpu => cpu.unwrap_or(wall),
    }
}

fn retain(worst: &mut [Vec<CapturedTick>; 2], captured: &CapturedTick, config: Sampling) {
    for (index, slot) in worst.iter_mut().enumerate() {
        slot.push(captured.clone());
        slot.sort_by_key(|c| {
            std::cmp::Reverse(if index == 0 {
                c.wall
            } else {
                score(config.secondary, c.control, c.cpu, c.wall)
            })
        });
        slot.truncate(config.retained);
    }
}

fn capture_outliers(config: Sampling) {
    let def = definition(
        config.stage,
        nfm_sim::ai::config::GroundModel::Planar,
        &CAR_NAMES[..7],
    );
    let mut sim = Simulation::from_definition(&def);
    let clock = StageClock::default();
    let mut worst: [Vec<CapturedTick>; 2] = std::array::from_fn(|_| Vec::new());
    let (mut snapshot_times, mut probe_times) = (Vec::new(), Vec::new());
    let mut tick_times = Vec::new();
    let mut selected = 0_u32;
    let mut run = || {
        sim.step([Input::NEUTRAL]);
        let started = Instant::now();
        for tick in 0..120 * 60 {
            let snapshot_started = Instant::now();
            let before = sim.snapshot();
            snapshot_times.push(snapshot_started.elapsed());
            *clock.0.lock().unwrap() = [None; PHASES.len()];
            let probe_started = Instant::now();
            let resources_before = config.resources.then(Counters::read).flatten();
            let probe_before = probe_started.elapsed();
            let cpu_started = thread_cpu();
            let profile_start = profile_clock();
            let start = Instant::now();
            sim.step([Input::NEUTRAL]);
            let wall = start.elapsed();
            let profile_window = profile_start.zip(profile_clock());
            let cpu = thread_cpu()
                .zip(cpu_started)
                .map(|(end, start)| end.saturating_sub(start));
            tick_times.push(wall);
            let phases = config.instrumented.then(|| *clock.0.lock().unwrap());
            let control =
                phases.map(|timings| timings[0].expect("one live control phase per tick"));
            let (control, control_cpu) = control.map_or((None, None), |t| (Some(t.wall), t.cpu));
            let probe_started = Instant::now();
            let resources = resources_before.and_then(|before| Counters::read()?.since(&before));
            probe_times.push(probe_before + probe_started.elapsed());
            let in_window = config
                .wall_window
                .is_none_or(|(from, to)| from <= wall && wall < to);
            selected += u32::from(in_window);
            let eligible = in_window
                && (worst[0].len() < config.retained
                    || wall > worst[0].last().unwrap().wall
                    || score(config.secondary, control, cpu, wall)
                        > worst[1].last().unwrap().cost(config.secondary));
            if eligible {
                retain(
                    &mut worst,
                    &CapturedTick {
                        profile_window,
                        tid: resources.as_ref().map(Counters::tid),
                        before: Arc::new(before),
                        after: Arc::new(sim.snapshot()),
                        wall,
                        cpu,
                        control,
                        control_cpu,
                        resources,
                        phases,
                    },
                    config,
                );
            }
            if config.paced {
                let deadline = started + Duration::from_secs_f64(f64::from(tick + 1) / 120.0);
                std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
            }
        }
    };
    if config.instrumented {
        tracing::subscriber::with_default(stage_subscriber(clock.clone()), run);
    } else {
        run();
    }
    println!(
        "TAIL_RUN stage={} paced={} selected={selected} window={:?} final_digest={:016x}",
        config.stage,
        config.paced,
        config.wall_window,
        sim.snapshot().digest()
    );
    drop(sim);
    report(
        config.stage,
        nfm_sim::ai::config::GroundModel::Planar,
        if config.paced {
            "capture_paced_tick"
        } else {
            "capture_unpaced_tick"
        },
        &mut tick_times,
    );
    report_captures(&def, config, worst, snapshot_times, probe_times);
}

fn report_captures(
    def: &RaceDefinition,
    config: Sampling,
    worst: [Vec<CapturedTick>; 2],
    mut snapshot_times: Vec<Duration>,
    mut probe_times: Vec<Duration>,
) {
    report(
        config.stage,
        nfm_sim::ai::config::GroundModel::Planar,
        "outlier_snapshot_capture",
        &mut snapshot_times,
    );
    report(
        config.stage,
        nfm_sim::ai::config::GroundModel::Planar,
        "task_counter_probes",
        &mut probe_times,
    );
    for (kind, captures) in [
        "whole_tick",
        if matches!(config.secondary, Metric::Control) {
            "fast_control"
        } else {
            "thread_cpu"
        },
    ]
    .into_iter()
    .zip(worst)
    {
        for (rank, captured) in captures.iter().enumerate() {
            println!(
                "TAIL_CASE stage={} kind={kind} rank={} frame={} resources={:?}",
                config.stage,
                rank + 1,
                captured.before.frame,
                captured.resources.as_ref().map(Counters::fields)
            );
            report_capture(def, captured, kind, config.instrumented, config.stage);
        }
    }
}

impl CapturedTick {
    fn cost(&self, metric: Metric) -> Duration {
        score(metric, self.control, self.cpu, self.wall)
    }
}

fn report_capture(
    def: &RaceDefinition,
    captured: &CapturedTick,
    kind: &str,
    instrumented: bool,
    stage: u8,
) {
    let frame = captured.before.frame;
    if let Some((start, end)) = captured.profile_window {
        println!(
            "PROFILE_WINDOW stage={stage} frame={frame} kind={kind} start_ns={} end_ns={} tid={:?}",
            start.as_nanos(),
            end.as_nanos(),
            captured.tid
        );
    }
    if let Some(phases) = &captured.phases {
        for (name, timing) in PHASES.into_iter().zip(phases) {
            if let Some(timing) = timing {
                println!(
                    "ORIGINAL_PHASE stage={stage} frame={frame} kind={kind} phase={name} wall_ms={:.4} cpu_ms={:?} ready={:?}",
                    timing.wall.as_secs_f64() * 1000.0,
                    timing.cpu.map(|cpu| cpu.as_secs_f64() * 1000.0),
                    timing.ready
                );
            }
        }
    }
    println!(
        "ORIGINAL_OUTLIER stage={stage} instrumented={instrumented} kind={kind} frame={frame} before_digest={:016x} after_digest={:016x} wall_ms={:.4} cpu_ms={:?} control_ms={:?} control_cpu_ms={:?} active_bots={}",
        captured.before.digest(),
        captured.after.digest(),
        captured.wall.as_secs_f64() * 1000.0,
        captured.cpu.map(|cpu| cpu.as_secs_f64() * 1000.0),
        captured
            .control
            .map(|control| control.as_secs_f64() * 1000.0),
        captured.control_cpu.map(|cpu| cpu.as_secs_f64() * 1000.0),
        captured
            .before
            .cars
            .iter()
            .skip(1)
            .filter(|c| c.progress.finished_at.is_none() && c.progress.eliminated_at.is_none())
            .count()
    );
    let samples = replay_tick(def, &captured.before, &captured.after);
    for (phase, work) in &samples.model_work {
        println!("MODEL_WORK stage={stage} frame={frame} phase={phase} {work:?}");
    }
    for phase in ["live_steering_per_car", "background_plan_per_car"] {
        if let Some(slowest) = samples.slowest.get(phase) {
            for sample in slowest {
                println!(
                    "REPLAY_SLOW stage={stage} frame={frame} phase={phase} player={:?} source_tick={:?} wall_ms={:.4} cpu_ms={:?}",
                    sample.player,
                    sample.source_tick,
                    sample.wall.as_secs_f64() * 1000.0,
                    sample.cpu.map(|cpu| cpu.as_secs_f64() * 1000.0)
                );
            }
        }
    }
    for (phase, mut values) in samples.phases {
        report(
            stage,
            nfm_sim::ai::config::GroundModel::Planar,
            &format!("original_{frame}_{kind}_{phase}"),
            &mut values,
        );
    }
    for (phase, mut values) in samples.cpu {
        report(
            stage,
            nfm_sim::ai::config::GroundModel::Planar,
            &format!("original_{frame}_{kind}_{phase}_thread_cpu"),
            &mut values,
        );
    }
}

pub(super) fn replay_tick(def: &RaceDefinition, before: &Snapshot, expected: &Snapshot) -> Samples {
    let mut replay = nfm_sim::rollback::RollbackState::new(Simulation::from_definition(def));
    let work = Work::default();
    let mut ticks = Vec::new();
    tracing::subscriber::with_default(subscriber(work.clone()), || {
        for _ in 0..9 {
            let cell = ggrs::GameStateCell::default();
            let frame = i32::try_from(before.frame).unwrap();
            cell.save(frame, Some(before.clone()), None);
            replay
                .apply(vec![ggrs::GgrsRequest::LoadGameState { cell, frame }])
                .unwrap();
            let started = Instant::now();
            replay
                .apply(vec![ggrs::GgrsRequest::AdvanceFrame {
                    inputs: vec![(Input::NEUTRAL, ggrs::InputStatus::Confirmed)],
                }])
                .unwrap();
            ticks.push(started.elapsed());
            assert_eq!(
                &replay.snapshot(),
                expected,
                "original frame {} must replay exactly",
                before.frame
            );
        }
    });
    let mut samples = work.0.lock().unwrap().clone();
    samples.phases.insert("replay_tick", ticks);
    assert_eq!(samples.live_physics_forks, 0);
    assert_eq!(samples.live_route_searches, 0);
    samples
}

/// Same instruction path without ECS, AI, physics, worker tasks or tracing.
#[test]
#[ignore = "one-minute paced fixed-work CPU/scheduler control; run without other workloads"]
fn report_fixed_work_clock_control() {
    #[inline(never)]
    fn work(mut value: u64) -> u64 {
        for _ in 0..100_000 {
            value = std::hint::black_box(
                value.wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(13) ^ 0x53c7_da29,
            );
        }
        value
    }
    let mut wall_samples = Vec::new();
    let mut cpu_samples = Vec::new();
    let mut worst = Vec::new();
    let expected = work(std::hint::black_box(42));
    let began = Instant::now();
    for tick in 0..7200 {
        let before = Counters::read();
        let cpu = thread_cpu();
        let start = Instant::now();
        let actual = work(std::hint::black_box(42));
        let wall = start.elapsed();
        let cpu = thread_cpu().zip(cpu).map(|(a, b)| a.saturating_sub(b));
        let counters = Counters::read().zip(before).and_then(|(a, b)| a.since(&b));
        assert_eq!(actual, expected);
        wall_samples.push(wall);
        if let Some(cpu) = cpu {
            cpu_samples.push(cpu);
        }
        worst.push((wall, tick, cpu, counters));
        worst.sort_by_key(|r| std::cmp::Reverse(r.0));
        worst.truncate(5);
        std::thread::sleep(
            (began + Duration::from_secs_f64(f64::from(tick + 1) / 120.0))
                .saturating_duration_since(Instant::now()),
        );
    }
    report(
        0,
        nfm_sim::ai::config::GroundModel::Planar,
        "fixed_work_wall",
        &mut wall_samples,
    );
    report(
        0,
        nfm_sim::ai::config::GroundModel::Planar,
        "fixed_work_cpu",
        &mut cpu_samples,
    );
    for (wall, tick, cpu, counters) in worst {
        println!(
            "FIXED_WORK tick={tick} wall_ms={:.4} cpu_ms={:?} counters={:?}",
            wall.as_secs_f64() * 1000.0,
            cpu.map(|v| v.as_secs_f64() * 1000.0),
            counters.map(|c| c.fields())
        );
    }
}
