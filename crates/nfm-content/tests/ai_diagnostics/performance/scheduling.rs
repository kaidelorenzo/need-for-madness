//! Per-invocation phase measurements; background completion is never charged to
//! whichever tick happens to drain a shared counter.
use super::*;
use std::collections::BTreeMap;
#[path = "capture.rs"]
mod capture;

#[derive(Clone, Default)]
struct Samples {
    phases: BTreeMap<&'static str, Vec<Duration>>,
    cpu: BTreeMap<&'static str, Vec<Duration>>,
    slowest: BTreeMap<&'static str, Vec<Slowest>>,
    model_work: BTreeMap<&'static str, ModelWork>,
    live_physics_forks: u64,
    live_route_searches: u64,
}
#[derive(Clone, Default)]
struct Work(Arc<Mutex<Samples>>);
struct Started {
    wall: Instant,
    cpu: Option<Duration>,
    thread: std::thread::ThreadId,
    source_tick: Option<u64>,
    player: Option<u64>,
    ready: Option<bool>,
    steps: u64,
    walls: u64,
    materials: u64,
}
#[derive(Clone, Default, Debug)]
struct ModelWork {
    candidates: u64,
    steps: u64,
    wall_tests_bound: u64,
    material_tests_bound: u64,
}
#[derive(Clone, Debug)]
struct Slowest {
    wall: Duration,
    cpu: Option<Duration>,
    source_tick: Option<u64>,
    player: Option<u64>,
}
impl tracing::field::Visit for Started {
    fn record_i64(&mut self, field: &tracing::field::Field, value: i64) {
        if let Ok(value) = u64::try_from(value) {
            self.record_u64(field, value);
        }
    }
    fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
        match field.name() {
            "source_tick" | "tick" => self.source_tick = Some(value),
            "player" => self.player = Some(value),
            "steps" => self.steps = value,
            "walls" => self.walls = value,
            "materials" => self.materials = value,
            _ => {}
        }
    }
    fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
        if field.name() == "ready" {
            self.ready = Some(value);
        }
    }
    fn record_debug(&mut self, _: &tracing::field::Field, _: &dyn std::fmt::Debug) {}
}
#[allow(
    clippy::unnecessary_wraps,
    reason = "CPU timing is optional on other platforms"
)]
pub(super) fn thread_cpu() -> Option<Duration> {
    #[cfg(target_os = "linux")]
    {
        Some(
            rustix::time::clock_gettime(rustix::time::ClockId::ThreadCPUTime)
                .try_into()
                .unwrap(),
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}
impl<S: tracing::Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Work {
    fn on_new_span(
        &self,
        attributes: &tracing::span::Attributes<'_>,
        id: &tracing::span::Id,
        ctx: Context<'_, S>,
    ) {
        let mut started = Started {
            wall: Instant::now(),
            cpu: thread_cpu(),
            thread: std::thread::current().id(),
            source_tick: None,
            player: None,
            ready: None,
            steps: 0,
            walls: 0,
            materials: 0,
        };
        attributes.record(&mut started);
        ctx.span(id).unwrap().extensions_mut().insert(started);
    }
    fn on_record(
        &self,
        id: &tracing::span::Id,
        fields: &tracing::span::Record<'_>,
        ctx: Context<'_, S>,
    ) {
        let span = ctx.span(id).unwrap();
        fields.record(span.extensions_mut().get_mut::<Started>().unwrap());
    }
    fn on_close(&self, id: tracing::span::Id, ctx: Context<'_, S>) {
        let span = ctx.span(&id).unwrap();
        let live = span
            .scope()
            .any(|parent| parent.metadata().name() == "ai_control");
        let name = span.metadata().name();
        let extensions = span.extensions();
        let started = extensions.get::<Started>().unwrap();
        let elapsed = started.wall.elapsed();
        // These phases are synchronous. If a subscriber outlives its original
        // thread, its CPU clocks cannot be subtracted; report no sample instead.
        let cpu = (started.thread == std::thread::current().id())
            .then(thread_cpu)
            .flatten()
            .zip(started.cpu)
            .map(|(end, begin)| end.saturating_sub(begin));
        let mut samples = self.0.lock().unwrap();
        samples.live_physics_forks += u64::from(live && name == "motion_forecast");
        samples.live_route_searches += u64::from(live && name == "ground_route");
        let phase = match name {
            "ai_control" => "fast_control",
            "steering_feedback" if live => "live_steering_per_car",
            "ai_plan" => "background_plan_per_car",
            "planning_source" => "source_capture",
            phase @ ("planning_snapshot"
            | "planning_digest"
            | "planning_observations"
            | "planning_dispatch") => phase,
            "physics_drive" => "physics_drive",
            "physics_collide" => "physics_collide",
            "planning_application" if started.ready == Some(true) => "application_collect",
            "planning_application" => "application_wait",
            "ground_route" => "route_search",
            "clearance" => "contact_clearance",
            "clearance_physics" => "contact_physics_step",
            "clearance_safety" => "contact_safety_step",
            "planar_environment" if live => "live_model_environment",
            "planar_environment" => "background_model_environment",
            "planar_candidate" if live => "live_model_candidate",
            "planar_candidate" => "background_model_candidate",
            _ => return,
        };
        samples.phases.entry(phase).or_default().push(elapsed);
        if name == "planar_candidate" {
            let work = samples.model_work.entry(phase).or_default();
            work.candidates += 1;
            work.steps += started.steps;
            work.wall_tests_bound += started.steps * 4 * started.walls;
            work.material_tests_bound += started.steps * started.materials;
        }
        if let Some(cpu) = cpu {
            samples.cpu.entry(phase).or_default().push(cpu);
        }
        let slowest = samples.slowest.entry(phase).or_default();
        slowest.push(Slowest {
            wall: elapsed,
            cpu,
            source_tick: started.source_tick,
            player: started.player,
        });
        slowest.sort_unstable_by_key(|sample| std::cmp::Reverse(sample.wall));
        slowest.truncate(3);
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
                    | "planning_snapshot"
                    | "planning_digest"
                    | "planning_observations"
                    | "planning_dispatch"
                    | "physics_drive"
                    | "physics_collide"
                    | "planning_application"
                    | "ground_route"
                    | "motion_forecast"
                    | "planar_environment"
                    | "planar_candidate"
                    | "clearance"
                    | "clearance_physics"
                    | "clearance_safety"
            )
    })))
}

#[test]
fn completed_planning_result_collection_is_not_reported_as_waiting() {
    if crate::run_tracing_capture_in_child() {
        return;
    }
    let work = Work::default();
    tracing::subscriber::with_default(subscriber(work.clone()), || {
        for ready in [false, true] {
            let _span =
                tracing::trace_span!(target: "nfm_sim::ai::search", "planning_application", ready)
                    .entered();
        }
    });
    let samples = work.0.lock().unwrap();
    assert_eq!(samples.phases["application_collect"].len(), 1);
    assert_eq!(samples.phases["application_wait"].len(), 1);
}

#[test]
fn live_steering_uses_current_estimates_without_route_search_or_physics_rollouts() {
    if crate::run_tracing_capture_in_child() {
        return;
    }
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
        assert!(
            samples.slowest["background_plan_per_car"]
                .iter()
                .all(|sample| sample.source_tick.is_some() && sample.player.is_some())
        );
        #[cfg(target_os = "linux")]
        assert!(samples.cpu.contains_key("fast_control"));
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

#[test]
#[ignore = "paced late-race release profiling, including repair/stunt work and CPU versus wall time"]
fn report_late_race_planning_headroom() {
    distribution(17, 60, true);
}

#[test]
#[ignore = "replay exact captured v103 contact-heavy tails; verify original state digests before profiling"]
fn report_recorded_tail_scenes() {
    for (stage, frames) in [
        (
            17,
            &[
                (2106, 0xaded_e04f_371c_62ca, 0x120d_9c4f_f8f3_4d98),
                (5910, 0xb634_c071_caab_aa11, 0xde4d_03e2_08b7_0bc6),
            ][..],
        ),
        (
            26,
            &[
                (114, 0x787d_2508_3ac1_2ad4, 0xf8b6_5a82_5dec_a497),
                (126, 0xb2e8_4519_878b_6029, 0xab47_beb8_7a61_ada8),
                (5890, 0x7bfa_0871_5a68_7054, 0x94f6_f0c2_c98c_b1f9),
            ][..],
        ),
    ] {
        let def = definition(
            stage,
            nfm_sim::ai::config::GroundModel::Planar,
            &CAR_NAMES[..7],
        );
        let mut sim = Simulation::from_definition(&def);
        for &(frame, before_digest, after_digest) in frames {
            while sim.frame() < frame {
                sim.step([Input::NEUTRAL]);
            }
            let before = sim.snapshot();
            sim.step([Input::NEUTRAL]);
            let expected = sim.snapshot();
            assert_eq!(
                before.digest(),
                before_digest,
                "stage={stage} frame={frame} captured source"
            );
            assert_eq!(
                expected.digest(),
                after_digest,
                "stage={stage} frame={frame} original result"
            );
            let samples = capture::replay_tick(&def, &before, &expected);
            for (phase, work) in &samples.model_work {
                println!("MODEL_WORK stage={stage} frame={frame} phase={phase} {work:?}");
            }
            println!(
                "RECORDED_SCENE stage={stage} frame={frame} before_digest={before_digest:016x}"
            );
            for (phase, mut values) in samples.phases {
                report(
                    stage,
                    nfm_sim::ai::config::GroundModel::Planar,
                    &format!("scene_{frame}_{phase}"),
                    &mut values,
                );
            }
            for (phase, mut values) in samples.cpu {
                report(
                    stage,
                    nfm_sim::ai::config::GroundModel::Planar,
                    &format!("scene_{frame}_{phase}_thread_cpu"),
                    &mut values,
                );
            }
            assert_eq!(samples.live_physics_forks, 0);
            assert_eq!(samples.live_route_searches, 0);
        }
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
    let mut all_active = Vec::new();
    let mut active_bot_ticks = 0;
    let mut minimum_active = 6;
    tracing::subscriber::with_default(subscriber(work.clone()), || {
        sim.step([Input::NEUTRAL]);
        let started = Instant::now();
        for tick in 0..120 * seconds {
            let start = Instant::now();
            sim.step([Input::NEUTRAL]);
            let elapsed = start.elapsed();
            ticks.push(elapsed);
            let active = sim
                .ai_observations()
                .iter()
                .filter(|car| !car.human && car.active)
                .count();
            active_bot_ticks += active;
            minimum_active = minimum_active.min(active);
            if active == 6 {
                all_active.push(elapsed);
            }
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
    if !all_active.is_empty() {
        report(
            stage,
            nfm_sim::ai::config::GroundModel::Planar,
            &format!("{mode}_all_six_active"),
            &mut all_active,
        );
    }
    let samples = work.0.lock().unwrap().clone();
    for (phase, mut values) in samples.phases {
        report(
            stage,
            nfm_sim::ai::config::GroundModel::Planar,
            phase,
            &mut values,
        );
    }
    for (phase, mut values) in samples.cpu {
        report(
            stage,
            nfm_sim::ai::config::GroundModel::Planar,
            &format!("{phase}_thread_cpu"),
            &mut values,
        );
    }
    for (phase, samples) in samples.slowest {
        for sample in samples {
            println!(
                "CLOCK_SLOW stage={stage} paced={paced} phase={phase} wall_ms={:.4} thread_cpu_ms={:?} source_tick={:?} player={:?}",
                sample.wall.as_secs_f64() * 1000.0,
                sample.cpu.map(|cpu| cpu.as_secs_f64() * 1000.0),
                sample.source_tick,
                sample.player
            );
        }
    }
    println!(
        "CLOCK_WORK stage={stage} paced={paced} live_physics_forks={} live_route_searches={} minimum_active={minimum_active} active_bot_seconds={:.3}",
        samples.live_physics_forks,
        samples.live_route_searches,
        f64::from(u32::try_from(active_bot_ticks).unwrap()) / 120.0
    );
}

#[test]
#[ignore = "contact-proof component attribution with every-tick state comparison; tracing costs are separate from primary timing"]
fn report_contact_clearance_components() {
    for stage in [7, 17, 26] {
        let def = definition(
            stage,
            nfm_sim::ai::config::GroundModel::Planar,
            &CAR_NAMES[..7],
        );
        let mut reference = Simulation::from_definition(&def);
        let expected: Vec<_> = (0..120 * 60)
            .map(|_| {
                reference.step([Input::NEUTRAL]);
                reference.snapshot().digest()
            })
            .collect();
        let work = Work::default();
        let dispatch = tracing::Dispatch::new(subscriber(work.clone()));
        let mut replay = Simulation::from_definition(&def);
        tracing::dispatcher::with_default(&dispatch, || {
            // The reference run may first register these callsites without a
            // subscriber. Rebuild before timing and require every component.
            tracing::callsite::rebuild_interest_cache();
            for (tick, digest) in expected.iter().enumerate() {
                replay.step([Input::NEUTRAL]);
                assert_eq!(
                    replay.snapshot().digest(),
                    *digest,
                    "instrumented stage={stage} tick={tick}"
                );
            }
        });
        let mut sequence = blake3::Hasher::new();
        for digest in &expected {
            sequence.update(&digest.to_le_bytes());
        }
        println!(
            "CONTACT_SEQUENCE stage={stage} ticks={} sequence_hash={} final_digest={:016x}",
            expected.len(),
            sequence.finalize(),
            expected.last().unwrap()
        );
        let samples = work.0.lock().unwrap();
        for phase in [
            "contact_clearance",
            "contact_physics_step",
            "contact_safety_step",
        ] {
            {
                let values = samples
                    .phases
                    .get(phase)
                    .expect("exercise every contact-proof component");
                let cpu: Duration = samples.cpu.get(phase).into_iter().flatten().sum();
                let wall: Duration = values.iter().sum();
                println!(
                    "CONTACT_COMPONENT stage={stage} phase={phase} samples={} total_wall_ms={:.4} total_cpu_ms={:.4}",
                    values.len(),
                    wall.as_secs_f64() * 1000.0,
                    cpu.as_secs_f64() * 1000.0
                );
                report(
                    stage,
                    nfm_sim::ai::config::GroundModel::Planar,
                    phase,
                    &mut values.clone(),
                );
            }
        }
    }
}
