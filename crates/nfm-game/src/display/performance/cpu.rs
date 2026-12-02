//! Opt-in wall-clock measurements of main and render-world frame regions.
use bevy::{
    app::MainScheduleOrder,
    diagnostic::FrameCount,
    ecs::schedule::ScheduleLabel,
    prelude::*,
    render::{
        Extract, ExtractSchedule, Render, RenderApp, RenderSystems,
        render_resource::PipelineCache,
        renderer::{RenderGraph, RenderGraphSystems},
        view::window::prepare_windows,
    },
    window::{Monitor, OnMonitor, PrimaryWindow},
};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Phase {
    FrameInterval,
    Main,
    FixedLoop,
    Update,
    PostUpdate,
    Render,
    Surface,
    BeforeSubmit,
    RenderWork,
    GraphSubmit,
    Submit,
    AfterGraph,
}

impl Phase {
    const ALL: [Self; 12] = [
        Self::FrameInterval,
        Self::Main,
        Self::FixedLoop,
        Self::Update,
        Self::PostUpdate,
        Self::Render,
        Self::Surface,
        Self::BeforeSubmit,
        Self::RenderWork,
        Self::GraphSubmit,
        Self::Submit,
        Self::AfterGraph,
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
            Self::BeforeSubmit => "render_before_submit",
            Self::RenderWork => "render_work_before_submit",
            Self::GraphSubmit => "render_graph_submit",
            Self::Submit => "render_submit",
            Self::AfterGraph => "after_render_graph",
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

#[derive(Resource, Clone, Copy, Default)]
struct FrameContext {
    frame: Option<u32>,
    scene: Option<crate::race::RacePhase>,
    settings_open: bool,
    settings_closing: bool,
    focused: bool,
    refresh_ms: f64,
    monitor_millihertz: Option<u32>,
}

fn extract_frame_context(mut commands: Commands, context: Extract<Res<FrameContext>>) {
    commands.insert_resource(**context);
}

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
            self.record(phase, begin.elapsed().as_secs_f64() * 1000.0);
        }
    }

    fn record(&mut self, phase: Phase, ms: f64) {
        let sample = &mut self.samples[phase as usize];
        sample.last_ms = ms;
        sample.values.push(ms);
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
            let p99_ms = samples.values[(count * 99).div_ceil(100) - 1];
            let max_ms = samples.values[count - 1];
            debug!(
                phase = phase.label(),
                mean_ms,
                p95_ms,
                p99_ms,
                max_ms,
                samples = count,
                "frame phase timing"
            );
            samples.values.clear();
        }
    }
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<Timings>()
        .init_resource::<FrameContext>()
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
            .add_systems(ExtractSchedule, extract_frame_context)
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
                    end_submit
                        .after(RenderSystems::Render)
                        .before(RenderSystems::Cleanup),
                ),
            )
            .add_systems(
                RenderGraph,
                (
                    mark_before_submit
                        .after(RenderGraphSystems::Render)
                        .before(RenderGraphSystems::Submit),
                    (|mut timings: ResMut<Timings>| timings.end(Phase::GraphSubmit))
                        .after(RenderGraphSystems::Submit)
                        .before(RenderGraphSystems::Finish),
                    (|mut timings: ResMut<Timings>| timings.begin(Phase::AfterGraph))
                        .after(RenderGraphSystems::Finish),
                ),
            );
    }
}

fn begin_main(
    mut timings: ResMut<Timings>,
    mut context: ResMut<FrameContext>,
    frame: Option<Res<FrameCount>>,
    scene: Option<Res<State<crate::race::RacePhase>>>,
    settings: Option<Res<crate::menu::settings::Panel>>,
    windows: Query<(&Window, Option<&OnMonitor>), With<PrimaryWindow>>,
    monitors: Query<&Monitor>,
) {
    let now = Instant::now();
    let window = windows.single().ok();
    if let Some(previous) = timings.previous_frame.replace(now) {
        let frame_ms = (now - previous).as_secs_f64() * 1000.0;
        timings.record(Phase::FrameInterval, frame_ms);
        let main_ms = timings.latest(Phase::Main);
        #[cfg(feature = "performance-replay")]
        trace!(target: "nfm_perf", main_ms, interval_ms = frame_ms,
            focused = context.focused, "app sample");
        if main_ms > context.refresh_ms || (context.focused && frame_ms > context.refresh_ms * 1.5)
        {
            debug!(
                frame = context.frame,
                scene = ?context.scene,
                settings_open = context.settings_open,
                settings_closing = context.settings_closing,
                focused = context.focused,
                monitor_millihertz = context.monitor_millihertz,
                refresh_ms = context.refresh_ms,
                interval_ms = frame_ms,
                main_ms,
                main_over_refresh = main_ms > context.refresh_ms,
                fixed_ms = timings.latest(Phase::FixedLoop),
                update_ms = timings.latest(Phase::Update),
                post_update_ms = timings.latest(Phase::PostUpdate),
                "slow app frame"
            );
        }
    }
    let monitor = window
        .and_then(|(_, monitor)| monitor)
        .and_then(|monitor| monitors.get(monitor.0).ok());
    *context = FrameContext {
        frame: frame.map(|frame| frame.0),
        scene: scene.as_deref().map(|scene| *scene.get()),
        settings_open: settings.as_ref().is_some_and(|panel| panel.open),
        settings_closing: settings.as_ref().is_some_and(|panel| panel.closing),
        focused: window.is_some_and(|(window, _)| window.focused),
        refresh_ms: super::frame_budget_ms(monitor),
        monitor_millihertz: monitor.and_then(|monitor| monitor.refresh_rate_millihertz),
    };
    timings.samples[Phase::Main as usize].begin = Some(Instant::now());
}

fn begin_render(mut timings: ResMut<Timings>) {
    timings.begin(Phase::Render);
    timings.samples[Phase::BeforeSubmit as usize].begin =
        timings.samples[Phase::Render as usize].begin;
    for phase in [
        Phase::Surface,
        Phase::BeforeSubmit,
        Phase::RenderWork,
        Phase::GraphSubmit,
        Phase::AfterGraph,
        Phase::Submit,
    ] {
        timings.samples[phase as usize].last_ms = 0.0;
    }
}

fn mark_before_submit(mut timings: ResMut<Timings>) {
    timings.end(Phase::BeforeSubmit);
    // Surface preparation can block on an image release. Exclude its wall-clock
    // interval from the work estimate, including any work overlapping that wait.
    let work_ms = (timings.latest(Phase::BeforeSubmit) - timings.latest(Phase::Surface)).max(0.0);
    timings.record(Phase::RenderWork, work_ms);
    timings.begin(Phase::GraphSubmit);
}

fn end_submit(mut timings: ResMut<Timings>) {
    timings.end(Phase::Submit);
    timings.end(Phase::AfterGraph);
}

fn end_render(
    mut timings: ResMut<Timings>,
    context: Option<Res<FrameContext>>,
    pipelines: Option<Res<PipelineCache>>,
) {
    timings.end(Phase::Render);
    if let Some(context) = context {
        let surface_ms = timings.latest(Phase::Surface);
        let render_work_ms = timings.latest(Phase::RenderWork);
        let graph_submit_ms = timings.latest(Phase::GraphSubmit);
        let after_graph_ms = timings.latest(Phase::AfterGraph);
        let readiness_ms = render_work_ms + graph_submit_ms;
        #[cfg(feature = "performance-replay")]
        trace!(target: "nfm_perf", readiness_ms, surface_ms, graph_submit_ms,
            focused = context.focused, "render sample");
        if [readiness_ms, surface_ms, after_graph_ms]
            .into_iter()
            .any(|ms| ms > context.refresh_ms)
        {
            debug!(
                frame = context.frame,
                scene = ?context.scene,
                settings_open = context.settings_open,
                settings_closing = context.settings_closing,
                focused = context.focused,
                refresh_ms = context.refresh_ms,
                monitor_millihertz = context.monitor_millihertz,
                readiness_ms,
                surface_ms,
                render_work_ms,
                graph_submit_ms,
                after_graph_ms,
                render_submit_ms = timings.latest(Phase::Submit),
                render_ms = timings.latest(Phase::Render),
                pending_pipelines = pipelines.as_ref().map(|cache| cache.waiting_pipelines().count()),
                "slow render frame"
            );
        }
    }
    timings.report();
}
fn begin_surface(mut timings: ResMut<Timings>) {
    timings.begin(Phase::Surface);
}
fn end_surface(mut timings: ResMut<Timings>) {
    timings.end(Phase::Surface);
}
