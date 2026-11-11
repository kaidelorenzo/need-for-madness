//! Retain actual slow-tick states and replay them before this process exits.
use super::*;
use nfm_sim::race::Snapshot;

struct CapturedTick {
    before: Snapshot,
    after: Snapshot,
    wall: Duration,
    cpu: Option<Duration>,
    control: Option<Duration>,
    control_cpu: Option<Duration>,
}

// Sampling needs one synchronous control interval, not a growing phase history
// or a mutex shared with background planners. Full attribution runs on replays.
#[derive(Clone, Default)]
struct ControlClock(Arc<Mutex<Option<ControlTiming>>>);
struct ControlTiming {
    wall: Duration,
    cpu: Option<Duration>,
}
struct ControlStarted {
    wall: Instant,
    cpu: Option<Duration>,
}
impl<S: tracing::Subscriber + for<'a> LookupSpan<'a>> Layer<S> for ControlClock {
    fn on_enter(&self, id: &tracing::span::Id, ctx: Context<'_, S>) {
        ctx.span(id)
            .unwrap()
            .extensions_mut()
            .insert(ControlStarted {
                wall: Instant::now(),
                cpu: thread_cpu(),
            });
    }
    fn on_exit(&self, id: &tracing::span::Id, ctx: Context<'_, S>) {
        let span = ctx.span(id).unwrap();
        let extensions = span.extensions();
        let start = extensions.get::<ControlStarted>().unwrap();
        let wall = start.wall.elapsed();
        let cpu = thread_cpu()
            .zip(start.cpu)
            .map(|(end, start)| end.saturating_sub(start));
        *self.0.lock().unwrap() = Some(ControlTiming { wall, cpu });
    }
}

fn control_subscriber(clock: ControlClock) -> impl tracing::Subscriber {
    tracing_subscriber::registry().with(clock.with_filter(filter_fn(|m| {
        m.target() == "nfm_sim::tick" && m.name() == "ai_control"
    })))
}

#[test]
fn control_timing_finishes_on_exit_even_if_the_span_is_retained() {
    let clock = ControlClock::default();
    tracing::subscriber::with_default(control_subscriber(clock.clone()), || {
        let span = tracing::trace_span!(target: "nfm_sim::tick", "ai_control");
        {
            let _entered = span.enter();
            assert!(clock.0.lock().unwrap().is_none());
        }
        assert!(
            clock.0.lock().unwrap().is_some(),
            "retaining the span must not extend its measured execution"
        );
        drop(span);
    });
}

#[test]
#[ignore = "paced full-minute capture of original whole-tick and fast-control outliers, followed by exact snapshot replays"]
fn report_original_control_outliers() {
    capture_outliers(true);
}

#[test]
#[ignore = "paced original-state capture without tracing during sampling; replay retained states with phase attribution"]
fn report_uninstrumented_outliers() {
    capture_outliers(false);
}

fn capture_outliers(instrumented: bool) {
    let def = definition(
        17,
        nfm_sim::ai::config::GroundModel::Planar,
        &CAR_NAMES[..7],
    );
    let mut sim = Simulation::from_definition(&def);
    let clock = ControlClock::default();
    let mut worst: [Option<CapturedTick>; 2] = [None, None];
    let mut snapshot_times = Vec::new();
    let mut run = || {
        sim.step([Input::NEUTRAL]);
        let started = Instant::now();
        for tick in 0..120 * 60 {
            // Snapshot cloning is outside the timed tick. Retain only the two
            // maxima, including their pending planning sources and RNG state.
            let snapshot_started = Instant::now();
            let before = sim.snapshot();
            snapshot_times.push(snapshot_started.elapsed());
            *clock.0.lock().unwrap() = None;
            let cpu_started = thread_cpu();
            let start = Instant::now();
            sim.step([Input::NEUTRAL]);
            let wall = start.elapsed();
            let cpu = thread_cpu()
                .zip(cpu_started)
                .map(|(end, start)| end.saturating_sub(start));
            let control = instrumented.then(|| {
                clock
                    .0
                    .lock()
                    .unwrap()
                    .take()
                    .expect("one live control phase per tick")
            });
            let (control, control_cpu) =
                control.map_or((None, None), |timing| (Some(timing.wall), timing.cpu));
            let score = |wall, control: Option<Duration>, cpu: Option<Duration>| {
                if instrumented {
                    control.unwrap()
                } else {
                    cpu.unwrap_or(wall)
                }
            };
            let replace = [
                worst[0].as_ref().is_none_or(|old| wall > old.wall),
                worst[1].as_ref().is_none_or(|old| {
                    score(wall, control, cpu) > score(old.wall, old.control, old.cpu)
                }),
            ];
            if replace.into_iter().any(|replace| replace) {
                let after = sim.snapshot();
                for (slot, replace) in worst.iter_mut().zip(replace) {
                    if replace {
                        *slot = Some(CapturedTick {
                            before: before.clone(),
                            after: after.clone(),
                            wall,
                            cpu,
                            control,
                            control_cpu,
                        });
                    }
                }
            }
            let deadline = started + Duration::from_secs_f64(f64::from(tick + 1) / 120.0);
            std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
        }
    };
    if instrumented {
        tracing::subscriber::with_default(control_subscriber(clock.clone()), run);
    } else {
        run();
    }
    drop(sim); // Original pending tasks are disposable, not part of a replay.
    report(
        17,
        nfm_sim::ai::config::GroundModel::Planar,
        "outlier_snapshot_capture",
        &mut snapshot_times,
    );
    for (kind, captured) in [
        "whole_tick",
        if instrumented {
            "fast_control"
        } else {
            "thread_cpu"
        },
    ]
    .into_iter()
    .zip(worst)
    {
        let captured = captured.unwrap();
        report_capture(&def, &captured, kind, instrumented);
    }
}

fn report_capture(def: &RaceDefinition, captured: &CapturedTick, kind: &str, instrumented: bool) {
    let frame = captured.before.frame;
    println!(
        "ORIGINAL_OUTLIER instrumented={instrumented} kind={kind} frame={frame} before_digest={:016x} after_digest={:016x} wall_ms={:.4} cpu_ms={:?} control_ms={:?} control_cpu_ms={:?}",
        captured.before.digest(),
        captured.after.digest(),
        captured.wall.as_secs_f64() * 1000.0,
        captured.cpu.map(|cpu| cpu.as_secs_f64() * 1000.0),
        captured
            .control
            .map(|control| control.as_secs_f64() * 1000.0),
        captured.control_cpu.map(|cpu| cpu.as_secs_f64() * 1000.0)
    );
    let samples = replay_tick(def, &captured.before, &captured.after);
    for (phase, mut values) in samples.phases {
        report(
            17,
            nfm_sim::ai::config::GroundModel::Planar,
            &format!("original_{frame}_{kind}_{phase}"),
            &mut values,
        );
    }
    for (phase, mut values) in samples.cpu {
        report(
            17,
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
