//! Saved campaign configurations, running the actual AI and collision systems.
use nfm_content::{RaceOptions, campaign::Edition};
use nfm_sim::{input::Input, race::Simulation, roster::PlayerCount};

#[test]
#[ignore = "descriptive Masheen campaign opening-pack investigation"]
fn report_masheen_campaign_opening_pack() {
    for stage in [21, 22] {
        for seed in [0, 1, 2] {
            let options = RaceOptions {
                seed,
                ..RaceOptions::default()
            };
            let options = Edition::Nfm2
                .race(
                    Edition::Nfm2.index(stage).unwrap(),
                    "2000tornados",
                    &options,
                )
                .unwrap();
            for hz in [21, 120] {
                for fixes in [false, true] {
                    let definition = options
                        .load(PlayerCount::new(1).unwrap())
                        .unwrap()
                        .as_ref()
                        .clone()
                        .with_tick_hz(hz)
                        .unwrap()
                        .with_java_bug_fixes(fixes);
                    let mut simulation = Simulation::from_definition(&definition);
                    let mut first_wasted = None;
                    let mut dead = 0;
                    for tick in 0..hz * 10 {
                        simulation.step([Input::from_bits(Input::UP).unwrap()]);
                        let state = simulation.snapshot();
                        dead = state
                            .cars
                            .iter()
                            .filter(|car| car.progress.eliminated_at.is_some())
                            .count();
                        if dead > 0 {
                            first_wasted.get_or_insert(f64::from(tick + 1) / f64::from(hz));
                        }
                    }
                    let state = simulation.snapshot();
                    let damage = state
                        .cars
                        .iter()
                        .map(|car| car.physics.hitmag)
                        .collect::<Vec<_>>();
                    println!(
                        "OPENING stage={stage} seed={seed} hz={hz} fixes={fixes} dead={dead} first_wasted={first_wasted:?} damage={damage:?} cars={:?}",
                        options.cars
                    );
                }
            }
        }
    }
}
