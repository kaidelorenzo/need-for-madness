//! Opt-in wall-clock measurements of main and render-world frame regions.
use bevy::{
    app::MainScheduleOrder,
    diagnostic::FrameCount,
    ecs::schedule::ScheduleLabel,
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems, render_resource::PipelineCache,
        view::window::prepare_windows,
    },
    window::{Monitor, OnMonitor, PrimaryWindow},
};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Phase {
    FrameInterval,
    Main,
    FixedLoop,
    Update,
    PostUpdate,
    Render,
    Surface,
    Submit,
}

impl Phase {
    const ALL: [Self; 8] = [
        Self::FrameInterval,
        Self::Main,
        Self::FixedLoop,
        Self::Update,
        Self::PostUpdate,
        Self::Render,
        Self::Surface,
        Self::Submit,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::FrameInterval => "frame_interval",
            Self::Main => "main_schedules",
            Self::FixedLoop => "fixed_loop",
            Self::Update => "update",
            Self::PostUpdate => "post_update",
            Self::Render => "render_schedule",
            Self::Surface => "surface_prepare",
            Self::Submit => "render_submit",
        }
    }
}

#[derive(Debug, Hash, PartialEq, Eq, Clone, ScheduleLabel)]
enum Boundary {
    Begin(Phase),
    End(Phase),
}

#[derive(Default)]
struct Samples {
    begin: Option<Instant>,
    last_ms: f64,
    values: Vec<f64>,
}

#[derive(Clone, Copy, Debug)]
struct RenderFrame {
    frame: u32,
    finished: Instant,
    render_ms: f64,
    surface_ms: f64,
    render_submit_ms: f64,
    pending_pipelines: usize,
}

#[derive(Resource, Clone, Default)]
struct RenderHistory(Arc<Mutex<VecDeque<RenderFrame>>>);

#[derive(Resource)]
struct Timings {
    samples: [Samples; Phase::ALL.len()],
    previous_frame: Option<Instant>,
    report_at: Instant,
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            samples: std::array::from_fn(|_| Samples::default()),
            previous_frame: None,
            report_at: Instant::now() + Duration::from_secs(2),
        }
    }
}

impl Timings {
    fn begin(&mut self, phase: Phase) {
        let now = Instant::now();
        self.samples[phase as usize].begin = Some(now);
    }

    fn end(&mut self, phase: Phase) {
        let sample = &mut self.samples[phase as usize];
        if let Some(begin) = sample.begin.take() {
            sample.last_ms = begin.elapsed().as_secs_f64() * 1000.0;
            sample.values.push(sample.last_ms);
        }
    }

    fn latest(&self, phase: Phase) -> f64 {
        self.samples[phase as usize].last_ms
    }

    #[allow(clippy::cast_precision_loss)]
    fn report(&mut self) {
        let now = Instant::now();
        if now < self.report_at {
            return;
        }
        self.report_at = now + Duration::from_secs(2);
        for (phase, samples) in Phase::ALL.into_iter().zip(&mut self.samples) {
            let count = samples.values.len();
            if count == 0 {
                continue;
            }
            samples.values.sort_by(f64::total_cmp);
            let mean_ms = samples.values.iter().sum::<f64>() / count as f64;
            let p95_ms = samples.values[(count * 95).div_ceil(100) - 1];
            let max_ms = samples.values[count - 1];
            debug!(
                phase = phase.label(),
                mean_ms,
                p95_ms,
                max_ms,
                samples = count,
                "frame phase timing"
            );
            samples.values.clear();
        }
    }
}

pub(super) fn install(app: &mut App) {
    let render_history = RenderHistory::default();
    app.init_resource::<Timings>()
        .insert_resource(render_history.clone())
        .add_systems(Boundary::Begin(Phase::Main), begin_main);
    for phase in [
        Phase::Main,
        Phase::FixedLoop,
        Phase::Update,
        Phase::PostUpdate,
    ] {
        if phase != Phase::Main {
            app.add_systems(
                Boundary::Begin(phase),
                move |mut timings: ResMut<Timings>| timings.begin(phase),
            );
        }
        app.add_systems(Boundary::End(phase), move |mut timings: ResMut<Timings>| {
            timings.end(phase);
            if phase == Phase::Main {
                timings.report();
            }
        });
    }
    let mut order = app.world_mut().resource_mut::<MainScheduleOrder>();
    order.insert_before(First, Boundary::Begin(Phase::Main));
    order.insert_after(Last, Boundary::End(Phase::Main));
    order.insert_before(RunFixedMainLoop, Boundary::Begin(Phase::FixedLoop));
    order.insert_after(RunFixedMainLoop, Boundary::End(Phase::FixedLoop));
    order.insert_before(Update, Boundary::Begin(Phase::Update));
    order.insert_after(Update, Boundary::End(Phase::Update));
    order.insert_before(PostUpdate, Boundary::Begin(Phase::PostUpdate));
    order.insert_after(PostUpdate, Boundary::End(Phase::PostUpdate));
    if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
        render_app
            .init_resource::<Timings>()
            .insert_resource(render_history)
            .add_systems(
                Render,
                (
                    begin_render.before(RenderSystems::ExtractCommands),
                    end_render.after(RenderSystems::PostCleanup),
                    begin_surface
                        .before(prepare_windows)
                        .in_set(RenderSystems::PrepareViews),
                    end_surface
                        .after(prepare_windows)
                        .in_set(RenderSystems::PrepareViews),
                    (|mut timings: ResMut<Timings>| timings.begin(Phase::Submit))
                        .after(RenderSystems::Prepare)
                        .before(RenderSystems::Render),
                    (|mut timings: ResMut<Timings>| timings.end(Phase::Submit))
                        .after(RenderSystems::Render)
                        .before(RenderSystems::Cleanup),
                ),
            );
    }
}

fn begin_main(
    mut timings: ResMut<Timings>,
    history: Res<RenderHistory>,
    frame: Option<Res<FrameCount>>,
    scene: Option<Res<State<crate::race::RacePhase>>>,
    windows: Query<(&Window, Option<&OnMonitor>), With<PrimaryWindow>>,
    monitors: Query<&Monitor>,
) {
    let now = Instant::now();
    if let Some(previous) = timings.previous_frame.replace(now) {
        let frame_ms = (now - previous).as_secs_f64() * 1000.0;
        timings.samples[Phase::FrameInterval as usize]
            .values
            .push(frame_ms);
        if let Ok((window, monitor)) = windows.single() {
            let monitor = monitor.and_then(|monitor| monitors.get(monitor.0).ok());
            let budget_ms = super::frame_budget_ms(monitor);
            if frame_ms > 1.5 * budget_ms {
                // The render thread can finish the previous submission while
                // the main world prepares this frame. Keep both identities.
                let render = history
                    .0
                    .lock()
                    .expect("render trace")
                    .iter()
                    .filter(|sample| sample.finished >= previous && sample.finished <= now)
                    .max_by(|a, b| a.render_ms.total_cmp(&b.render_ms))
                    .copied();
                debug!(
                    frame = frame.map(|frame| frame.0),
                    scene = ?scene.as_deref().map(State::get),
                    focused = window.focused,
                    monitor_millihertz = monitor.and_then(|monitor| monitor.refresh_rate_millihertz),
                    frame_ms,
                    budget_ms,
                    main_ms = timings.latest(Phase::Main),
                    fixed_ms = timings.latest(Phase::FixedLoop),
                    update_ms = timings.latest(Phase::Update),
                    post_update_ms = timings.latest(Phase::PostUpdate),
                    render_frame = render.map(|sample| sample.frame),
                    render_ms = render.map(|sample| sample.render_ms),
                    surface_ms = render.map(|sample| sample.surface_ms),
                    render_submit_ms = render.map(|sample| sample.render_submit_ms),
                    pending_pipelines = render.map(|sample| sample.pending_pipelines),
                    "slow frame"
                );
            }
        }
    }
    timings.samples[Phase::Main as usize].begin = Some(now);
}

fn begin_render(mut timings: ResMut<Timings>) {
    timings.begin(Phase::Render);
}
fn end_render(
    mut timings: ResMut<Timings>,
    history: Res<RenderHistory>,
    frame: Option<Res<FrameCount>>,
    pipelines: Option<Res<PipelineCache>>,
) {
    timings.end(Phase::Render);
    if let Some(frame) = frame {
        let mut history = history.0.lock().expect("render trace");
        // Keep enough history to cover both sides of the pipelined handoff.
        if history.len() == 4 {
            history.pop_front();
        }
        history.push_back(RenderFrame {
            frame: frame.0,
            finished: Instant::now(),
            render_ms: timings.latest(Phase::Render),
            surface_ms: timings.latest(Phase::Surface),
            render_submit_ms: timings.latest(Phase::Submit),
            pending_pipelines: pipelines
                .as_ref()
                .map_or(0, |cache| cache.waiting_pipelines().count()),
        });
    }
    timings.report();
}
fn begin_surface(mut timings: ResMut<Timings>) {
    timings.begin(Phase::Surface);
}
fn end_surface(mut timings: ResMut<Timings>) {
    timings.end(Phase::Surface);
}
