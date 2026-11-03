//! Opt-in wall-clock measurements of main and render-world frame regions.
use bevy::{
    app::MainScheduleOrder,
    ecs::schedule::ScheduleLabel,
    prelude::*,
    render::{Render, RenderApp, RenderSystems, view::window::prepare_windows},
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
}

impl Phase {
    const ALL: [Self; 7] = [
        Self::FrameInterval,
        Self::Main,
        Self::FixedLoop,
        Self::Update,
        Self::PostUpdate,
        Self::Render,
        Self::Surface,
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
                begin_surface
                    .before(prepare_windows)
                    .in_set(RenderSystems::PrepareViews),
                end_surface
                    .after(prepare_windows)
                    .in_set(RenderSystems::PrepareViews),
            ),
        );
    }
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
