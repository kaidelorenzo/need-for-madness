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
            let (median, maximum) = measure_replay(&def, &before, &expected);
            trace_replay(&def, before, &expected, &path);
            println!(
                "SEARCH_COST kind={kind} hz={hz} stage=17 seed={} frame={frame} before={digest:016x} trajectory={:016x} step_ms={:.3} replay_median_ms={median:.3} replay_max_ms={maximum:.3} trace={}",
                def.seed(),
                std::hash::Hasher::finish(&trajectory),
                elapsed.as_secs_f64() * 1000.0,
                path.display()
            );
        }
    }
}

#[test]
#[ignore = "fixed v42 goal-query states; wall-clock measurements, not performance assertions"]
fn report_known_goal_queries() {
    for (hz, frames) in [(21, [1010, 1212]), (120, [1758, 7183])] {
        let def = solo(17, hz, Profile::advanced_racer());
        let mut sim = Simulation::from_definition(&def);
        for frame in frames {
            while sim.frame() < frame {
                sim.step([Input::NEUTRAL]);
            }
            let before = sim.snapshot();
            sim.step([Input::NEUTRAL]);
            let expected = sim.snapshot();
            let (median, maximum) = measure_replay(&def, &before, &expected);
            let path = std::env::temp_dir().join(format!(
                "nfm-goal-query-{}-{hz}-{frame}.log",
                std::process::id()
            ));
            let digest = before.digest();
            trace_replay(&def, before, &expected, &path);
            println!(
                "GOAL_QUERY hz={hz} frame={frame} before={digest:016x} median_ms={median:.4} max_ms={maximum:.4} trace={}",
                path.display()
            );
        }
    }
}

fn measure_replay(def: &RaceDefinition, before: &Snapshot, expected: &Snapshot) -> (f64, f64) {
    let mut replay = RollbackState::new(Simulation::from_definition(def));
    let mut times = Vec::new();
    for _ in 0..5 {
        load(&mut replay, before.clone());
        let now = Instant::now();
        step(&mut replay);
        times.push(now.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(&replay.snapshot(), expected);
    }
    times.sort_by(f64::total_cmp);
    (times[2], times[4])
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
    if crate::run_tracing_capture_in_child() {
        return;
    }
    let def = solo(17, 120, oracle_profile())
        .with_ai_planning_interval(Some(1))
        .unwrap();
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
    let mut profile = oracle_profile();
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
    captured_scene(oracle_profile(), false)
}

fn captured_scene(profile: Profile, resource: bool) -> (RaceDefinition, Snapshot) {
    let def = solo(17, 120, profile);
    let mut state = Simulation::from_definition(&def).snapshot();
    let source = if resource {
        include_str!("../../fixtures/tornado-stage17-resource-120.toml")
    } else {
        include_str!("../../fixtures/tornado-stage17-expensive-120.toml")
    };
    let sample: vehicle_sample::VehicleSample = toml::from_str(source).unwrap();
    sample.apply(&mut state, 1);
    state.cars[1].progress.next_checkpoint = if resource { 0 } else { 2 };
    state.cars[1].progress.completed_laps = u8::from(resource);
    // Keep the inactive human out of contacts and shared ground RNG draws.
    state.cars[0].body.y = -1_000_000.0;
    state.cars[0].physics.mtouch = false;
    state.cars[0].physics.wtouch = false;
    state.cars[0].physics.gtouch = false;
    (def, state)
}

#[test]
fn default_flight_decisions_replay_without_full_vehicle_searches() {
    for resource in [false, true] {
        let profile = Profile::advanced_racer();
        let damage_percent = profile
            .controllers
            .iter()
            .find_map(|c| {
                if let Controller::Stunts(settings) = c {
                    Some(settings.max_landing_damage_percent)
                } else {
                    None
                }
            })
            .unwrap();
        let (def, before) = captured_scene(profile, resource);
        let mut sim = RollbackState::new(Simulation::from_definition(&def));
        load(&mut sim, before.clone());
        step(&mut sim);
        let file = tempfile::NamedTempFile::new().unwrap();
        trace_replay(&def, before.clone(), &sim.snapshot(), file.path());
        let trace = std::fs::read_to_string(file.path()).unwrap();
        assert!(!trace.contains("flight_search") && !trace.contains("route_follow"));
        assert!(
            sim.snapshot().cars[1]
                .ai
                .as_ref()
                .unwrap()
                .planned_flight()
                .is_none()
        );
        let initial_power = before.cars[1].physics.power;
        let initial_damage = before.cars[1].physics.hitmag;
        let mut replay = SyncTest::new(Simulation::from_definition(&def)).unwrap();
        load(&mut replay.state, before);
        replay.step([Input::NEUTRAL]).unwrap();
        assert_eq!(sim.snapshot(), replay.snapshot());
        let mut awarded = false;
        for _ in 0..120 * 8 {
            step(&mut sim);
            replay.step([Input::NEUTRAL]).unwrap();
            let state = sim.snapshot();
            assert_eq!(state, replay.snapshot());
            let car = &state.cars[1];
            if car.physics.mtouch && car.physics.trcnt == 10 {
                assert!(!car.physics.capsized);
                // Qualify the profile's explicit landing-damage budget rather
                // than require the old controller's incidental zero-hit pose.
                let budget = def.cars()[1].maximum_damage() * i32::from(damage_percent) / 100;
                assert!(
                    car.physics.hitmag <= initial_damage + budget,
                    "landing damage exceeds the configured {damage_percent}% budget"
                );
                if resource {
                    assert!(car.physics.power > initial_power);
                } else {
                    assert!(car.physics.power >= 98.0 && car.physics.xtpower > 0);
                }
                awarded = true;
                break;
            }
        }
        assert!(awarded, "must actually land and bank the stunt");
    }
}

#[test]
#[ignore = "same physical states, fresh AI; wall-clock observations are not assertions"]
fn report_heuristic_decision_cost() {
    for resource in [false, true] {
        for oracle in [false, true] {
            let profile = if oracle {
                oracle_profile()
            } else {
                Profile::advanced_racer()
            };
            let (def, before) = captured_scene(profile, resource);
            let mut sim = RollbackState::new(Simulation::from_definition(&def));
            let mut times = Vec::new();
            for _ in 0..5 {
                load(&mut sim, before.clone());
                let now = Instant::now();
                step(&mut sim);
                times.push(now.elapsed().as_secs_f64() * 1000.0);
            }
            times.sort_by(f64::total_cmp);
            let mut award = None;
            for tick in 1..=120 * 8 {
                step(&mut sim);
                let state = sim.snapshot();
                let car = &state.cars[1];
                if car.physics.mtouch && car.physics.trcnt == 10 {
                    award = Some((
                        tick,
                        car.physics.power,
                        car.physics.xtpower,
                        car.physics.hitmag - before.cars[1].physics.hitmag,
                        car.physics.capsized,
                        car.progress.next_checkpoint,
                    ));
                    break;
                }
            }
            println!(
                "DECISION_COST resource={resource} oracle={oracle} median_ms={:.4} max_ms={:.4} landing={award:?}",
                times[2], times[4]
            );
        }
    }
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
