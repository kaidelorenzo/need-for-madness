//! Capture a complete pre-search snapshot, then trace its exact replay.
use super::*;
use std::{fs::File, sync::Mutex, time::Instant};
use tracing_subscriber::{filter::Targets, fmt::format::FmtSpan, prelude::*};

#[test]
#[ignore = "wall-clock profiling; timings are observations, never decision or test thresholds"]
fn report_worst_flight_search() {
    for hz in [21, 120] {
        let def = solo(17, hz, Profile::advanced_racer());
        let mut sim = Simulation::from_definition(&def);
        let mut worst = [None, None];
        let mut trajectory = std::collections::hash_map::DefaultHasher::new();
        for _ in 0..hz * 60 {
            let before = sim.snapshot();
            let started = Instant::now();
            sim.step([Input::NEUTRAL]);
            let elapsed = started.elapsed();
            let after = sim.snapshot();
            std::hash::Hasher::write_u64(&mut trajectory, after.digest());
            for (slot, eligible) in worst.iter_mut().zip([
                true,
                after.cars[1]
                    .ai
                    .as_ref()
                    .unwrap()
                    .planned_flight()
                    .is_none(),
            ]) {
                if eligible && slot.as_ref().is_none_or(|(time, _, _)| elapsed > *time) {
                    *slot = Some((elapsed, before.clone(), after.clone()));
                }
            }
        }
        for (kind, capture) in ["overall", "without_plan"].into_iter().zip(worst) {
            let (elapsed, before, expected) = capture.unwrap();
            let path = std::env::temp_dir().join(format!(
                "nfm-flight-search-{}-{hz}-{kind}.log",
                std::process::id()
            ));
            let subscriber = tracing_subscriber::registry().with(
                tracing_subscriber::fmt::layer()
                    .with_ansi(false)
                    .with_timer(tracing_subscriber::fmt::time::uptime())
                    .with_span_events(FmtSpan::CLOSE)
                    .with_writer(Mutex::new(File::create(&path).unwrap()))
                    .with_filter(
                        Targets::new().with_target("nfm_sim::ai::search", tracing::Level::TRACE),
                    ),
            );
            let frame = before.frame;
            let digest = before.digest();
            let mut replay = RollbackState::new(Simulation::from_definition(&def));
            load(&mut replay, before);
            tracing::subscriber::with_default(subscriber, || step(&mut replay));
            assert_eq!(
                replay.snapshot(),
                expected,
                "tracing must preserve the complete replay state"
            );
            println!(
                "SEARCH_COST kind={kind} hz={hz} stage=17 seed={} frame={frame} before={digest:016x} trajectory={:016x} step_ms={:.3} trace={}",
                def.seed(),
                std::hash::Hasher::finish(&trajectory),
                elapsed.as_secs_f64() * 1000.0,
                path.display()
            );
        }
    }
}
