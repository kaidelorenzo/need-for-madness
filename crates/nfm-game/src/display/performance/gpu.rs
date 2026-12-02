//! Timestamp queries for the render graph and its slowest sampled passes.
use bevy::{
    diagnostic::DiagnosticsStore,
    ecs::system::NonSendMarker,
    prelude::*,
    render::{
        RenderApp,
        diagnostic::{RecordDiagnostics, resolve_encoder},
        renderer::{RenderContext, RenderGraph, RenderGraphSystems},
    },
    window::{Monitor, OnMonitor, PrimaryWindow},
};

const FRAME_PATH: &str = "render/frame_commands/elapsed_gpu";

pub(super) fn install(app: &mut App) {
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render.add_systems(
            RenderGraph,
            (
                begin_frame
                    .after(RenderGraphSystems::Begin)
                    .before(RenderGraphSystems::Render),
                end_frame
                    .after(RenderGraphSystems::Render)
                    .before(resolve_encoder)
                    .before(RenderGraphSystems::Submit),
            ),
        );
        app.add_systems(Update, report);
    }
}

// The recorder pairs spans by thread. Both boundaries run on the render thread.
fn begin_frame(_: NonSendMarker, mut context: RenderContext) {
    if let Some(recorder) = context.diagnostic_recorder() {
        recorder.begin_time_span(context.command_encoder(), "frame_commands".into());
    }
}

fn end_frame(_: NonSendMarker, mut context: RenderContext) {
    if let Some(recorder) = context.diagnostic_recorder() {
        recorder.end_time_span(context.command_encoder());
    }
}

#[derive(Default)]
struct Samples {
    last_sample: Option<bevy::platform::time::Instant>,
    report_at: f64,
    monitor_millihertz: Option<u32>,
    times: Vec<f64>,
    peak_ms: f64,
    peak_passes: Vec<(String, f64)>,
}

#[expect(clippy::needless_pass_by_value, reason = "Bevy system parameters")]
fn report(
    time: Res<Time<Real>>,
    diagnostics: Res<DiagnosticsStore>,
    windows: Query<Option<&OnMonitor>, With<PrimaryWindow>>,
    monitors: Query<&Monitor>,
    mut samples: Local<Samples>,
) {
    let Some(frame) = diagnostics
        .iter()
        .find(|entry| entry.path().as_str() == FRAME_PATH)
        .and_then(bevy::diagnostic::Diagnostic::measurement)
    else {
        return;
    };
    if samples.last_sample == Some(frame.time) {
        return;
    }
    let first_sample = samples.last_sample.replace(frame.time).is_none();
    let now = time.elapsed_secs_f64();
    let monitor = windows
        .single()
        .ok()
        .flatten()
        .and_then(|monitor| monitors.get(monitor.0).ok());
    let refresh_ms = super::frame_budget_ms(monitor);
    let monitor_millihertz = monitor.and_then(|monitor| monitor.refresh_rate_millihertz);
    if first_sample || samples.monitor_millihertz != monitor_millihertz {
        samples.times.clear();
        samples.peak_ms = 0.0;
        samples.peak_passes.clear();
        samples.monitor_millihertz = monitor_millihertz;
        samples.report_at = now + 2.0;
    }
    #[cfg(feature = "performance-replay")]
    trace!(target: "nfm_perf", gpu_ms = frame.value,
        sample_age_ms = frame.time.elapsed().as_secs_f64() * 1000.0, "GPU sample");
    if frame.value > samples.peak_ms {
        samples.peak_ms = frame.value;
        let mut passes = diagnostics
            .iter()
            .filter_map(|entry| {
                let path = entry.path().as_str();
                let pass = path.strip_prefix("render/")?.strip_suffix("/elapsed_gpu")?;
                let pass = pass.strip_prefix("frame_commands/").unwrap_or(pass);
                let sample = entry
                    .measurement()
                    .filter(|sample| sample.time == frame.time)?;
                (path != FRAME_PATH).then_some((pass, sample.value))
            })
            .collect::<Vec<_>>();
        passes.sort_by(|a, b| b.1.total_cmp(&a.1));
        samples.peak_passes = passes
            .into_iter()
            .take(4)
            .map(|(name, ms)| (name.to_owned(), ms))
            .collect();
    }
    samples.times.push(frame.value);
    if frame.value > refresh_ms {
        trace!(
            gpu_ms = frame.value,
            refresh_ms,
            sample_age_ms = frame.time.elapsed().as_secs_f64() * 1000.0,
            "GPU frame over refresh interval"
        );
    }
    if now < samples.report_at {
        return;
    }
    samples.report_at = now + 2.0;
    let working_target_ms = refresh_ms * 0.84;
    samples.times.sort_by(f64::total_cmp);
    let times = &samples.times;
    let count = times.len();
    debug!(
        monitor_millihertz,
        refresh_ms,
        working_target_ms,
        samples = count,
        above_target = count - times.partition_point(|&ms| ms <= working_target_ms),
        above_refresh = count - times.partition_point(|&ms| ms <= refresh_ms),
        p95_ms = times[(count * 95).div_ceil(100) - 1],
        p99_ms = times[(count * 99).div_ceil(100) - 1],
        max_ms = times[count - 1],
        peak_passes = ?samples.peak_passes,
        "GPU frame timing"
    );
    samples.times.clear();
    samples.peak_ms = 0.0;
    samples.peak_passes.clear();
}
