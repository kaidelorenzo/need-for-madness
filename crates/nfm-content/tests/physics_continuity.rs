//! Drive the real game schedule and inspect every tick, rather than compare endpoints.
#[path = "support/motion.rs"]
mod motion;
use motion::MotionTrace;
use nfm_content::RaceOptions;
use nfm_sim::{input::Input, legacy_physics::PhysicsMode, race::Simulation, roster::PlayerCount};

#[test]
fn authored_tracks_have_no_abrupt_motion_under_throttle() {
    let mut failures = Vec::new();
    for stage in [1, 2, 26] {
        for hz in [20, 21, 60, 120, 240] {
            for model in ["2000tornados", "nimi"] {
                for physics in [PhysicsMode::Legacy, PhysicsMode::Revised] {
                    let definition = RaceOptions {
                        stage: stage.to_string(),
                        cars: vec![model.into()],
                        tick_hz: hz,
                        physics,
                        seed: 0,
                        ..Default::default()
                    }
                    .load(PlayerCount::new(1).unwrap())
                    .unwrap();
                    let mut simulation = Simulation::from_definition(&definition);
                    let mut trace = MotionTrace::new(hz);
                    let throttle = Input::from_bits(Input::UP).unwrap();
                    let snapshot = simulation.snapshot();
                    trace
                        .observe(&snapshot, &snapshot.cars[0], throttle)
                        .unwrap();
                    for _ in 0..hz * 15 {
                        simulation.step([throttle]);
                        let snapshot = simulation.snapshot();
                        if let Err(problem) = trace.observe(&snapshot, &snapshot.cars[0], throttle)
                        {
                            failures.push(format!(
                                "stage {stage}, car {model}, seed=0, {physics:?}: {problem}"
                            ));
                            break;
                        }
                    }
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "motion discontinuities:\n{}",
        failures.join("\n")
    );
}
