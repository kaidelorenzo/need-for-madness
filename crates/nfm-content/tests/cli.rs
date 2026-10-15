use clap::{Parser, error::ErrorKind};
use nfm_content::{RaceOptions, RepairLimit};

#[derive(Parser)]
struct Arguments {
    #[command(flatten)]
    race: RaceOptions,
}

#[test]
fn defaults_match_programmatic_selection() {
    assert_eq!(Arguments::parse_from(["race"]).race, RaceOptions::default());
}

#[test]
fn parses_shared_race_selection() {
    let race = Arguments::try_parse_from([
        "race",
        "--stage",
        "practice",
        "--cars",
        " 2000tornados , formula7 ",
        "--seed",
        "42",
        "--tick-hz",
        "120",
        "--laps",
        "5",
        "--repairs",
        "0",
        "--assets",
        "assets",
    ])
    .unwrap()
    .race;
    assert_eq!(race.stage, "practice");
    assert_eq!(race.cars, ["2000tornados", "formula7"]);
    assert_eq!(race.seed, 42);
    assert_eq!(race.tick_hz, 120);
    assert_eq!(race.laps, Some(5));
    assert_eq!(race.repair_limit, RepairLimit::Limited(0));
    assert_eq!(race.directory.unwrap(), std::path::PathBuf::from("assets"));
    assert_eq!(
        Arguments::parse_from(["race", "--repairs", "unlimited"])
            .race
            .repair_limit
            .count(),
        None
    );
}

#[test]
fn rejects_invalid_settings_before_loading_content() {
    for (flag, value) in [
        ("--tick-hz", "29"),
        ("--tick-hz", "241"),
        ("--laps", "0"),
        ("--laps", "16"),
        ("--repairs", "256"),
        ("--cars", "car,,car"),
        ("--cars", " "),
        ("--seed", "-1"),
    ] {
        assert!(
            Arguments::try_parse_from(["race", flag, value]).is_err(),
            "{flag} {value}"
        );
    }
    assert_eq!(
        Arguments::try_parse_from(["race", "--stage"])
            .err()
            .unwrap()
            .kind(),
        ErrorKind::InvalidValue
    );
}
