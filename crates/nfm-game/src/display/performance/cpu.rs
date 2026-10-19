//! Opt-in wall-clock measurements of frame regions, including scheduling/waiting.
//! Main and render worlds report independently: their timings can overlap.
use bevy::{
    app::MainScheduleOrder,
    ecs::schedule::ScheduleLabel,
    prelude::*,
    render::{
        Render, RenderApp, RenderSystems,
        renderer::{RenderGraph, RenderGraphSystems},
        view::window::prepare_windows,
    },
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
    GraphEncode,
    GraphSubmit,
    RenderFinalize,
}
impl Phase {
    const ALL: [Self; 10] = [
        Self::FrameInterval,
        Self::Main,
        Self::FixedLoop,
        Self::Update,
        Self::PostUpdate,
        Self::Render,
        Self::Surface,
        Self::GraphEncode,
        Self::GraphSubmit,
        Self::RenderFinalize,
    ];
    fn label(self) -> &'static str {
        match self {
            Self::FrameInterval => "frame_interval",
            Self::Main => "main_schedules",
            Self::FixedLoop => "fixed_loop",
            Self::Update => "update",
            Self::PostUpdate => "post_update",
            Self::Render => "render_schedule",
            Self::Surface => "surface_prepare",
            Self::GraphEncode => "graph_encode",
            Self::GraphSubmit => "graph_submit",
            Self::RenderFinalize => "render_finalize",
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
    values: Vec<f64>,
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
        if phase == Phase::Main
            && let Some(previous) = self.previous_frame.replace(now)
        {
            self.samples[Phase::FrameInterval as usize]
                .values
                .push((now - previous).as_secs_f64() * 1000.0);
        }
        self.samples[phase as usize].begin = Some(now);
    }
    fn end(&mut self, phase: Phase) {
        let sample = &mut self.samples[phase as usize];
        if let Some(begin) = sample.begin.take() {
            sample.values.push(begin.elapsed().as_secs_f64() * 1000.0);
        }
    }
    #[allow(clippy::cast_precision_loss)] // Frame counts in a two-second sample window fit f64 exactly.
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
                "Frame phase timing"
            );
            samples.values.clear();
        }
    }
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<Timings>();
    for phase in [
        Phase::Main,
        Phase::FixedLoop,
        Phase::Update,
        Phase::PostUpdate,
    ] {
        app.add_systems(
            Boundary::Begin(phase),
            move |mut timings: ResMut<Timings>| timings.begin(phase),
        );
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
        render_app.init_resource::<Timings>().add_systems(
            Render,
            (
                begin_render.before(RenderSystems::ExtractCommands),
                end_render.after(RenderSystems::PostCleanup),
                end_finalize
                    .after(RenderSystems::Render)
                    .before(RenderSystems::Cleanup),
                begin_surface
                    .before(prepare_windows)
                    .in_set(RenderSystems::PrepareViews),
                end_surface
                    .after(prepare_windows)
                    .in_set(RenderSystems::PrepareViews),
            ),
        );
        render_app.add_systems(
            RenderGraph,
            (
                begin_encoding.before(RenderGraphSystems::Begin),
                begin_submit
                    .after(RenderGraphSystems::Render)
                    .before(RenderGraphSystems::Submit),
                end_submit
                    .after(RenderGraphSystems::Submit)
                    .before(RenderGraphSystems::Finish),
                begin_finalize.after(RenderGraphSystems::Finish),
            ),
        );
    }
}
fn begin_encoding(mut timings: ResMut<Timings>) {
    timings.begin(Phase::GraphEncode);
}
fn begin_submit(mut timings: ResMut<Timings>) {
    timings.end(Phase::GraphEncode);
    timings.begin(Phase::GraphSubmit);
}
fn end_submit(mut timings: ResMut<Timings>) {
    timings.end(Phase::GraphSubmit);
}
// render_system presents after running RenderGraph. Start at its final boundary,
// then stop outside the system; no replacement or fork of Bevy's renderer needed.
fn begin_finalize(mut timings: ResMut<Timings>) {
    timings.begin(Phase::RenderFinalize);
}
fn end_finalize(mut timings: ResMut<Timings>) {
    timings.end(Phase::RenderFinalize);
}
fn begin_render(mut timings: ResMut<Timings>) {
    timings.begin(Phase::Render);
}
fn end_render(mut timings: ResMut<Timings>) {
    timings.end(Phase::Render);
    timings.report();
}
fn begin_surface(mut timings: ResMut<Timings>) {
    timings.begin(Phase::Surface);
}
fn end_surface(mut timings: ResMut<Timings>) {
    timings.end(Phase::Surface);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn render_boundaries_initialize_with_bevys_render_schedule_without_a_gpu() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        let mut render = bevy::app::SubApp::new();
        render.add_schedule(Render::base_schedule());
        render.add_schedule(RenderGraph::base_schedule());
        render.add_systems(
            RenderGraph,
            (
                (|timings: Res<Timings>| {
                    assert!(timings.samples[Phase::GraphEncode as usize].begin.is_some());
                    assert!(timings.samples[Phase::GraphSubmit as usize].begin.is_none());
                })
                .in_set(RenderGraphSystems::Render),
                (|timings: Res<Timings>| {
                    assert!(timings.samples[Phase::GraphEncode as usize].begin.is_none());
                    assert!(timings.samples[Phase::GraphSubmit as usize].begin.is_some());
                })
                .in_set(RenderGraphSystems::Submit),
                (|timings: Res<Timings>| {
                    assert!(timings.samples[Phase::GraphSubmit as usize].begin.is_none());
                    assert!(
                        timings.samples[Phase::RenderFinalize as usize]
                            .begin
                            .is_none()
                    );
                })
                .in_set(RenderGraphSystems::Finish),
            ),
        );
        render.add_systems(
            Render,
            (|world: &mut World| world.run_schedule(RenderGraph)).in_set(RenderSystems::Render),
        );
        // Retain the real system's ordering node without requiring a GPU/window.
        render.add_systems(
            Render,
            prepare_windows
                .run_if(|| false)
                .in_set(RenderSystems::PrepareViews),
        );
        app.insert_sub_app(RenderApp, render);
        install(&mut app);
        let render = app.sub_app_mut(RenderApp);
        render.world_mut().run_schedule(Render);
        let timings = render.world().resource::<Timings>();
        for phase in [
            Phase::Render,
            Phase::Surface,
            Phase::GraphEncode,
            Phase::GraphSubmit,
            Phase::RenderFinalize,
        ] {
            assert_eq!(timings.samples[phase as usize].values.len(), 1);
            assert!(timings.samples[phase as usize].begin.is_none());
        }
        assert!(
            timings.samples[Phase::Surface as usize].values[0]
                <= timings.samples[Phase::Render as usize].values[0]
        );
    }
    #[test]
    fn main_regions_record_once_per_frame_and_finish_without_open_spans() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        install(&mut app);
        // Test schedule boundaries independently of the wall-clock reporting window.
        app.world_mut().resource_mut::<Timings>().report_at =
            Instant::now() + Duration::from_secs(3600);
        for _ in 0..3 {
            app.update();
        }
        let timings = app.world().resource::<Timings>();
        for phase in [
            Phase::Main,
            Phase::FixedLoop,
            Phase::Update,
            Phase::PostUpdate,
        ] {
            assert_eq!(timings.samples[phase as usize].values.len(), 3, "{phase:?}");
            assert!(timings.samples[phase as usize].begin.is_none());
        }
        assert_eq!(
            timings.samples[Phase::FrameInterval as usize].values.len(),
            2
        );
    }
}
