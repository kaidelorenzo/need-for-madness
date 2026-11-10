//! Per-invocation phase measurements; background completion is never charged to
//! whichever tick happens to drain a shared counter.
use super::*;
use std::collections::BTreeMap;

#[derive(Clone, Default)]
struct Samples {
    phases: BTreeMap<&'static str, Vec<Duration>>,
    live_physics_forks: u64,
    live_route_searches: u64,
}
#[derive(Clone, Default)]
struct Work(Arc<Mutex<Samples>>);
struct Started(Instant);
impl<S: tracing::Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Work {
    fn on_new_span(
        &self,
        _: &tracing::span::Attributes<'_>,
        id: &tracing::span::Id,
        ctx: Context<'_, S>,
    ) {
        ctx.span(id)
            .unwrap()
            .extensions_mut()
            .insert(Started(Instant::now()));
    }
    fn on_close(&self, id: tracing::span::Id, ctx: Context<'_, S>) {
        let span = ctx.span(&id).unwrap();
        let live = span
            .scope()
            .any(|parent| parent.metadata().name() == "ai_control");
        let name = span.metadata().name();
        let mut samples = self.0.lock().unwrap();
        samples.live_physics_forks += u64::from(live && name == "motion_forecast");
        samples.live_route_searches += u64::from(live && name == "ground_route");
        let phase = match name {
            "ai_control" => "fast_control",
            "steering_feedback" if live => "live_steering_per_car",
            "ai_plan" => "background_plan_per_car",
            "planning_source" => "source_capture",
            "physics_drive" => "physics_drive",
            "physics_collide" => "physics_collide",
            "planning_application" => "application_wait",
            "ground_route" => "route_search",
            _ => return,
        };
        let elapsed = span.extensions().get::<Started>().unwrap().0.elapsed();
        samples.phases.entry(phase).or_default().push(elapsed);
    }
}

fn subscriber(work: Work) -> impl tracing::Subscriber {
    tracing_subscriber::registry().with(work.with_filter(filter_fn(|m| {
        (m.target() == "nfm_sim::tick" || m.target() == "nfm_sim::ai::search")
            && matches!(
                m.name(),
                "ai_control"
                    | "steering_feedback"
                    | "ai_plan"
                    | "planning_source"
                    | "physics_drive"
                    | "physics_collide"
                    | "planning_application"
                    | "ground_route"
                    | "motion_forecast"
            )
    })))
}

#[test]
fn live_steering_uses_current_estimates_without_route_search_or_physics_rollouts() {
    for stage in [7, 17] {
        let def = definition(
            stage,
            nfm_sim::ai::config::GroundModel::Planar,
            &CAR_NAMES[..7],
        );
        let mut sim = Simulation::from_definition(&def);
        let work = Work::default();
        tracing::subscriber::with_default(subscriber(work.clone()), || {
            for _ in 0..120 * 8 {
                sim.step([Input::NEUTRAL]);
            }
        });
        let samples = work.0.lock().unwrap().clone();
        assert!(
            samples
                .phases
                .get("live_steering_per_car")
                .is_some_and(|samples| samples.len() > 120)
        );
        assert!(samples.phases.contains_key("background_plan_per_car"));
        assert_eq!(
            samples.live_physics_forks, 0,
            "stage {stage}: a fast controller forked full physics"
        );
        assert_eq!(
            samples.live_route_searches, 0,
            "stage {stage}: a fast controller searched for a route"
        );
    }
}

#[test]
#[ignore = "release profiling of live control, owned background plans and deterministic application waits"]
fn report_planning_and_control_distribution() {
    for stage in [1, 7, 17, 26] {
        distribution(stage, 60, false);
    }
}

#[test]
#[ignore = "paced release profiling; sleeps between ticks while background planning runs"]
fn report_realtime_planning_headroom() {
    for stage in [7, 17, 26] {
        distribution(stage, 8, true);
    }
}

fn distribution(stage: u8, seconds: u32, paced: bool) {
    let def = definition(
        stage,
        nfm_sim::ai::config::GroundModel::Planar,
        &CAR_NAMES[..7],
    );
    let mut sim = Simulation::from_definition(&def);
    let work = Work::default();
    let mut ticks = Vec::new();
    tracing::subscriber::with_default(subscriber(work.clone()), || {
        sim.step([Input::NEUTRAL]);
        let started = Instant::now();
        for tick in 0..120 * seconds {
            let start = Instant::now();
            sim.step([Input::NEUTRAL]);
            ticks.push(start.elapsed());
            if paced {
                let deadline = started + Duration::from_secs_f64(f64::from(tick + 1) / 120.0);
                std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
            }
        }
    });
    let mode = if paced {
        "paced_120hz_tick"
    } else {
        "unpaced_tick_with_tracing"
    };
    report(
        stage,
        nfm_sim::ai::config::GroundModel::Planar,
        mode,
        &mut ticks,
    );
    let samples = work.0.lock().unwrap().clone();
    for (phase, mut values) in samples.phases {
        report(
            stage,
            nfm_sim::ai::config::GroundModel::Planar,
            phase,
            &mut values,
        );
    }
    println!(
        "CLOCK_WORK stage={stage} paced={paced} live_physics_forks={} live_route_searches={}",
        samples.live_physics_forks, samples.live_route_searches
    );
}
