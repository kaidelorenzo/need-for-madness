//! Refresh the reviewed Rust replay checksum fixture after an intentional state change.
use nfm_content::RaceOptions;
use nfm_sim::{input::Input, race::Simulation, roster::PlayerCount};
use std::{error::Error, fmt::Write as _, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn Error>> {
    let definition = RaceOptions {
        laps: Some(1),
        ..RaceOptions::default()
    }
    .load(PlayerCount::new(1).expect("one player"))?;
    let mut simulation = Simulation::from_definition(&definition);
    let mut fixture = String::new();
    for (index, line) in include_str!("../tests/fixtures/stage1.csv")
        .lines()
        .enumerate()
    {
        let (frame, bits) = line.split_once(',').expect("recorded input row");
        assert_eq!(frame.parse::<usize>()?, index);
        simulation
            .step_legacy_reference([Input::from_bits(bits.parse()?).expect("recorded input bits")]);
        writeln!(fixture, "{index},{}", simulation.snapshot().digest())?;
    }
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/stage1-state.csv");
    fs::write(&path, fixture)?;
    println!("updated {}", path.display());
    Ok(())
}
