//! Exercise the scheduled surface response through actual production simulation ticks.
#[path = "../../nfm-sim/tests/support/motion.rs"]
mod motion;
use nfm_content::Catalog;
use nfm_sim::{
    definition::RaceDefinition,
    input::Input,
    legacy_physics::Tracker,
    race::{Simulation, Track},
};

#[test]
fn scheduled_rough_surfaces_keep_motion_continuous_across_rates() {
    let car = Catalog::embedded().car("2000tornados").unwrap();
    for surface in [3, 4] {
        for hz in [20, 21, 60, 120, 240] {
            for seed in 0..3 {
                let mut track = Track {
                    trackers: vec![Tracker {
                        source_object: None,
                        x: 0,
                        y: 250,
                        z: 0,
                        radx: 100_000,
                        rady: 0,
                        radz: 100_000,
                        xy: 0,
                        zy: 0,
                        skid: surface,
                        damage: 1,
                        notwall: false,
                    }],
                    ..Track::default()
                };
                for checkpoint in &mut track.checkpoints {
                    checkpoint.z += 1_000_000;
                }
                let definition = RaceDefinition::new(track, vec![car.clone()], seed)
                    .unwrap()
                    .with_tick_hz(hz)
                    .unwrap()
                    .with_scheduled_roughness(true);
                let mut sim = Simulation::from_definition(&definition);
                let mut observer = motion::MotionTrace::new(hz);
                let throttle = Input::from_bits(Input::UP).unwrap();
                for _ in 0..hz * 4 {
                    sim.step([throttle]);
                    let state = sim.snapshot();
                    observer
                        .observe(&state, &state.cars[0], throttle)
                        .unwrap_or_else(|error| {
                            panic!(
                                "scheduled roughness surface={surface} hz={hz} seed={seed}: {error}"
                            )
                        });
                }
            }
        }
    }
}
