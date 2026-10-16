use nfm_config::Config;
use nfm_content::{RaceOptions, RepairLimit};
use nfm_net::config::Routing;
use std::path::Path;

#[test]
fn defaults_and_repository_examples_load() {
    assert_eq!(Config::parse("").unwrap().race, RaceOptions::default());
    for file in [
        "race.toml",
        "configs/multiplayer.toml",
        "configs/smoke.toml",
    ] {
        let config = Config::load(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .join(file),
        )
        .unwrap();
        config.race.load(config.server.players).unwrap();
    }
}

#[test]
fn parses_shared_selection_and_network_settings() {
    let config = Config::parse(
        r#"
[race]
stage = "practice"
cars = ["formula7", "king"]
seed = 42
tick_hz = 120
laps = 5
repairs = 0
[client]
connect = "127.0.0.1:1234"
[server]
bind = "0.0.0.0:1234"
players = 2
route = "direct"
"#,
    )
    .unwrap();
    assert_eq!(config.race.repair_limit, RepairLimit::Limited(0));
    assert_eq!(config.race.tick_hz, 120);
    assert_eq!(config.race.laps, Some(5));
    assert_eq!(config.race.seed, 42);
    assert_eq!(config.server.route, Routing::Direct);
    assert_eq!(config.server.bind.port(), 1234);
    assert_eq!(
        config.race.load(config.server.players).unwrap().tick_hz(),
        120
    );
}

#[test]
fn rejects_typos_ranges_and_conflicting_rosters() {
    for source in [
        "typo = true",
        "[race]\ntick_hz = 29",
        "[race]\ntick_hz = 241",
        "[race]\nlaps = 0",
        "[race]\nlaps = 16",
        "[race]\nrepairs = 256",
        "[race]\nrepairs = 'forever'",
        "[race]\ncars = []",
        "[race]\ncars = [' ']",
        "[race]\nseed = -1",
        "[race]\ntick_hzz = 60",
        "[client]\nplayers = 0",
        "[server]\nplayers = 257",
        "[server]\nroute = 'unknown'",
        "[client]\nconnect = '127.0.0.1:3456'\nplayers = 2",
        "[client]\nconnect = 'invalid'",
        "[server]\nextra = true",
    ] {
        assert!(Config::parse(source).is_err(), "{source}");
    }
}

#[test]
fn resolves_paths_relative_to_config_file() {
    let directory = std::env::temp_dir().join(format!("nfm-config-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("race.toml");
    std::fs::write(
        &path,
        "[race]\nstage = 'track.txt'\ncars = ['car.rad', 'king']\nassets = 'content'",
    )
    .unwrap();
    let config = Config::load(&path).unwrap();
    let directory = directory.canonicalize().unwrap();
    assert_eq!(Path::new(&config.race.stage), directory.join("track.txt"));
    assert_eq!(Path::new(&config.race.cars[0]), directory.join("car.rad"));
    assert_eq!(config.race.cars[1], "king");
    assert_eq!(config.race.directory.unwrap(), directory.join("content"));
    std::fs::remove_dir_all(directory).unwrap();
    assert!(Config::load(&path).is_err());
}

#[test]
fn bot_rosters_are_explicit_and_bounded() {
    let config = Config::parse(
        "[race]\nbots = 3\ncars = ['formula7']\n[client]\nplayers = 1\n[server]\nplayers = 2",
    )
    .unwrap();
    let definition = config.race.load(config.server.players).unwrap();
    assert_eq!(definition.humans().get(), 2);
    assert_eq!(definition.bot_count(), 3);
    assert_eq!(definition.cars().len(), 5);
    for source in [
        "[race]\nbots = 256",
        "[race]\nbots = 255\n[server]\nplayers = 2",
        "[race]\nbots = 1\n[client]\nplayers = 256",
        "[race]\nbots = 2\ncars = ['king', 'formula7']",
    ] {
        assert!(Config::parse(source).is_err(), "{source}");
    }
    // The full list names human cars first, then AI cars.
    let config =
        Config::parse("[race]\nbots = 1\ncars = ['king', 'formula7']\n[client]\nplayers = 1")
            .unwrap();
    assert_eq!(config.race.selection_humans().unwrap().get(), 1);
    let selection = config.race.selection().unwrap();
    assert_eq!(selection.cars().len(), 2);
    assert!(
        selection
            .for_humans(nfm_sim::roster::PlayerCount::new(2).unwrap())
            .is_err()
    );
}
