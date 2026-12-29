use nfm_config::{Config, Settings};
use nfm_content::{RaceOptions, RepairLimit};
use nfm_net::config::Routing;
use std::{net::SocketAddr, path::Path};

#[test]
fn casual_configuration_is_explicit_and_excludes_other_connection_modes() {
    let source = r#"
[client.casual]
mode = "host"
bind = "0.0.0.0:7000"
players = 7
"#;
    let config = Config::parse(source).unwrap();
    assert_eq!(config.client.casual.unwrap().humans().unwrap().get(), 7);
    for (bind_line, expected) in [
        ("", "0.0.0.0:7000"),
        ("bind = '127.0.0.1:7500'", "127.0.0.1:7500"),
    ] {
        let parsed = Config::parse(&source.replace(r#"bind = "0.0.0.0:7000""#, bind_line)).unwrap();
        let nfm_net::config::Casual::Host { bind, .. } = parsed.client.casual.unwrap() else {
            unreachable!()
        };
        assert_eq!(bind, expected.parse::<SocketAddr>().unwrap());
    }
    for invalid in [
        source.replace("players = 7", "players = 1"),
        source.replace("players = 7", "players = 8"),
        source.replace("players = 7", "players = 257"),
        source.replace("players = 7", "players = 7\nplayer = 0"),
        source.replace("players = 7", "players = 7\nmatch_id = 1"),
        source.replace("players = 7", "players = 7\npeers = []"),
        source.replace("players = 7", "players = 7\nadvertise = '0.0.0.0:7000'"),
        format!("[client]\nconnect = '127.0.0.1:3456'\n{source}"),
        format!("[client]\nplayers = 2\n{source}"),
        "[client.casual]\nmode='join'\nhost='0.0.0.0:7000'".into(),
        "[client.casual]\nmode='join'\nhost='127.0.0.1:7000'\nbind='[::]:0'".into(),
    ] {
        assert!(Config::parse(&invalid).is_err(), "{invalid}");
    }
    let source = "[client.casual]\nmode='join'\nhost='127.0.0.1:7000'";
    assert!(
        Config::parse_client(source)
            .unwrap()
            .client
            .casual
            .unwrap()
            .receives_settings()
    );
    let stale = format!("[race]\nbots=256\n{source}");
    assert!(Config::parse_client(&stale).is_ok());
    assert!(Config::parse(&stale).is_err());
}

#[test]
fn paint_configuration_covers_shared_schemes_and_ordered_human_and_bot_slots() {
    use nfm_sim::{definition::CarPaint, race::PlayerId, roster::PlayerCount};
    let config = Config::parse(
        r"
[race]
bots = 1
paint = [{ primary = [240, 40, 80] }, { secondary = [20, 60, 100] }, {}]
",
    )
    .unwrap();
    assert_eq!(config.race.selection_humans().unwrap().get(), 2);
    let selected = config.race.selection().unwrap();
    assert_eq!(selected.paint(PlayerId(0)).primary, Some([240, 40, 80]));
    assert_eq!(selected.paint(PlayerId(0)).secondary, None);
    assert_eq!(selected.paint(PlayerId(1)).secondary, Some([20, 60, 100]));
    assert_eq!(selected.paint(PlayerId(2)), CarPaint::default());
    assert!(config.race.load(PlayerCount::new(3).unwrap()).is_err());

    let shared = Config::parse("[race]\nbots = 1\npaint = [{primary = [1, 2, 3]}]").unwrap();
    let negotiated = shared.race.load(PlayerCount::new(3).unwrap()).unwrap();
    assert_eq!(
        negotiated.fingerprint(),
        shared
            .race
            .load(PlayerCount::new(3).unwrap())
            .unwrap()
            .fingerprint()
    );
    for id in 0..4 {
        assert_eq!(negotiated.paint(PlayerId(id)).primary, Some([1, 2, 3]));
    }
}

#[test]
fn paint_is_validated_and_agreed_without_changing_physics() {
    use nfm_sim::{race::Simulation, roster::PlayerCount};
    let players = PlayerCount::new(2).unwrap();
    let original = Config::default().race.load(players).unwrap();
    let empty = Config::parse("[race]\npaint = [{}]")
        .unwrap()
        .race
        .load(players)
        .unwrap();
    assert_eq!(original.fingerprint(), empty.fingerprint());
    let painted = Config::parse("[race]\npaint = [{primary = [1, 2, 3]}]")
        .unwrap()
        .race
        .load(players)
        .unwrap();
    assert_ne!(original.fingerprint(), painted.fingerprint());
    let mut original_sim = Simulation::from_definition(&original);
    let mut painted_sim = Simulation::from_definition(&painted);
    for _ in 0..10 {
        original_sim.step([nfm_sim::input::Input::NEUTRAL; 2]);
        painted_sim.step([nfm_sim::input::Input::NEUTRAL; 2]);
        assert_eq!(original_sim.snapshot(), painted_sim.snapshot());
    }
    for invalid in [
        "paint = [{ primary = [256, 0, 0] }]",
        "paint = [{ primary = [-1, 0, 0] }]",
        "paint = [{ primary = [1, 2] }]",
        "paint = [{ primary = 'red' }]",
        "paint = [{ typo = [1, 2, 3] }]",
        "cars = ['king', 'nimi']\npaint = [{}, {}, {}]",
    ] {
        assert!(
            Config::parse(&format!("[race]\n{invalid}")).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn acceptance_window_is_bounded_independently_of_physics_rate() {
    assert_eq!(u16::from(Config::default().server.input_window_ms), 150);
    for ms in [0, 150, 250] {
        let config = Config::parse(&format!("[server]\ninput_window_ms = {ms}")).unwrap();
        assert_eq!(u16::from(config.server.input_window_ms), ms);
    }
    for ms in [-1, 251, 65536] {
        assert!(Config::parse(&format!("[server]\ninput_window_ms = {ms}")).is_err());
    }
}

#[test]
fn defaults_and_repository_examples_load() {
    let defaults = Config::parse("").unwrap();
    assert_eq!(defaults.race, RaceOptions::default());
    assert_eq!(defaults.race.tick_hz, 120);
    assert_eq!(Settings::default().nickname, None);
    assert_eq!(
        defaults.server.bind,
        "0.0.0.0:3456".parse::<SocketAddr>().unwrap()
    );
    assert!(defaults.server.http_bind.is_none());
    let local = Config::parse("[server]\nbind = '127.0.0.1:3456'").unwrap();
    assert!(local.server.bind.ip().is_loopback());
    for file in [
        "examples/races/multiplayer.toml",
        "examples/races/client.toml",
        "examples/races/solo.toml",
        "examples/races/offline.toml",
        "examples/races/contact-history.toml",
        "examples/races/challenge.toml",
        "examples/races/hunters.toml",
        "examples/races/car-impacts.toml",
        "examples/races/casual-host.toml",
        "examples/races/casual-join.toml",
        "examples/races/casual-seven.toml",
    ] {
        let config = Config::load(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .join(file),
        )
        .unwrap();
        let players = if let Some(casual) = config.client.casual {
            casual.validate().unwrap();
            casual
                .humans()
                .unwrap_or(nfm_sim::roster::PlayerCount::new(2).unwrap())
        } else if config.client.connect.is_some() {
            nfm_sim::roster::PlayerCount::new(2).unwrap()
        } else {
            config
                .client
                .players
                .unwrap_or(nfm_sim::roster::PlayerCount::new(1).unwrap())
        };
        config.race.load(players).unwrap();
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
capacity = 2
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
        config.race.load(config.server.capacity).unwrap().tick_hz(),
        120
    );
}

#[test]
fn rejects_typos_ranges_and_conflicting_rosters() {
    for source in [
        "typo = true",
        "[race]\ntick_hz = 19",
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
        "[server]\ncapacity = 8",
        "[server]\ncapacity = 257",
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
        "[race]\nbots = 3\ncars = ['formula7']\n[client]\nplayers = 1\n[server]\ncapacity = 2",
    )
    .unwrap();
    let definition = config.race.load(config.server.capacity).unwrap();
    assert_eq!(definition.humans().get(), 2);
    assert_eq!(definition.bot_count(), 3);
    assert_eq!(definition.cars().len(), 5);
    for source in [
        "[race]\nbots = 256",
        "[race]\nbots = 255\n[server]\ncapacity = 2",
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
        config
            .race
            .load(nfm_sim::roster::PlayerCount::new(2).unwrap())
            .is_err()
    );
}

#[test]
fn composable_profiles_reject_unknown_and_invalid_settings() {
    for profile in [
        "goals = [{ kind = 'teleport' }]",
        "goals = [{ kind = 'repair', damage_percent = 101 }]",
        "goals = [{ kind = 'combat', target = 'random' }]",
        "goals = [{ kind = 'combat', lead_ms = 3001 }]",
        "goals = [{ kind = 'combat', min_power = 99 }]",
        "goals = [{ kind = 'combat', max_damage = 101 }]",
        "goals = [{ kind = 'combat', attack_angle = 181 }]",
        "goals = [{ kind = 'race', corridor_width = 0 }]",
        "goals = [{ kind = 'combat', pursuit_ms = 0 }]",
        "goals = [{ kind = 'race', typo = 1 }]",
        "controllers = [{ kind = 'drive', cruise_speed = 0 }]",
        "controllers = [{ kind = 'recover', reverse_ms = 0 }]",
        "controllers = [{ kind = 'stunts', maneuvers = [] }]",
        "controllers = [{ kind = 'stunts', power_below = 99 }]",
        "controllers = [{ kind = 'stunts', max_maneuvers = 5 }]",
        "controllers = [{ kind = 'drive', policies = [{ kind = 'corners', braking = 0 }] }]",
        "controllers = [{ kind = 'drive', policies = [{ kind = 'traffic', horizon_ms = 3001 }] }]",
        "controllers = [{ kind = 'drive', policies = [{ kind = 'traffic', clearance = 1000, pass_offset = 500 }] }]",
        "controllers = [{ kind = 'drive', policies = [{ kind = 'obstacles', avoidance_angle = 0 }] }]",
        "controllers = [{ kind = 'drive', policies = [{ kind = 'stability', countersteer = 101 }] }]",
    ] {
        let source = format!("[race]\nbots = 1\n[[race.ai]]\n{profile}");
        assert!(Config::parse(&source).is_err(), "{source}");
    }
    assert!(
        Config::parse("[race]\nbots=1\n[[race.ai]]\ngoals=[{kind='race',corridor_width=500}]")
            .is_ok()
    );
    assert!(Config::parse("[race]\nbots = 3\n[[race.ai]]\n[[race.ai]]").is_err());
    assert!(Config::parse("[race]\nbots = 0\n[[race.ai]]").is_err());
    let config = Config::parse("[race]\nbots = 1\n[[race.ai]]\ngoals = [{kind='combat', target='leader'}, {kind='race'}]\ncontrollers = [{kind='drive'}]").unwrap();
    let selection = config.race.selection().unwrap();
    let negotiated = config
        .race
        .load(nfm_sim::roster::PlayerCount::new(3).unwrap())
        .unwrap();
    assert_eq!(negotiated.ai_profiles(), selection.ai_profiles());
    assert_ne!(
        negotiated.fingerprint(),
        config
            .race
            .load(nfm_sim::roster::PlayerCount::new(3).unwrap())
            .unwrap()
            .as_ref()
            .clone()
            .with_ai_profiles(&[nfm_sim::ai::config::Profile::default()])
            .unwrap()
            .fingerprint()
    );
}

#[test]
fn music_is_local_configuration_with_validated_gain_and_stage_override() {
    let config = Settings::parse("[music]\nenabled = false\nvolume = 0.25\nstage = 8").unwrap();
    assert!(!config.music.enabled);
    assert_eq!(config.music.stage, Some(8));
    assert!((config.music.volume - 0.25).abs() < f32::EPSILON);
    for source in [
        "volume = -0.1",
        "volume = 1.1",
        "volume = nan",
        "stage = 0",
        "stage = 33",
        "volum = 0.5",
    ] {
        assert!(Settings::parse(&format!("[music]\n{source}")).is_err());
    }
}

#[test]
fn sound_effects_are_local_configurable_presentation() {
    let defaults = Settings::parse("").unwrap();
    let custom = Settings::parse("[effects]\nenabled = false\nvolume = 0.25").unwrap();
    assert!(defaults.effects.enabled);
    assert_eq!(defaults.effects.volume.to_bits(), 1.0_f32.to_bits());
    assert_eq!(defaults.music.volume.to_bits(), 1.0_f32.to_bits());
    assert!(!custom.effects.enabled);
    assert_eq!(custom.effects.volume.to_bits(), 0.25_f32.to_bits());
    assert_eq!(custom.music, defaults.music);
}

#[test]
fn display_settings_accept_arbitrary_positive_window_sizes() {
    let config = Settings::parse(
        "[display]\nwidth = 320\nheight = 200\nfullscreen = true\nhdr = false\ncamera_view = 'trackside'",
    )
    .unwrap();
    assert_eq!(config.display.width, 320);
    assert_eq!(config.display.height, 200);
    assert!(config.display.fullscreen);
    assert!(!config.display.hdr);
    assert!(Settings::parse("").unwrap().display.hdr);
    assert!(Settings::parse("").unwrap().display.fullscreen);
    assert_eq!(
        config.display.camera_view,
        nfm_config::CameraView::Trackside
    );
}

#[test]
fn display_msaa_defaults_to_two_samples_and_accepts_four_or_off() {
    let legacy = Settings::parse("[display]\nhdr = false").unwrap();
    let four = Settings::parse("[display]\nmsaa = '4x'").unwrap();
    assert_eq!(legacy.display.msaa, nfm_config::MsaaSamples::Two);
    assert_eq!(four.display.msaa, nfm_config::MsaaSamples::Four);
    let off = Settings::parse("[display]\nmsaa = 'off'").unwrap();
    assert_eq!(off.display.msaa, nfm_config::MsaaSamples::Off);
    assert_eq!(
        Settings::parse(&toml::to_string(&off).unwrap()).unwrap(),
        off
    );
}

#[test]
fn dedicated_rooms_fill_by_default_and_keep_explicit_bot_limits() {
    use nfm_net::lobby::FILL_BOTS;
    assert_eq!(Config::parse_server("").unwrap().race.bots, FILL_BOTS);
    assert_eq!(
        Config::parse_server("[race]\nstage = '2'")
            .unwrap()
            .race
            .bots,
        FILL_BOTS
    );
    for bots in [0, 2] {
        let config = Config::parse_server(&format!("[race]\nbots = {bots}")).unwrap();
        assert_eq!(config.race.bots, bots);
    }
    assert_eq!(Config::parse_client("").unwrap().race.bots, 0);
}

#[test]
fn track_lighting_preserves_legacy_display_defaults() {
    use nfm_config::TrackLighting::{Flat, Full, Simplified};
    let old = Settings::parse("[display]\nhdr = false").unwrap().display;
    assert_eq!(old.track_lighting, Full);
    assert!(old.car_shadows && old.backdrop);
    for (name, expected) in [("full", Full), ("simplified", Simplified), ("flat", Flat)] {
        let settings = Settings::parse(&format!("[display]\ntrack_lighting = '{name}'")).unwrap();
        assert_eq!(settings.display.track_lighting, expected);
    }
}

#[test]
fn display_theme_defaults_to_system_and_round_trips_explicit_choices() {
    use nfm_config::ThemePreference;
    assert_eq!(
        Settings::parse("[display]\nhdr = false")
            .unwrap()
            .display
            .theme,
        ThemePreference::System
    );
    for (name, expected) in [
        ("system", ThemePreference::System),
        ("light", ThemePreference::Light),
        ("dark", ThemePreference::Dark),
    ] {
        let settings = Settings::parse(&format!("[display]\ntheme = '{name}'")).unwrap();
        assert_eq!(settings.display.theme, expected);
        assert_eq!(
            Settings::parse(&toml::to_string(&settings).unwrap()).unwrap(),
            settings
        );
    }
}

#[test]
fn connected_clients_keep_content_paths_but_ignore_local_race_choices() {
    let source = r#"
[race]
stage = "missing-local-track.txt"
cars = ["king"]
assets = "local-assets"
bots = 2
seed = 123
paint = [{primary = [255, 0, 0]}]
[client]
connect = "127.0.0.1:3456"
"#;
    let host = Config::parse(source).unwrap();
    assert_eq!(host.race.bots, 2);
    assert_eq!(host.race.seed, 123);
    let client = Config::parse_client(source).unwrap();
    let game = client.into_game().unwrap();
    assert!(matches!(
        game.launch,
        nfm_config::LaunchMode::ServerBrowser { .. }
    ));
    assert!(game.launch.selection().is_none());
    assert_eq!(game.assets, Some("local-assets".into()));
    // Gameplay validation applies to host/offline settings, not ignored client selections.
    let stale = source.replace("bots = 2", "bots = 256");
    assert!(Config::parse(&stale).is_err());
    assert!(Config::parse_client(&stale).is_ok());
    let offline = source.replace("connect = \"127.0.0.1:3456\"", "");
    assert_eq!(Config::parse_client(&offline).unwrap().race.seed, 123);
}

#[test]
fn normalized_launch_modes_own_only_the_settings_they_choose() {
    use nfm_config::LaunchMode;
    for (source, kind) in [
        ("[race]\nassets='local-assets'\nbots=1", 0),
        ("[client]\nconnect='127.0.0.1:3456'", 1),
        ("[client.casual]\nmode='host'\nplayers=7", 2),
        ("[client.casual]\nmode='join'\nhost='127.0.0.1:7000'", 3),
    ] {
        let game = Config::parse_client(source).unwrap().into_game().unwrap();
        match (&game.launch, kind) {
            (LaunchMode::Offline { race }, 0) => {
                assert_eq!(race.bots, 1);
                assert_eq!(race.directory, None);
                assert_eq!(game.assets, Some("local-assets".into()));
            }
            (LaunchMode::ServerBrowser { .. }, 1) | (LaunchMode::CasualJoin { .. }, 3) => {
                assert!(game.launch.selection().is_none());
            }
            (LaunchMode::CasualHost { race, players, .. }, 2) => {
                assert_eq!(players.get(), 7);
                assert_eq!(race.directory, None);
            }
            _ => panic!("wrong normalized mode: {:?}", game.launch),
        }
    }
    assert!(
        Config::parse_client("[client]\nplayers=2")
            .unwrap()
            .into_game()
            .is_err()
    );
}

#[test]
fn local_player_choices_apply_offline_and_remain_available_to_joiners() {
    use nfm_sim::race::PlayerId;
    let player =
        "[player]\ncar='king'\n[player.paint]\nprimary=[20, 80, 240]\nsecondary=[240, 40, 20]\n";
    let config = Config::parse_client(&format!("[race]\nbots=1\n{player}"))
        .unwrap()
        .into_game()
        .unwrap();
    let nfm_config::LaunchMode::Offline { race } = config.launch else {
        panic!("offline race");
    };
    let definition = race
        .load(nfm_sim::roster::PlayerCount::new(1).unwrap())
        .unwrap();
    assert_eq!(race.cars, ["king", "2000tornados"]);
    assert_eq!(definition.name(PlayerId(0)), "Player 1");
    assert_eq!(definition.name(PlayerId(1)), "Bot 1");
    assert_eq!(definition.paint(PlayerId(0)).primary, Some([20, 80, 240]));
    assert_eq!(definition.paint(PlayerId(1)).primary, None);
    let joined = Config::parse_client(&format!("[client]\nconnect='127.0.0.1:7000'\n{player}"))
        .unwrap()
        .into_game()
        .unwrap();
    assert_eq!(joined.player.nickname, None);
    assert_eq!(joined.player.car.as_deref(), Some("king"));
    assert!(joined.launch.selection().is_none());
    for invalid in [
        "nickname='Road Runner'",
        "nickname=''",
        "nickname=' leading'",
        "nickname='abcdefghijklmnopqrstuvwxyz'",
        "nickname=\"line\\nbreak\"",
        "car='../escape.rad'",
        "car='/absolute.rad'",
    ] {
        assert!(
            Config::parse_client(&format!("[player]\n{invalid}")).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn menu_music_defaults_to_nfm2_selections_and_accepts_independent_overrides() {
    use nfm_config::MenuTrack;
    let defaults = Settings::parse("").unwrap();
    assert_eq!(defaults.music.main_menu, MenuTrack::Interface);
    assert_eq!(defaults.music.stage_selection, MenuTrack::Nfm2Stages);
    assert_eq!(defaults.music.car_selection, MenuTrack::Nfm2Cars);
    let source = r#"
[music]
main_menu = "nfm2_cars"
stage_selection = "nfm1_stages"
car_selection = "interface"
"#;
    let config = Settings::parse(source).unwrap();
    assert_eq!(config.music.main_menu, MenuTrack::Nfm2Cars);
    assert_eq!(config.music.stage_selection, MenuTrack::Nfm1Stages);
    assert_eq!(config.music.car_selection, MenuTrack::Interface);
    assert!(Settings::parse(&source.replace("nfm1_stages", "nfm3_stages")).is_err());
}

#[test]
fn ai_presets_share_fast_controllers_and_allow_independent_goal_overrides() {
    use nfm_sim::ai::config::{Controller, Goal, Profile};
    let config = Config::parse(
        r#"
[race]
bots=2
[[race.ai]]
preset="racer"
[[race.ai]]
preset="aggressive"
"#,
    )
    .unwrap();
    assert_eq!(config.race.ai[0], Profile::advanced_racer());
    assert_eq!(config.race.ai[1], Profile::advanced_aggressor());
    assert_eq!(config.race.ai[0].controllers, config.race.ai[1].controllers);
    assert!(
        config.race.ai[1]
            .goals
            .iter()
            .any(|goal| matches!(goal, Goal::Combat(_)))
    );
    let overridden = Config::parse(
        r#"
[race]
bots=1
[[race.ai]]
preset="aggressive"
goals=[{kind="race",lookahead_ms=450}]
"#,
    )
    .unwrap();
    assert_eq!(
        overridden.race.ai[0].controllers,
        Profile::advanced_racer().controllers
    );
    assert!(
        overridden.race.ai[0]
            .controllers
            .iter()
            .any(|controller| matches!(controller,Controller::Stunts(c) if c.power_below==98))
    );
    for source in [
        "[race]\nbots=1\n[[race.ai]]\npreset='typo'",
        "[race]\nbots=1\n[[race.ai]]\npreset='racer'\nunknown=true",
    ] {
        assert!(Config::parse(source).is_err());
    }
}

#[test]
fn tactical_profiles_and_authored_ambushes_validate_without_car_specific_logic() {
    use nfm_sim::ai::config::{AmbushSite, Goal, Profile};
    for (preset, expected) in [
        ("hunter", Profile::advanced_hunter()),
        ("ambusher", Profile::advanced_ambusher()),
    ] {
        let config =
            Config::parse(&format!("[race]\nbots=1\n[[race.ai]]\npreset='{preset}'")).unwrap();
        assert_eq!(config.race.ai, [expected]);
    }
    let source = "[race]\nbots=1\n[[race.ai]]\npreset='ambusher'\ngoals=[{kind='ambush',site={kind='position',position=[100,0,-4000]},attack={target='opportunity',max_intercept_ms=4000,start_gap={max=-2000}}},{kind='race'}]";
    let config = Config::parse(source).unwrap();
    assert!(
        matches!(&config.race.ai[0].goals[0],Goal::Ambush(c) if c.site==AmbushSite::Position {position:[100,0,-4000]})
    );
    for invalid in [
        source.replace("max_intercept_ms=4000", "max_intercept_ms=0"),
        source.replace("max=-2000", "min=1000,max=-2000"),
        source.replace("max=-2000", ""),
        source.replace("kind='ambush',site", "kind='ambush',radius=0,site"),
        source.replace("kind='ambush',site", "kind='ambush',trigger_ms=4000,site"),
        source.replace(
            "kind='position',position=[100,0,-4000]",
            "kind='route_ahead',distance=0,offset=500",
        ),
        source.replace("kind='ambush',site", "kind='ambush',unknown=true,site"),
    ] {
        assert!(Config::parse(&invalid).is_err(), "{invalid}");
    }
}

#[test]
fn focused_racing_and_human_targeting_are_independent_profile_choices() {
    use nfm_sim::ai::config::{Goal, Profile, TargetGroup};
    let config=Config::parse("[race]\nbots=2\n[[race.ai]]\npreset='focused_racer'\n[[race.ai]]\npreset='ambusher'\ngoals=[{kind='combat',target_group='humans'},{kind='ambush',site={kind='track'},attack={target_group='prefer_humans'}}]").unwrap();
    assert_eq!(config.race.ai[0], Profile::focused_racer());
    assert!(
        matches!(&config.race.ai[1].goals[0],Goal::Combat(c) if c.target_group==TargetGroup::Humans)
    );
    assert!(
        Config::parse(
            "[race]\nbots=1\n[[race.ai]]\ngoals=[{kind='combat',target_group='unknown'}]"
        )
        .is_err()
    );
}

#[test]
fn regional_server_examples_validate_without_loading_secrets() {
    let source = include_str!("../../../examples/servers/region-a.toml");
    for example in [
        source,
        include_str!("../../../examples/servers/region-b.toml"),
    ] {
        let config = Config::parse(example).unwrap();
        let region = config.server.region.unwrap();
        assert_eq!(region.name, "local");
        assert_eq!(region.secret_env, "NFM_REGION_SECRET");
    }
    for invalid in [
        source.replace("name = \"local\"", "name = \"\""),
        source.replace(
            "advertise = \"127.0.0.1:4456\"",
            "advertise = \"0.0.0.0:4456\"",
        ),
        source.replace("public = \"127.0.0.1:3456\"", "public = \"127.0.0.1:0\""),
        source.replace("secret_env = \"NFM_REGION_SECRET\"", "secret_env = \"\""),
    ] {
        assert!(Config::parse(&invalid).is_err());
    }
}

#[test]
fn launch_files_reject_preferences_and_settings_files_reject_race_data() {
    for source in [
        "[client]\nmenu = true",
        "[client.display]\nhdr=false",
        "[client.effects]\nvolume=0.5",
        "[client.music]\nvolume=0.5",
        "[client]\nnavigation='opponent'",
    ] {
        assert!(Config::parse_client(source).is_err(), "{source}");
    }
    for source in [
        "[display]\nwidth=0",
        "[display]\nheight=0",
        "[display]\ncamera_zoom=1.0",
        "tick_hz=19",
        "tick_hz=241",
        "[race]\nstage='1'",
        "[player]\nnickname='x'",
    ] {
        assert!(Settings::parse(source).is_err(), "{source}");
    }
}

#[test]
fn nickname_and_default_tick_rate_are_local_preferences() {
    let settings = Settings::parse("nickname='Road Runner'").unwrap();
    assert_eq!(settings.nickname.as_deref(), Some("Road Runner"));
    assert_eq!(Settings::parse("tick_hz=120").unwrap().tick_hz, 120);
    for name in ["", " leading", "abcdefghijklmnopqrstuvwxyz"] {
        assert!(Settings::parse(&format!("nickname='{name}'")).is_err());
    }
    assert!(Config::parse_client("[player]\nnickname='Road Runner'").is_err());
    assert_eq!(
        Config::parse_client("[race]\ntick_hz=144")
            .unwrap()
            .race
            .tick_hz,
        144
    );
}
#[test]
fn saved_tick_rate_defaults_and_bounds_are_validated() {
    assert_eq!(nfm_config::Settings::parse("").unwrap().tick_hz, 120);
    for hz in [20, 21, 120, 144, 240] {
        assert_eq!(
            nfm_config::Settings::parse(&format!("tick_hz={hz}"))
                .unwrap()
                .tick_hz,
            hz
        );
    }
    for source in [
        "tick_hz=0",
        "tick_hz=19",
        "tick_hz=241",
        "tick_hz=-1",
        "tick_hz=21.5",
        "tick_hz='120'",
    ] {
        assert!(nfm_config::Settings::parse(source).is_err(), "{source}");
    }
}

#[test]
fn planning_interval_is_a_shared_race_option_with_integer_tick_bounds() {
    let automatic = Config::parse("[race]\ntick_hz=120").unwrap();
    assert_eq!(automatic.race.ai_planning_interval_ticks, None);
    let configured = Config::parse("[race]\ntick_hz=120\nai_planning_interval_ticks=6").unwrap();
    assert_eq!(configured.race.ai_planning_interval_ticks, Some(6));
    for invalid in ["0", "241", "-1", "6.5", "'6'"] {
        assert!(Config::parse(&format!("[race]\nai_planning_interval_ticks={invalid}")).is_err());
    }
}

#[test]
fn saved_planning_interval_defaults_to_auto_and_validates_integer_tick_bounds() {
    assert_eq!(
        Settings::parse("").unwrap().ai_planning_interval_ticks,
        None
    );
    for interval in [1, 6, 240] {
        assert_eq!(
            Settings::parse(&format!("ai_planning_interval_ticks={interval}"))
                .unwrap()
                .ai_planning_interval_ticks,
            Some(interval)
        );
    }
    for invalid in ["0", "241", "-1", "6.5", "'auto'"] {
        assert!(Settings::parse(&format!("ai_planning_interval_ticks={invalid}")).is_err());
    }
}

#[test]
fn render_resolution_defaults_to_native_and_only_accepts_integer_divisors() {
    assert_eq!(
        Settings::parse("[display]\nwidth = 1600")
            .unwrap()
            .display
            .render_divisor,
        1
    );
    for divisor in 1..=4 {
        let source = format!("[display]\nrender_divisor = {divisor}");
        assert_eq!(
            Settings::parse(&source).unwrap().display.render_divisor,
            divisor
        );
    }
    for invalid in ["0", "5", "1.5", "-1"] {
        assert!(Settings::parse(&format!("[display]\nrender_divisor = {invalid}")).is_err());
    }
}
