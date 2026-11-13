//! Saved campaign configurations, running the actual AI and collision systems.
use nfm_content::{RaceOptions, campaign::Edition};
use nfm_sim::{input::Input, race::Simulation, roster::PlayerCount};

#[test]
#[ignore = "short first-contact trace for the saved Masheen opening failures"]
fn report_masheen_opening_contacts() {
    for (stage, seed) in [(21, 1), (22, 0)] {
        let options = Edition::Nfm2
            .race(
                Edition::Nfm2.index(stage).unwrap(),
                "2000tornados",
                &RaceOptions {
                    seed,
                    ..RaceOptions::default()
                },
            )
            .unwrap();
        for hz in [21, 120] {
            let definition = options
                .load(PlayerCount::new(1).unwrap())
                .unwrap()
                .as_ref()
                .clone()
                .with_tick_hz(hz)
                .unwrap();
            let mut sim = Simulation::from_definition(&definition);
            let mut previous = sim.snapshot();
            for (slot, car) in previous.cars.iter().enumerate() {
                println!(
                    "GRID stage={stage} seed={seed} hz={hz} slot={slot} car={} xyz={},{},{} yaw={} radius={} max_damage={}",
                    options.cars[slot],
                    car.body.x,
                    car.body.y,
                    car.body.z,
                    car.body.xz,
                    car.body.max_radius,
                    definition.cars()[slot].maximum_damage()
                );
            }
            for tick in 0..hz * 3 {
                sim.step([Input::from_bits(Input::UP).unwrap()]);
                let current = sim.snapshot();
                for (slot, (before, after)) in previous.cars.iter().zip(&current.cars).enumerate() {
                    let damage = after.physics.hitmag - before.physics.hitmag;
                    if damage < 1000 {
                        continue;
                    }
                    println!(
                        "OPENING_HIT stage={stage} seed={seed} hz={hz} tick={tick} slot={slot} damage={damage} total={} xyz={:.1},{:.1},{:.1} speed={:.1} wall={} collision={:?} goal={:?} controller={:?} repair={:?}",
                        after.physics.hitmag,
                        after.body.x,
                        after.body.y,
                        after.body.z,
                        after.physics.speed,
                        after.touching_wall(),
                        after.progress.last_collision,
                        before.ai.as_ref().and_then(nfm_sim::ai::AiState::goal),
                        before
                            .ai
                            .as_ref()
                            .and_then(nfm_sim::ai::AiState::controller),
                        before
                            .ai
                            .as_ref()
                            .and_then(nfm_sim::ai::AiState::repair_requested_at)
                    );
                }
                previous = current;
            }
        }
    }
}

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
                    let mut early_dead = [0; 2];
                    for tick in 0..hz * 10 {
                        simulation.step([Input::from_bits(Input::UP).unwrap()]);
                        let state = simulation.snapshot();
                        dead = state
                            .cars
                            .iter()
                            .filter(|car| car.progress.eliminated_at.is_some())
                            .count();
                        if tick + 1 == hz {
                            early_dead[0] = dead;
                        }
                        if tick + 1 == hz * 2 {
                            early_dead[1] = dead;
                        }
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
                        "OPENING stage={stage} seed={seed} hz={hz} fixes={fixes} dead={dead} early_dead_1s_2s={early_dead:?} first_wasted={first_wasted:?} damage={damage:?} cars={:?}",
                        options.cars
                    );
                }
            }
        }
    }
}
