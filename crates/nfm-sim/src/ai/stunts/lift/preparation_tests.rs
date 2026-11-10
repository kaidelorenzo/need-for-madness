//! Reused prefixes must preserve motion, rules, RNG and controller clocks exactly.
use super::*;
use crate::{
    ai::perception::TrackIndex,
    car::CarDefinition,
    definition::RaceDefinition,
    race::{Axis, Checkpoint, PlayerId, Simulation, Track},
};

#[test]
fn reused_and_failed_preparations_match_independent_rollouts() {
    let (mut ready, mut rejected, mut successful, mut saved_steps) = (0, 0, 0, 0_u32);
    for hz in [21, 120] {
        for gate_z in [1000, 20000] {
            with_case(hz, gate_z, |ctx, config, memory| {
                for preparation in preparations(config.max_maneuver_ms, hz) {
                    let duration = preparation.map_or(0, |p| p.ticks);
                    let mut shared = PreparationCache::Fresh;
                    for maneuver in config.maneuvers.iter().copied() {
                        if matches!(shared, PreparationCache::Ready(_)) {
                            saved_steps += duration;
                        }
                        let mut independent = PreparationCache::Fresh;
                        let expected = trial(
                            &ctx,
                            &config,
                            &memory,
                            maneuver,
                            preparation,
                            &mut independent,
                            |_| true,
                        );
                        let actual = trial(
                            &ctx,
                            &config,
                            &memory,
                            maneuver,
                            preparation,
                            &mut shared,
                            |_| true,
                        );
                        assert_eq!(
                            actual, expected,
                            "{hz} Hz preparation ticks={duration} maneuver={maneuver:?}"
                        );
                        successful += usize::from(actual.is_some());
                        if actual.is_some() {
                            assert!(
                                trial(
                                    &ctx,
                                    &config,
                                    &memory,
                                    maneuver,
                                    preparation,
                                    &mut shared,
                                    |_| false
                                )
                                .is_none()
                            );
                            assert!(
                                matches!(shared, PreparationCache::Ready(_)),
                                "ranking rejection is not a preparation failure"
                            );
                        }
                        match (&shared, &independent) {
                            (PreparationCache::Ready(a), PreparationCache::Ready(b)) => {
                                ready += 1;
                                same_prelude(&ctx, a, b, duration);
                            }
                            (PreparationCache::Rejected, PreparationCache::Rejected) => {
                                rejected += 1;
                            }
                            _ => panic!("cache states disagree"),
                        }
                    }
                }
            });
        }
    }
    println!(
        "PREPARATION_WORK reused_physics_steps={saved_steps} ready_comparisons={ready} rejected_comparisons={rejected} successful_rollouts={successful}"
    );
    assert!(saved_steps > 0);
    assert!(
        ready > 0 && rejected > 0 && successful > 0,
        "compare real successes and preparation failures"
    );
}

fn trial<'ctx>(
    ctx: &'ctx Context<'_>,
    config: &Stunts,
    memory: &StuntMemory,
    maneuver: Maneuver,
    preparation: Option<Preparation>,
    prefix: &mut PreparationCache<'ctx, 'ctx>,
    accept: impl Fn(Outcome) -> bool,
) -> Option<(Outcome, Option<super::super::super::execution::Execution>)> {
    rollout(
        ctx,
        config,
        None,
        None,
        memory,
        ctx.forecast().unwrap(),
        maneuver,
        preparation.map(|p| p.control),
        preparation.map_or(0, |p| p.ticks),
        ticks(5400, ctx.hz),
        Some(&ctx.track.checkpoints[0]),
        None,
        prefix,
        accept,
    )
}

fn same_prelude(ctx: &Context<'_>, a: &Prelude<'_, '_>, b: &Prelude<'_, '_>, duration: u32) {
    assert_eq!(a.forecast.body(), b.forecast.body());
    assert_eq!(a.forecast.dynamics(), b.forecast.dynamics());
    assert_eq!(a.forecast.integration(), b.forecast.integration());
    assert_eq!(a.forecast.source().random, b.forecast.source().random);
    assert_eq!(a.controller, b.controller);
    assert_eq!(a.progress, b.progress);
    assert_eq!(a.commands, b.commands);
    assert_eq!(a.commands.len(), usize::try_from(duration).unwrap());
    let mut gate_a = a.gate.clone().unwrap();
    let mut gate_b = b.gate.clone().unwrap();
    let mut following = a.forecast.clone();
    for _ in 0..ticks(5400, ctx.hz) {
        following.step(Input::NEUTRAL);
        assert_eq!(
            gate_a.misses(ctx, &following),
            gate_b.misses(ctx, &following)
        );
    }
}

fn with_case(hz: u32, gate_z: i32, compare: impl FnOnce(Context<'_>, Stunts, StuntMemory)) {
    let def = RaceDefinition::new(
        Track {
            trackers: vec![],
            checkpoints: vec![
                Checkpoint {
                    x: 0,
                    y: 250,
                    z: gate_z,
                    axis: Axis::Z,
                },
                Checkpoint {
                    x: 0,
                    y: 250,
                    z: -20000,
                    axis: Axis::Z,
                },
            ],
            ..Default::default()
        },
        vec![CarDefinition::tornado()],
        7,
    )
    .unwrap()
    .with_tick_hz(hz)
    .unwrap();
    let mut sim = Simulation::from_definition(&def);
    sim.step([Input::NEUTRAL]);
    let mut state = sim.snapshot();
    let car = &mut state.cars[0];
    car.body.y = -1800.0;
    car.physics.power = 20.0;
    car.physics.speed = 120.0;
    car.physics.scz.fill(120.0);
    car.physics.mtouch = false;
    car.physics.wtouch = false;
    car.physics.gtouch = false;
    sim.restore(&state);
    let forecast = sim.forecast(PlayerId(0)).unwrap();
    let index = TrackIndex::new(def.track());
    let mut observation = sim.ai_observations()[0].with_motion(&forecast);
    observation.route = index.view(def.track()).project(
        observation.position,
        observation.pose.yaw,
        &state.cars[0].progress,
    );
    let ctx = Context {
        planning_lead: 0,
        prediction: Some(forecast.source()),
        me: &observation,
        cars: std::slice::from_ref(&observation),
        progress: &state.cars[0].progress,
        race: &state.race,
        track: def.track(),
        index: &index,
        hz,
    };
    let config = crate::ai::config::Profile::advanced_racer()
        .controllers
        .into_iter()
        .find_map(|controller| {
            if let crate::ai::config::Controller::Stunts(config) = controller {
                Some(config)
            } else {
                None
            }
        })
        .unwrap();
    let memory = StuntMemory {
        remaining: 17,
        route_search_in: 13,
        flight: FlightState::Searching {
            remaining: ticks(350, hz),
        },
        ..Default::default()
    };
    compare(ctx, config, memory);
}
