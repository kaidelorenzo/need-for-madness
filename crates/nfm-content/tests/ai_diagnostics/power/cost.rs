//! Capture a complete pre-search snapshot, then trace its exact replay.
use super::*;
use std::{fs::File, path::Path, sync::Mutex, time::Instant};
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
            let frame = before.frame;
            let digest = before.digest();
            trace_replay(&def, before, &expected, &path);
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

fn trace_replay(def: &RaceDefinition, before: Snapshot, expected: &Snapshot, path: &Path) {
    let subscriber = tracing_subscriber::registry().with(
        tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_timer(tracing_subscriber::fmt::time::uptime())
            .with_span_events(FmtSpan::CLOSE)
            .with_writer(Mutex::new(File::create(path).unwrap()))
            .with_filter(Targets::new().with_target("nfm_sim::ai::search", tracing::Level::TRACE)),
    );
    let mut replay = RollbackState::new(Simulation::from_definition(def));
    load(&mut replay, before);
    tracing::subscriber::with_default(subscriber, || step(&mut replay));
    assert_eq!(
        &replay.snapshot(),
        expected,
        "tracing must preserve the complete replay state"
    );
}

#[test]
fn whole_search_checks_do_not_stack_and_route_validation_does_not_nest_physics() {
    use std::io::Read;
    let def = solo(17, 120, Profile::advanced_racer());
    let mut sim = Simulation::from_definition(&def);
    let log = tempfile::NamedTempFile::new().unwrap();
    let subscriber = tracing_subscriber::registry().with(
        tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .without_time()
            .with_writer(Mutex::new(File::create(log.path()).unwrap()))
            .with_filter(Targets::new().with_target("nfm_sim::ai::checks", tracing::Level::TRACE)),
    );
    let dispatch = tracing::Dispatch::new(subscriber);
    let mut reader = File::open(log.path()).unwrap();
    let mut checked_routes = 0;
    let mut maneuver_checks = 0;
    for _ in 0..120 * 60 {
        let before = sim.snapshot();
        tracing::dispatcher::with_default(&dispatch, || sim.step([Input::NEUTRAL]));
        let mut events = String::new();
        reader.read_to_string(&mut events).unwrap();
        let maneuver = events.contains("kind=\"maneuver\"");
        let navigation = events.contains("kind=\"navigation\"");
        assert!(
            !(maneuver && navigation),
            "maneuver admission and navigation searches stacked at frame {}: {events}",
            before.frame
        );
        maneuver_checks += usize::from(maneuver);
        // Discover actual admissions instead of pinning frames whose cadence
        // legitimately changes when planning is rescheduled.
        if navigation && checked_routes < 3 {
            let file = tempfile::NamedTempFile::new().unwrap();
            trace_replay(&def, before, &sim.snapshot(), file.path());
            let trace = std::fs::read_to_string(file.path()).unwrap();
            assert!(trace.contains("kind=\"navigation\""));
            assert!(trace.contains("route_follow"));
            assert!(
                !trace
                    .lines()
                    .any(|line| line.contains("flight_search") && line.contains(":clearance"))
            );
            if trace.contains("reason=\"baseline_horizon\"") {
                assert!(
                    trace.contains("route_follow{steps=648}"),
                    "keep the full route horizon"
                );
            }
            checked_routes += 1;
        }
    }
    assert!(maneuver_checks > 0, "must exercise maneuver admission");
}

#[test]
fn an_unfinished_airborne_route_retains_full_validation_without_nested_physics() {
    // The gate is beyond the forecast horizon, independently of landing bookkeeping.
    use nfm_sim::{
        ai::config::Goal,
        car::CarDefinition,
        race::{Axis, Checkpoint, Track},
    };
    let mut profile = Profile::advanced_racer();
    profile.goals.retain(|goal| matches!(goal, Goal::Race(_)));
    let def = RaceDefinition::new(
        Track {
            trackers: vec![],
            route: vec![],
            checkpoints: vec![
                Checkpoint {
                    x: 0,
                    y: 250,
                    z: 100_000,
                    axis: Axis::Z,
                },
                Checkpoint {
                    x: 0,
                    y: 250,
                    z: 200_000,
                    axis: Axis::Z,
                },
            ],
            ..Default::default()
        },
        vec![CarDefinition::tornado(); 2],
        0,
    )
    .unwrap()
    .with_bots(1)
    .unwrap()
    .with_ai_profiles(&[profile])
    .unwrap()
    .with_tick_hz(120)
    .unwrap();
    let sim = Simulation::from_definition(&def);
    let mut before = sim.snapshot();
    before.cars[0].body.x = 1_000_000.0;
    let car = &mut before.cars[1];
    car.body.x = 0.0;
    car.body.z = 0.0;
    car.body.y = -1000.0;
    car.body.xz = 0.0;
    car.body.xy = 0.0;
    car.body.zy = 0.0;
    car.physics.pxy = 0.0;
    car.physics.pzy = 0.0;
    car.physics.speed = 100.0;
    car.physics.power = 98.0;
    car.physics.xtpower = 210;
    car.physics.scx.fill(0.0);
    car.physics.scz.fill(100.0);
    car.physics.scy.fill(-30.0);
    car.physics.mtouch = false;
    car.physics.wtouch = false;
    car.physics.gtouch = false;
    let mut sim = RollbackState::new(sim);
    load(&mut sim, before.clone());
    step(&mut sim);
    let file = tempfile::NamedTempFile::new().unwrap();
    trace_replay(&def, before, &sim.snapshot(), file.path());
    let trace = std::fs::read_to_string(file.path()).unwrap();
    assert!(
        trace.contains("kind=\"navigation\""),
        "last span: {:?}",
        trace.lines().last()
    );
    assert!(
        trace.contains("reason=\"baseline_horizon\""),
        "last span: {:?}",
        trace.lines().last()
    );
    assert!(
        trace.contains("route_follow{steps=648}"),
        "keep the full route horizon"
    );
    assert!(
        !trace
            .lines()
            .any(|line| line.contains("flight_search") && line.contains(":clearance"))
    );
}

fn expensive_scene() -> (RaceDefinition, Snapshot) {
    let def = solo(17, 120, Profile::advanced_racer());
    let mut state = Simulation::from_definition(&def).snapshot();
    let sample: vehicle_sample::VehicleSample = toml::from_str(include_str!(
        "../../fixtures/tornado-stage17-expensive-120.toml"
    ))
    .unwrap();
    sample.apply(&mut state, 1);
    state.cars[1].progress.next_checkpoint = 2;
    // Isolate forecast execution from the inactive human's ground RNG draws.
    state.cars[0].body.y = -1_000_000.0;
    state.cars[0].physics.mtouch = false;
    state.cars[0].physics.wtouch = false;
    state.cars[0].physics.gtouch = false;
    (def, state)
}

#[test]
#[ignore = "same physical takeoff with fresh AI/RNG; trace work, not a timing threshold"]
fn report_expensive_stunt_scene() {
    let (def, before) = expensive_scene();
    let mut sim = RollbackState::new(Simulation::from_definition(&def));
    load(&mut sim, before.clone());
    let now = Instant::now();
    step(&mut sim);
    let milliseconds = now.elapsed().as_secs_f64() * 1000.0;
    let path = std::env::temp_dir().join(format!("nfm-stunt-scene-{}.log", std::process::id()));
    trace_replay(&def, before, &sim.snapshot(), &path);
    println!(
        "STUNT_SCENE step_ms={milliseconds:.3} checked={} trace={}",
        sim.snapshot().cars[1]
            .ai
            .as_ref()
            .unwrap()
            .planned_flight()
            .is_some(),
        path.display()
    );
    for tick in 1..=120 * 8 {
        step(&mut sim);
        let state = sim.snapshot();
        let car = &state.cars[1];
        if car.physics.mtouch && car.physics.trcnt == 10 {
            println!(
                "STUNT_SCENE_LANDING tick={tick} power={} reserve={} damage={} gate={}",
                car.physics.power,
                car.physics.xtpower,
                car.physics.hitmag,
                car.progress.next_checkpoint
            );
            break;
        }
    }
}

#[test]
fn protected_navigation_stops_after_its_first_safe_maneuver_and_replays() {
    let (def, before) = expensive_scene();
    let damage = before.cars[1].physics.hitmag;
    let mut sim = RollbackState::new(Simulation::from_definition(&def));
    load(&mut sim, before.clone());
    step(&mut sim);
    let file = tempfile::NamedTempFile::new().unwrap();
    trace_replay(&def, before.clone(), &sim.snapshot(), file.path());
    let trace = std::fs::read_to_string(file.path()).unwrap();
    assert!(trace.contains("purpose=\"navigation\""));
    assert_eq!(
        trace.matches(":maneuver{steps=").count(),
        1,
        "one safe steering maneuver must not trigger unrelated scoring trials"
    );
    let commands = sim.snapshot().cars[1]
        .ai
        .as_ref()
        .unwrap()
        .planned_flight()
        .expect("the selected maneuver must have checked commands")
        .inputs()
        .len();
    let mut replay = SyncTest::new(Simulation::from_definition(&def)).unwrap();
    load(&mut replay.state, before);
    replay.step([Input::NEUTRAL]).unwrap();
    assert_eq!(sim.snapshot(), replay.snapshot());
    for _ in 0..commands {
        step(&mut sim);
        replay.step([Input::NEUTRAL]).unwrap();
        assert_eq!(sim.snapshot(), replay.snapshot());
    }
    let state = sim.snapshot();
    let car = &state.cars[1];
    assert!(car.physics.mtouch && car.physics.trcnt == 10 && !car.physics.capsized);
    assert_eq!(car.physics.power, 98.0);
    assert!(car.physics.xtpower > 0);
    assert_eq!(car.physics.hitmag, damage);
}
