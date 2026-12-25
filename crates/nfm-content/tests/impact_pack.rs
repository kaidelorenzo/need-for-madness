//! Matched opening and early race observations with real AI, repair and elimination.
use nfm_content::{RaceOptions, campaign::Edition};
use nfm_sim::{input::Input, race::Simulation, roster::PlayerCount};

fn run(stage: usize, seed: u64, player: &str, hz: u32, duration: u32) {
    let race = if matches!(stage, 21 | 22) {
        Edition::Nfm2
            .race(
                Edition::Nfm2.index(stage).unwrap(),
                player,
                &RaceOptions {
                    seed,
                    ..RaceOptions::default()
                },
            )
            .unwrap()
    } else {
        let mut cars = vec![
            "drmonster",
            "2000tornados",
            "audir8",
            "radicalone",
            "masheen",
            "king",
            "formula7",
        ];
        if player == "2000tornados" {
            cars.swap(0, 1);
        }
        RaceOptions {
            seed,
            stage: stage.to_string(),
            cars: cars.into_iter().map(str::to_owned).collect(),
            bots: 6,
            ..RaceOptions::default()
        }
    };
    let definition = race
        .load(PlayerCount::new(1).unwrap())
        .unwrap()
        .as_ref()
        .clone()
        .with_tick_hz(hz)
        .unwrap();
    let mut sim = Simulation::from_definition(&definition);
    let throttle = Input::from_bits(Input::UP).unwrap();
    for horizon in [4, 20, 60] {
        if horizon > duration {
            break;
        }
        while sim.frame() < hz * horizon && !sim.is_finished() {
            sim.step([throttle]);
        }
        let snapshot = sim.snapshot();
        let dead = snapshot
            .cars
            .iter()
            .filter(|c| c.progress.eliminated_at.is_some())
            .count();
        let player_dead = snapshot.cars[0].progress.eliminated_at.is_some();
        let repairs = snapshot
            .cars
            .iter()
            .map(|c| c.progress.repair.repairs)
            .sum::<u32>();
        let gates = snapshot
            .cars
            .iter()
            .skip(1)
            .map(|c| {
                usize::from(c.progress.completed_laps) * definition.track().checkpoints.len()
                    + c.progress.next_checkpoint
            })
            .sum::<usize>();
        println!(
            "PACK {stage} {seed} {player} {hz} {horizon} {} {dead} {} {repairs} {gates} {} {}",
            snapshot.cars.len(),
            u8::from(player_dead),
            u8::from(sim.is_finished()),
            sim.frame()
        );
    }
}

fn compare(duration: u32, rates: &[u32]) {
    std::thread::scope(|scope| {
        for stage in [1, 21, 22, 26] {
            for player in ["drmonster", "2000tornados"] {
                scope.spawn(move || {
                    for seed in 0..4 {
                        for &hz in rates {
                            run(stage, seed, player, hz, duration);
                        }
                    }
                });
            }
        }
    });
}

#[test]
#[ignore = "compare campaign and mixed-pack openings across collision builds"]
fn report_impact_pack() {
    compare(20, &[21, 120]);
}

#[test]
#[ignore = "follow the same 21 and 120 Hz openings for a minute or until a winner is decided"]
fn report_impact_minute() {
    compare(60, &[21, 120]);
}
