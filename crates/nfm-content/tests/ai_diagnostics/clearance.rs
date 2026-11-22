//! Hardware-independent work attribution for live terrain proofs.
use super::*;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};
use tracing::{
    field::{Field, Visit},
    span::{Attributes, Id, Record},
};
use tracing_subscriber::{
    Layer, filter::filter_fn, layer::Context, prelude::*, registry::LookupSpan,
};

#[derive(Default)]
struct Fields {
    tick: u64,
    player: u64,
    steps: u64,
    check: String,
    reason: String,
    outcome: String,
    plan: String,
    candidates: u64,
    total: u64,
}
impl Visit for Fields {
    fn record_u64(&mut self, field: &Field, value: u64) {
        match field.name() {
            "tick" => self.tick = value,
            "player" => self.player = value,
            "steps" => self.steps = value,
            "candidates" => self.candidates = value,
            "total" => self.total = value,
            _ => {}
        }
    }
    fn record_str(&mut self, field: &Field, value: &str) {
        let slot = match field.name() {
            "check" => &mut self.check,
            "reason" => &mut self.reason,
            "outcome" => &mut self.outcome,
            _ => return,
        };
        value.clone_into(slot);
    }
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "plan" {
            self.plan = format!("{value:?}");
        }
    }
}
#[derive(Default, Clone)]
struct Counts {
    decisions: BTreeMap<(String, String), u64>,
    forecasts: BTreeMap<String, (u64, u64)>,
    ticks: BTreeMap<(u64, u64), (u64, u64)>,
    plans: BTreeMap<(u64, u64), Vec<String>>,
    wall_candidates: u64,
    wall_full_scan: u64,
    reused: Vec<(u64, u64)>,
    ground_status: BTreeMap<(u64, u64), String>,
    triggers: BTreeMap<String, (u64, u64)>,
}
#[derive(Clone, Default)]
struct Work(Arc<Mutex<Counts>>);
impl<S: tracing::Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Work {
    fn on_new_span(&self, attrs: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        if attrs.metadata().name() == "clearance" {
            let mut fields = Fields::default();
            attrs.record(&mut fields);
            ctx.span(id).unwrap().extensions_mut().insert(fields);
        }
    }
    fn on_record(&self, id: &Id, values: &Record<'_>, ctx: Context<'_, S>) {
        let span = ctx.span(id).unwrap();
        if let Some(fields) = span.extensions_mut().get_mut::<Fields>() {
            values.record(fields);
        }
    }
    fn on_close(&self, id: Id, ctx: Context<'_, S>) {
        let span = ctx.span(&id).unwrap();
        let fields = span.extensions();
        let Some(fields) = fields.get::<Fields>() else {
            return;
        };
        let mut counts = self.0.lock().unwrap();
        let trigger = counts
            .ground_status
            .get(&(fields.tick, fields.player))
            .cloned()
            .unwrap_or_else(|| "unattributed".into());
        let entry = counts.triggers.entry(trigger).or_default();
        entry.0 += 1;
        entry.1 += fields.steps;
        let entry = counts.forecasts.entry(fields.outcome.clone()).or_default();
        entry.0 += 1;
        entry.1 += fields.steps;
        let entry = counts
            .ticks
            .entry((fields.tick, fields.player))
            .or_default();
        entry.0 += 1;
        entry.1 += fields.steps;
        counts
            .plans
            .entry((fields.tick, fields.player))
            .or_default()
            .push(fields.plan.clone());
    }
    fn on_event(&self, event: &tracing::Event<'_>, _: Context<'_, S>) {
        let mut fields = Fields::default();
        event.record(&mut fields);
        if fields.check == "wall_query" {
            let mut counts = self.0.lock().unwrap();
            counts.wall_candidates += fields.candidates;
            counts.wall_full_scan += fields.total;
        }
        if fields.check == "ground_control" {
            self.0
                .lock()
                .unwrap()
                .ground_status
                .insert((fields.tick, fields.player), fields.reason.clone());
        }
        if fields.check == "ground_control" && fields.reason == "reused" {
            self.0
                .lock()
                .unwrap()
                .reused
                .push((fields.tick, fields.player));
        }
        if !fields.check.is_empty() {
            *self
                .0
                .lock()
                .unwrap()
                .decisions
                .entry((fields.check, fields.reason))
                .or_default() += 1;
        }
    }
}

#[test]
#[ignore = "attribute repeated contact forecasts without wall-clock thresholds"]
fn report_clearance_work() {
    for stage in [7, 17, 26] {
        let def = super::performance::definition(
            stage,
            nfm_sim::ai::config::GroundModel::Planar,
            &[CAR_NAMES[0]; 7],
        );
        let work = Work::default();
        let subscriber = tracing_subscriber::registry().with(
            work.clone()
                .with_filter(filter_fn(|m| m.target() == "nfm_sim::ai::search")),
        );
        let mut sim = Simulation::from_definition(&def);
        tracing::subscriber::with_default(subscriber, || {
            for _ in 0..120 * 60 {
                sim.step([Input::NEUTRAL]);
            }
        });
        let counts = work.0.lock().unwrap().clone();
        println!(
            "WALL_WORK stage={stage} candidates={} full_scan={}",
            counts.wall_candidates, counts.wall_full_scan
        );
        println!(
            "CLEARANCE_WORK stage={stage} digest={} forecasts={:?} decisions={:?}",
            sim.snapshot().digest(),
            counts.forecasts,
            counts.decisions
        );
        println!(
            "CLEARANCE_TRIGGERS stage={stage} work={:?}",
            counts.triggers
        );
        let mut worst: Vec<_> = counts.ticks.iter().collect();
        worst.sort_by_key(|&(_, &(_, steps))| std::cmp::Reverse(steps));
        for (&(tick, player), &(calls, steps)) in worst.into_iter().take(6) {
            println!(
                "CLEARANCE_TICK stage={stage} tick={tick} player={player} calls={calls} steps={steps} plans={:?}",
                counts.plans[&(tick, player)]
            );
        }
    }
}

#[test]
fn checked_ground_commands_do_not_repeat_contact_forecasts() {
    if crate::run_tracing_capture_in_child() {
        return;
    }
    let def = super::performance::definition(
        7,
        nfm_sim::ai::config::GroundModel::Planar,
        &[CAR_NAMES[0]; 7],
    )
    .with_ai_planning_interval(Some(1))
    .unwrap();
    let mut sim = Simulation::from_definition(&def);
    let work = Work::default();
    let subscriber = tracing_subscriber::registry().with(
        work.clone()
            .with_filter(filter_fn(|m| m.target() == "nfm_sim::ai::search")),
    );
    tracing::subscriber::with_default(subscriber, || {
        for _ in 0..120 * 8 {
            sim.step([Input::NEUTRAL]);
        }
    });
    let counts = work.0.lock().unwrap().clone();
    assert!(
        !counts.ticks.is_empty(),
        "exercise actual contact qualification: forecasts={:?} reused={} decisions={:?}",
        counts.forecasts,
        counts.reused.len(),
        counts.decisions
    );
    assert!(
        !counts.reused.is_empty(),
        "exercise actual checked-command reuse"
    );
    for key in &counts.reused {
        assert!(
            !counts.ticks.contains_key(key),
            "checked command repeated a forecast at {key:?}"
        );
    }
    for (&key, &(calls, steps)) in &counts.ticks {
        assert!(
            calls <= 3,
            "at most the original approach, a detour, and one changed-input recheck at {key:?}"
        );
        assert!(
            steps <= calls * 120,
            "each proof uses the configured one-second horizon"
        );
    }
    let mut replay = Simulation::from_definition(&def);
    for _ in 0..120 * 8 {
        replay.step([Input::NEUTRAL]);
    }
    assert_eq!(
        sim.snapshot(),
        replay.snapshot(),
        "recording work must not affect inputs, motion or random state"
    );
}

#[test]
fn ordinary_flat_ground_steering_needs_no_contact_forecasts() {
    use nfm_sim::{car::CarDefinition, race::Track};
    if crate::run_tracing_capture_in_child() {
        return;
    }
    let track = Track {
        trackers: vec![],
        grid: vec![
            nfm_sim::stage::GridPosition {
                x: 100_000,
                z: 0,
                yaw: 0,
            },
            nfm_sim::stage::GridPosition { x: 0, z: 0, yaw: 0 },
        ],
        ..Default::default()
    };
    let mut profile = Profile::advanced_racer();
    profile
        .goals
        .retain(|g| matches!(g, nfm_sim::ai::config::Goal::Race(_)));
    let def = RaceDefinition::new(track, vec![CarDefinition::tornado(); 2], 0)
        .unwrap()
        .with_bots(1)
        .unwrap()
        .with_ai_profiles(&[profile])
        .unwrap()
        .with_tick_hz(120)
        .unwrap();
    let mut sim = Simulation::from_definition(&def);
    let initial = sim.snapshot().cars[1].body.z;
    let work = Work::default();
    let subscriber = tracing_subscriber::registry().with(
        work.clone()
            .with_filter(filter_fn(|m| m.target() == "nfm_sim::ai::search")),
    );
    tracing::subscriber::with_default(subscriber, || {
        for _ in 0..120 * 3 {
            sim.step([Input::NEUTRAL]);
        }
    });
    assert!(
        (sim.snapshot().cars[1].body.z - initial).abs() > 1000.0,
        "the car must actually drive"
    );
    assert!(
        work.0.lock().unwrap().forecasts.is_empty(),
        "flat, unobstructed steering must not run contact proofs"
    );
}
