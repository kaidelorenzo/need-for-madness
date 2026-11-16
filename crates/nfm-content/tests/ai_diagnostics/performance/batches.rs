//! Original-run batch timing. No timing participates in simulation decisions.
use super::scheduling::thread_cpu;
use super::*;
use std::collections::BTreeMap;

#[derive(Clone, Default)]
struct Batches(Arc<Mutex<BTreeMap<u64, Batch>>>);
struct Batch {
    source: u64,
    apply: u64,
    created: Instant,
    started: Option<Instant>,
    finished: Option<Instant>,
    application: Option<Application>,
    cars: BTreeMap<u64, Car>,
}
#[derive(Clone, Copy)]
struct Application {
    ready: bool,
    elapsed: Duration,
    available: Duration,
    cpu: Option<Duration>,
}
#[derive(Default)]
struct Phase {
    calls: u64,
    wall: Duration,
    cpu: Option<Duration>,
}
#[derive(Default)]
struct Car {
    phases: BTreeMap<&'static str, Phase>,
    started: Option<Instant>,
    finished: Option<Instant>,
}
#[derive(Clone, Copy, Default)]
struct Fields {
    source: u64,
    apply: u64,
    key: u64,
    player: Option<u64>,
    ready: bool,
    completed: bool,
    entered: Option<Instant>,
    cpu: Option<Duration>,
    owner: Option<std::thread::ThreadId>,
    depth: u32,
}
impl tracing::field::Visit for Fields {
    fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
        match field.name() {
            "source_tick" => self.source = value,
            "apply_tick" => self.apply = value,
            "key" => self.key = value,
            "player" => self.player = Some(value),
            _ => {}
        }
    }
    fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
        match field.name() {
            "ready" => self.ready = value,
            "completed" => self.completed = value,
            _ => {}
        }
    }
    fn record_debug(&mut self, _: &tracing::field::Field, _: &dyn std::fmt::Debug) {}
}
impl<S: tracing::Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Batches {
    fn on_new_span(
        &self,
        attrs: &tracing::span::Attributes<'_>,
        id: &tracing::span::Id,
        ctx: Context<'_, S>,
    ) {
        let mut fields = Fields::default();
        attrs.record(&mut fields);
        let span = ctx.span(id).unwrap();
        if span.metadata().name() == "planning_batch" {
            self.0.lock().unwrap().insert(
                fields.key,
                Batch {
                    source: fields.source,
                    apply: fields.apply,
                    created: Instant::now(),
                    started: None,
                    finished: None,
                    application: None,
                    cars: BTreeMap::new(),
                },
            );
        }
        span.extensions_mut().insert(fields);
    }
    fn on_record(
        &self,
        id: &tracing::span::Id,
        values: &tracing::span::Record<'_>,
        ctx: Context<'_, S>,
    ) {
        let now = Instant::now();
        let span = ctx.span(id).unwrap();
        let fields = {
            let mut ext = span.extensions_mut();
            let fields = ext.get_mut::<Fields>().unwrap();
            values.record(fields);
            *fields
        };
        if span.metadata().name() == "planning_batch" && fields.completed {
            self.0
                .lock()
                .unwrap()
                .get_mut(&fields.key)
                .unwrap()
                .finished = Some(now);
        }
    }
    fn on_enter(&self, id: &tracing::span::Id, ctx: Context<'_, S>) {
        let now = Instant::now();
        let cpu = thread_cpu();
        let span = ctx.span(id).unwrap();
        let batch_key = {
            let mut ext = span.extensions_mut();
            let fields = ext.get_mut::<Fields>().unwrap();
            if span.metadata().name() == "planning_batch" {
                Some(fields.key)
            } else {
                let thread = std::thread::current().id();
                if *fields.owner.get_or_insert(thread) == thread {
                    if fields.depth == 0 {
                        fields.entered = Some(now);
                        fields.cpu = cpu;
                    }
                    fields.depth += 1;
                }
                None
            }
        };
        if let Some(key) = batch_key {
            self.0
                .lock()
                .unwrap()
                .get_mut(&key)
                .unwrap()
                .started
                .get_or_insert(now);
        }
    }
    fn on_exit(&self, id: &tracing::span::Id, ctx: Context<'_, S>) {
        let now = Instant::now();
        let cpu_end = thread_cpu();
        let span = ctx.span(id).unwrap();
        let name = span.metadata().name();
        if name == "planning_batch" {
            return;
        }
        let fields = {
            let mut ext = span.extensions_mut();
            let fields = ext.get_mut::<Fields>().unwrap();
            // Inherited span context on a worker is not another invocation.
            if fields.owner != Some(std::thread::current().id()) {
                return;
            }
            fields.depth -= 1;
            if fields.depth != 0 {
                return;
            }
            *fields
        };
        let elapsed = now.duration_since(fields.entered.unwrap());
        let cpu = cpu_end
            .zip(fields.cpu)
            .map(|(end, start)| end.saturating_sub(start));
        // Resolve ancestry before taking the collector lock. Never hold it
        // while accessing span extensions: worker context enters those spans.
        let batch_key = span
            .scope()
            .find(|p| p.metadata().name() == "planning_batch")
            .map(|p| p.extensions().get::<Fields>().unwrap().key);
        let player = fields.player.or_else(|| {
            span.scope()
                .skip(1)
                .find_map(|p| p.extensions().get::<Fields>().and_then(|f| f.player))
        });
        let mut batches = self.0.lock().unwrap();
        if name == "planning_application" {
            // This original-run collector does not mix in recreated jobs.
            if let Some(batch) = batches.get_mut(&fields.key) {
                batch.application = Some(Application {
                    ready: fields.ready,
                    elapsed,
                    available: fields.entered.unwrap().duration_since(batch.created),
                    cpu,
                });
            }
        } else if let (Some(key), Some(player)) = (batch_key, player) {
            let car = batches
                .get_mut(&key)
                .unwrap()
                .cars
                .entry(player)
                .or_default();
            if name == "ai_plan" {
                car.started = fields.entered;
                car.finished = Some(now);
            }
            let phase = car.phases.entry(name).or_default();
            phase.calls += 1;
            phase.wall += elapsed;
            if let Some(cpu) = cpu {
                *phase.cpu.get_or_insert(Duration::ZERO) += cpu;
            }
        }
    }
}
fn subscriber(batches: Batches) -> impl tracing::Subscriber {
    tracing_subscriber::registry().with(batches.with_filter(filter_fn(|m| {
        m.target() == "nfm_sim::ai::search"
            && matches!(
                m.name(),
                "planning_batch"
                    | "planning_application"
                    | "ai_plan"
                    | "planning_lead"
                    | "planning_decision"
                    | "ground_steering"
                    | "clearance"
                    | "launch_query"
                    | "ground_route"
                    | "ground_qualification"
            )
    })))
}

#[test]
#[ignore = "three paced original-run planning batch inventories, with exact untraced state comparison"]
fn report_original_planning_batches() {
    for stage in [7, 17, 26] {
        let def = definition(
            stage,
            nfm_sim::ai::config::GroundModel::Planar,
            &CAR_NAMES[..7],
        );
        let expected = {
            let mut reference = Simulation::from_definition(&def);
            for _ in 0..=7200 {
                reference.step([Input::NEUTRAL]);
            }
            reference.snapshot()
        };
        let mut sim = Simulation::from_definition(&def);
        let batches = Batches::default();
        tracing::subscriber::with_default(subscriber(batches.clone()), || {
            sim.step([Input::NEUTRAL]); // separately reported bootstrap: no lead time
            let start = Instant::now();
            for tick in 0..7200 {
                sim.step([Input::NEUTRAL]);
                let deadline = start + Duration::from_secs_f64(f64::from(tick + 1) / 120.0);
                std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
            }
        });
        assert_eq!(
            sim.snapshot(),
            expected,
            "tracing/readiness must not change simulation"
        );
        println!("BATCH_RUN stage={stage} digest={:016x}", expected.digest());
        print_batches(stage, &batches.0.lock().unwrap());
    }
}
fn print_batches(stage: u8, batches: &BTreeMap<u64, Batch>) {
    let mut applied: Vec<_> = batches
        .values()
        .filter(|b| b.application.is_some() && b.apply > b.source)
        .collect();
    let not_ready = applied
        .iter()
        .filter(|b| !b.application.unwrap().ready)
        .count();
    println!(
        "BATCH_TOTAL stage={stage} applied={} not_ready={not_ready}",
        applied.len()
    );
    for (name, mut values) in [
        (
            "batch_application_wait",
            applied
                .iter()
                .map(|b| b.application.unwrap().elapsed)
                .collect::<Vec<_>>(),
        ),
        (
            "batch_completion_age",
            applied
                .iter()
                .filter_map(|b| b.finished.map(|f| f.duration_since(b.created)))
                .collect(),
        ),
        (
            "batch_queue_delay",
            applied
                .iter()
                .filter_map(|b| b.started.map(|s| s.duration_since(b.created)))
                .collect(),
        ),
    ] {
        report(
            stage,
            nfm_sim::ai::config::GroundModel::Planar,
            name,
            &mut values,
        );
    }
    applied.sort_by_key(|b| std::cmp::Reverse(b.application.unwrap().elapsed));
    let mut selected: Vec<_> = applied.iter().take(8).copied().collect();
    applied.sort_by_key(|b| std::cmp::Reverse(b.finished.map(|f| f.duration_since(b.created))));
    for batch in applied.into_iter().take(8) {
        if !selected
            .iter()
            .any(|b| b.source == batch.source && b.apply == batch.apply)
        {
            selected.push(batch);
        }
    }
    for batch in selected
        .into_iter()
        .chain(batches.values().filter(|b| b.apply == b.source))
    {
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        println!(
            "BATCH_TAIL stage={stage} source={} apply={} ready={} wait_ms={:.4} available_ms={:.4} cpu_ms={:?} complete_ms={:?} queue_ms={:?}",
            batch.source,
            batch.apply,
            batch.application.unwrap().ready,
            ms(batch.application.unwrap().elapsed),
            ms(batch.application.unwrap().available),
            batch.application.unwrap().cpu.map(ms),
            batch.finished.map(|f| ms(f.duration_since(batch.created))),
            batch.started.map(|s| ms(s.duration_since(batch.created)))
        );
        let last_car = batch.cars.values().filter_map(|c| c.finished).max();
        println!(
            "BATCH_RETURN stage={stage} source={} after_last_car_ms={:?}",
            batch.source,
            batch
                .finished
                .zip(last_car)
                .map(|(end, last)| ms(end.saturating_duration_since(last)))
        );
        for (player, car) in &batch.cars {
            println!(
                "BATCH_CAR_TIME stage={stage} source={} player={player} start_ms={:?} end_ms={:?}",
                batch.source,
                car.started.map(|t| ms(t.duration_since(batch.created))),
                car.finished.map(|t| ms(t.duration_since(batch.created)))
            );
            for (name, phase) in &car.phases {
                println!(
                    "BATCH_CAR stage={stage} source={} player={player} phase={name} calls={} wall_ms={:.4} cpu_ms={:?}",
                    batch.source,
                    phase.calls,
                    ms(phase.wall),
                    phase.cpu.map(ms)
                );
            }
        }
    }
}

#[test]
fn batch_attribution_preserves_sources_and_separates_work_from_application() {
    if crate::run_tracing_capture_in_child() {
        return;
    }
    let batches = Batches::default();
    tracing::subscriber::with_default(subscriber(batches.clone()), || {
        for key in [1_u64, 2] {
            let batch = tracing::trace_span!(target: "nfm_sim::ai::search", "planning_batch", source_tick=0_u64, apply_tick=6_u64, key, completed=tracing::field::Empty);
            batch.in_scope(|| {
                let car =
                    tracing::trace_span!(target: "nfm_sim::ai::search", "ai_plan", player=2_u64);
                let car_guard = car.enter();
                car.in_scope(|| {}); // inherited same-thread context is not new work
                let inherited = car.clone();
                let dispatch = tracing::dispatcher::get_default(Clone::clone);
                std::thread::spawn(move || {
                    tracing::dispatcher::with_default(&dispatch, || inherited.in_scope(|| {}));
                })
                .join()
                .unwrap();
                {
                    let _lead =
                        tracing::trace_span!(target: "nfm_sim::ai::search", "planning_lead")
                            .entered();
                }
                {
                    let _decision =
                        tracing::trace_span!(target: "nfm_sim::ai::search", "planning_decision")
                            .entered();
                }
                drop(car_guard);
                batch.record("completed", true);
            });
            drop(batch); // registry IDs may now be reused; source keys must survive
            let _apply = tracing::trace_span!(target: "nfm_sim::ai::search", "planning_application", key, ready=true).entered();
        }
        let canceled = tracing::trace_span!(target: "nfm_sim::ai::search", "planning_batch", source_tick=6_u64, apply_tick=12_u64, key=3_u64, completed=tracing::field::Empty);
        canceled.in_scope(|| {});
    });
    let batches = batches.0.lock().unwrap();
    assert_eq!(batches.len(), 3);
    for key in [1, 2] {
        let batch = &batches[&key];
        assert_eq!((batch.source, batch.apply), (0, 6));
        assert!(batch.application.unwrap().ready);
        let car = &batch.cars[&2];
        assert!(car.started.unwrap() <= car.finished.unwrap());
        assert!(car.finished.unwrap() <= batch.finished.unwrap());
        for phase in ["ai_plan", "planning_lead", "planning_decision"] {
            assert_eq!(car.phases[phase].calls, 1);
        }
    }
    assert!(batches[&3].finished.is_none());
    assert!(batches[&3].application.is_none());
}
