use nfm_content::{RaceOptions, RepairLimit, manifest::Manifest};
use nfm_sim::{
    ai::config::{Combat, Goal, Profile},
    definition::CarPaint,
    roster::PlayerCount,
};
#[test]
fn portable_settings_preserve_all_race_choices_and_content_hash() {
    let humans = PlayerCount::new(2).unwrap();
    let options = RaceOptions {
        ai_planning_interval_ticks: Some(6),
        grid: [(0, -760), (-350, -380), (0, 760)]
            .into_iter()
            .map(|(x, z)| nfm_sim::stage::GridPosition { x, z, yaw: 0 })
            .collect(),
        names: Vec::new(),
        stage: "8".into(),
        cars: vec!["formula7".into(), "king".into(), "2000tornados".into()],
        paint: vec![CarPaint {
            primary: Some([240, 30, 80]),
            secondary: Some([10, 20, 30]),
        }],
        bots: 1,
        ai: vec![Profile {
            goals: vec![Goal::Combat(Combat::default())],
            ..Profile::default()
        }],
        ambush_spots: Some(vec![[100, 0, 200]]),
        tick_hz: 120,
        experimental_scaling: true,
        wheel_rotation: nfm_sim::legacy_physics::WheelRotation::CompressionWithStretch,
        scheduled_roughness: true,
        java_bug_fixes: true,
        seed: u64::MAX,
        laps: Some(3),
        repair_limit: RepairLimit::Limited(2),
        directory: None,
    };
    let encoded = Manifest::pack(&options, humans, options.directory.as_deref())
        .unwrap()
        .encode()
        .unwrap();
    let received = Manifest::decode(&encoded, humans)
        .unwrap()
        .local_options()
        .unwrap();
    assert_eq!(received, options);
    assert_eq!(
        received.load(humans).unwrap().fingerprint(),
        options.load(humans).unwrap().fingerprint()
    );
    let mut invalid = options;
    invalid.grid.pop();
    assert!(Manifest::pack(&invalid, humans, invalid.directory.as_deref()).is_err());
    assert!(invalid.load(humans).is_err());
}
#[test]
fn manifests_require_the_current_package_shape_and_bundle_custom_content() {
    let humans = PlayerCount::new(1).unwrap();
    let options = RaceOptions::default();
    let encoded = Manifest::pack(&options, humans, None)
        .unwrap()
        .encode()
        .unwrap();
    let package: toml::Value = toml::from_str(std::str::from_utf8(&encoded).unwrap()).unwrap();
    assert!(package.get("race").is_some());
    assert!(package["sources"].as_table().unwrap().is_empty());
    for text in [
        toml::to_string(&options).unwrap(),
        "[race]\nstage = '1'".into(),
        "[race]\nstage = 'tracks/custom.txt'\n[sources]".into(),
        "[race]\ncars = ['cars/custom.rad']\n[sources]".into(),
        "old_format = true\n[race]\n[sources]".into(),
    ] {
        assert!(Manifest::decode(text.as_bytes(), humans).is_err(), "{text}");
    }
}
#[test]
fn invalid_remote_settings_are_rejected_before_content_io() {
    let humans = PlayerCount::new(2).unwrap();
    for source in [
        "stage = '/etc/passwd'",
        "stage = '../track.txt'",
        "stage = 'a/../track.txt'",
        "stage = '99'",
        "stage = '999'",
        "stage = 'C:\\private.txt'",
        "assets = '/host'",
        "cars = ['../car.rad']",
        "cars = []",
        "cars = ['king', 'king', 'king']",
        "bots = 255",
        "tick_hz = 0",
        "physics = 'revised'",
        "experimental_scaling = 'yes'",
        "laps = 0",
        "bots = 0\nai = [{}]",
        "paint = [{}, {}, {}]",
        "unknown = true",
    ] {
        assert!(
            Manifest::decode(format!("[race]\n{source}\n[sources]").as_bytes(), humans).is_err(),
            "{source}"
        );
    }
    assert!(Manifest::decode(&vec![b' '; nfm_content::manifest::MAX_BYTES + 1], humans).is_err());
    assert!(Manifest::decode(&[255], humans).is_err());
}

#[test]
fn custom_bundle_loads_identically_without_the_hosts_files() {
    let host = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(host.path().join("cars")).unwrap();
    std::fs::create_dir_all(host.path().join("tracks")).unwrap();
    std::fs::create_dir(host.path().join("music")).unwrap();
    std::fs::write(
        host.path().join("music/song.mod"),
        include_bytes!("../../../assets/music/stage1.mod"),
    )
    .unwrap();
    std::fs::write(
        host.path().join("tracks/custom.toml"),
        "music = 'music/song.mod'\n[ai]\nroles = ['ambusher', 'focused_racer']\nambush_spots = [[100,0,-5000]]",
    )
    .unwrap();
    std::fs::write(host.path().join("music/song.mod.toml"), "gain = 0.5").unwrap();
    let car = custom_car_source();
    std::fs::write(host.path().join("cars/custom.rad"), car).unwrap();
    std::fs::write(
        host.path().join("cars/custom.toml"),
        "[ai.role_weights]\nracer=25\nhunter=0",
    )
    .unwrap();
    std::fs::write(
        host.path().join("tracks/custom.txt"),
        include_str!("../../../assets/stages/3.txt"),
    )
    .unwrap();
    let options = RaceOptions {
        stage: "tracks/custom.txt".into(),
        cars: vec!["cars/custom.rad".into()],
        directory: Some(host.path().to_owned()),
        ..Default::default()
    };
    let humans = PlayerCount::new(1).unwrap();
    let expected = options.load(humans).unwrap().fingerprint();
    let bytes = Manifest::pack(&options, humans, options.directory.as_deref())
        .unwrap()
        .encode()
        .unwrap();
    assert!(bytes.len() < nfm_content::manifest::MAX_BYTES);
    assert!(
        !std::str::from_utf8(&bytes)
            .unwrap()
            .contains(host.path().to_str().unwrap())
    );
    drop(host);
    let cache = tempfile::tempdir().unwrap();
    let remote = Manifest::decode(&bytes, humans)
        .unwrap()
        .materialize_in(cache.path())
        .unwrap();
    assert_materialized_hashes(remote.directory.as_ref().unwrap());
    let received = remote.load(humans).unwrap();
    assert_eq!(received.fingerprint(), expected);
    assert_eq!(received.track().ambush_spots, [[100, 0, -5000]]);
    let catalog = nfm_content::Catalog::directory(remote.directory.as_ref().unwrap());
    let preferences = catalog
        .car_metadata("cars/custom.rad")
        .unwrap()
        .ai
        .role_weights;
    assert_eq!(preferences.racer, 25);
    assert_eq!(preferences.hunter, 0);
    let metadata_path = remote
        .directory
        .as_ref()
        .unwrap()
        .join("tracks/custom.toml");
    assert_eq!(
        nfm_content::stage_metadata::StageMetadata::parse(
            &std::fs::read_to_string(metadata_path).unwrap()
        )
        .unwrap()
        .music,
        nfm_content::stage_metadata::Music::File("music/song.mod".into())
    );
    assert_eq!(
        std::fs::read(remote.directory.as_ref().unwrap().join("music/song.mod")).unwrap(),
        include_bytes!("../../../assets/music/stage1.mod")
    );
    let text = String::from_utf8(bytes).unwrap();
    let sidecar = remote
        .directory
        .as_ref()
        .unwrap()
        .join("music/song.mod.toml");
    assert_eq!(std::fs::read_to_string(sidecar).unwrap(), "gain = 0.5");
    assert_invalid_music_bundles_are_rejected(&text, humans);
    let mut value: toml::Value = toml::from_str(&text).unwrap();
    let source = value
        .get_mut("sources")
        .unwrap()
        .as_table_mut()
        .unwrap()
        .iter_mut()
        .next()
        .unwrap()
        .1;
    source["text"] = toml::Value::String("corrupted".into());
    assert!(Manifest::decode(toml::to_string(&value).unwrap().as_bytes(), humans).is_err());
}

#[test]
fn saved_campaign_progress_is_atomic_and_reset_is_per_edition() {
    use nfm_content::{
        campaign::{Edition, Progress},
        user_data,
    };
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("progress.toml");
    assert_eq!(
        user_data::load_progress(&path).unwrap(),
        Progress::default()
    );
    let mut progress = Progress::default();
    progress.win(Edition::Nfm1, 0);
    progress.win(Edition::Nfm2, 0);
    user_data::save_progress(&path, &progress).unwrap();
    progress.reset(Edition::Nfm1);
    user_data::save_progress(&path, &progress).unwrap();
    let saved = user_data::load_progress(&path).unwrap();
    assert_eq!(saved.completed(Edition::Nfm1), 0);
    assert_eq!(saved.completed(Edition::Nfm2), 1);
    for invalid in [
        "broken = [",
        "unknown=true",
        "nfm1=255",
        "nfm2=255",
        "nfm1='wrong type'",
    ] {
        std::fs::write(&path, invalid).unwrap();
        assert_eq!(
            user_data::load_progress(&path).unwrap(),
            Progress::default()
        );
        assert_eq!(std::fs::read(&path).unwrap(), Vec::<u8>::new());
        assert_eq!(
            user_data::load_progress(&path).unwrap(),
            Progress::default()
        );
    }
    let mut fresh = user_data::load_progress(&path).unwrap();
    assert!(fresh.win(Edition::Nfm1, 0));
    user_data::save_progress(&path, &fresh).unwrap();
    assert_eq!(user_data::load_progress(&path).unwrap(), fresh);
}

#[test]
fn custom_tracks_require_metadata_for_local_and_shared_loading() {
    let host = tempfile::tempdir().unwrap();
    std::fs::write(
        host.path().join("track.txt"),
        include_str!("../../../assets/stages/1.txt"),
    )
    .unwrap();
    let options = RaceOptions {
        stage: "track.txt".into(),
        directory: Some(host.path().to_owned()),
        ..Default::default()
    };
    let humans = PlayerCount::new(1).unwrap();
    for text in [None, Some(""), Some("music = 0"), Some("music = 33")] {
        if let Some(text) = text {
            std::fs::write(host.path().join("track.toml"), text).unwrap();
        }
        assert!(options.load(humans).is_err());
        assert!(Manifest::pack(&options, humans, options.directory.as_deref()).is_err());
    }
    std::fs::write(host.path().join("track.toml"), "music = 12").unwrap();
    assert!(options.load(humans).is_ok());
    let encoded = Manifest::pack(&options, humans, options.directory.as_deref())
        .unwrap()
        .encode()
        .unwrap();
    let original: toml::Value = toml::from_str(std::str::from_utf8(&encoded).unwrap()).unwrap();
    let mut missing = original.clone();
    missing["sources"]
        .as_table_mut()
        .unwrap()
        .remove("track.toml");
    assert!(Manifest::decode(toml::to_string(&missing).unwrap().as_bytes(), humans).is_err());
    let mut invalid = original;
    let source = &mut invalid["sources"]["track.toml"];
    source["text"] = "music = 99".into();
    source["hash"] = blake3::hash(b"music = 99").to_hex().to_string().into();
    assert!(Manifest::decode(toml::to_string(&invalid).unwrap().as_bytes(), humans).is_err());
}

#[test]
fn external_music_must_exist_and_be_nonempty_and_bounded() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(
        root.path().join("track.txt"),
        include_str!("../../../assets/stages/1.txt"),
    )
    .unwrap();
    std::fs::write(root.path().join("track.toml"), "music = 'song.wav'").unwrap();
    let options = RaceOptions {
        stage: "track.txt".into(),
        directory: Some(root.path().to_owned()),
        ..Default::default()
    };
    let humans = PlayerCount::new(1).unwrap();
    assert!(options.load(humans).is_err());
    assert!(Manifest::pack(&options, humans, Some(root.path())).is_err());
    std::fs::write(root.path().join("song.wav"), []).unwrap();
    assert!(Manifest::pack(&options, humans, Some(root.path())).is_err());
    std::fs::File::create(root.path().join("song.wav"))
        .unwrap()
        .set_len(nfm_content::stage_metadata::MAX_AUDIO_BYTES as u64 + 1)
        .unwrap();
    assert!(Manifest::pack(&options, humans, Some(root.path())).is_err());
}

fn assert_invalid_music_bundles_are_rejected(text: &str, humans: PlayerCount) {
    let mut invalid: toml::Table = text.parse().unwrap();
    let source = &mut invalid["sources"]["music/song.mod.toml"];
    source["text"] = "gain = -1.0".into();
    source["hash"] = blake3::hash(b"gain = -1.0").to_hex().to_string().into();
    assert!(Manifest::decode(toml::to_string(&invalid).unwrap().as_bytes(), humans).is_err());

    let original: toml::Value = toml::from_str(text).unwrap();
    let mut missing = original.clone();
    missing.as_table_mut().unwrap().remove("audio");
    assert!(Manifest::decode(toml::to_string(&missing).unwrap().as_bytes(), humans).is_err());
    let mut corrupted = original.clone();
    corrupted["audio"]["music/song.mod"]["base64"] = "aW52YWxpZA==".into();
    assert!(Manifest::decode(toml::to_string(&corrupted).unwrap().as_bytes(), humans).is_err());
    let mut traversal = original;
    let entry = traversal["audio"]
        .as_table_mut()
        .unwrap()
        .remove("music/song.mod")
        .unwrap();
    traversal["audio"]
        .as_table_mut()
        .unwrap()
        .insert("../song.mod".into(), entry);
    assert!(Manifest::decode(toml::to_string(&traversal).unwrap().as_bytes(), humans).is_err());
}

#[test]
fn experimental_scaling_is_default_and_opt_out_changes_content_agreement() {
    let humans = PlayerCount::new(1).unwrap();
    let mut options: RaceOptions = toml::from_str("").unwrap();
    assert!(options.experimental_scaling);
    let experimental = options.load(humans).unwrap();
    options.experimental_scaling = false;
    let baseline = options.load(humans).unwrap();
    assert_ne!(baseline.fingerprint(), experimental.fingerprint());
    assert!(experimental.experimental_scaling());
    assert!(!baseline.experimental_scaling());
}

#[test]
fn scheduled_roughness_defaults_on_and_is_part_of_content_agreement() {
    let humans = PlayerCount::new(1).unwrap();
    let mut options = RaceOptions::default();
    assert!(options.scheduled_roughness);
    let default = options.load(humans).unwrap();
    assert!(default.scheduled_roughness());
    options.scheduled_roughness = false;
    let baseline = options.load(humans).unwrap();
    assert!(!baseline.scheduled_roughness());
    assert_ne!(default.fingerprint(), baseline.fingerprint());
    options.scheduled_roughness = true;
    let scheduled = options.load(humans).unwrap();
    assert!(scheduled.scheduled_roughness());
    assert_eq!(default.fingerprint(), scheduled.fingerprint());
    options.experimental_scaling = false;
    let independent = options.load(humans).unwrap();
    assert!(independent.scheduled_roughness());
    assert!(!independent.experimental_scaling());
}

#[test]
fn java_bug_fixes_are_independent_shared_and_roundtrip_through_configuration() {
    let defaults: RaceOptions = toml::from_str("").unwrap();
    assert!(defaults.java_bug_fixes);
    let humans = PlayerCount::new(1).unwrap();
    let mut fingerprints = std::collections::HashSet::new();
    for experimental_scaling in [false, true] {
        for java_bug_fixes in [false, true] {
            let options = RaceOptions {
                experimental_scaling,
                java_bug_fixes,
                ..RaceOptions::default()
            };
            let encoded = toml::to_string(&options).unwrap();
            let restored: RaceOptions = toml::from_str(&encoded).unwrap();
            assert_eq!(options, restored);
            let definition = restored.load(humans).unwrap();
            assert_eq!(definition.experimental_scaling(), experimental_scaling);
            assert_eq!(definition.java_bug_fixes(), java_bug_fixes);
            assert!(fingerprints.insert(definition.fingerprint()));
        }
    }
}

fn assert_materialized_hashes(root: &std::path::Path) {
    let hashes: std::collections::BTreeMap<String, String> =
        toml::from_str(&std::fs::read_to_string(root.join("hashes.toml")).unwrap()).unwrap();
    for (key, expected_hash) in hashes {
        let bytes = std::fs::read(root.join(key)).unwrap();
        assert_eq!(blake3::hash(&bytes).to_hex().as_str(), expected_hash);
    }
}

fn custom_car_source() -> String {
    let row = include_str!("../../nfm-sim/tests/fixtures/custom_car.csv")
        .lines()
        .next()
        .unwrap()
        .split(',')
        .collect::<Vec<_>>();
    format!(
        "{}\nstat({})\nphysics({})",
        include_str!("../../../assets/models/2000tornados.rad"),
        row[..5].join(","),
        row[5..21].join(",")
    )
}

#[test]
fn remote_car_sidecars_are_validated_after_their_hash_is_verified() {
    let host = tempfile::tempdir().unwrap();
    std::fs::create_dir(host.path().join("cars")).unwrap();
    std::fs::write(host.path().join("cars/custom.rad"), custom_car_source()).unwrap();
    std::fs::write(
        host.path().join("cars/custom.toml"),
        "[ai.role_weights]\nracer=10",
    )
    .unwrap();
    let options = RaceOptions {
        stage: "practice".into(),
        cars: vec!["cars/custom.rad".into()],
        directory: Some(host.path().to_owned()),
        ..Default::default()
    };
    let humans = PlayerCount::new(1).unwrap();
    let bytes = Manifest::pack(&options, humans, options.directory.as_deref())
        .unwrap()
        .encode()
        .unwrap();
    let mut package: toml::Value = toml::from_str(std::str::from_utf8(&bytes).unwrap()).unwrap();
    let invalid = "[ai.role_weights]\nracer=-1";
    package["sources"]["cars/custom.toml"]["text"] = invalid.into();
    package["sources"]["cars/custom.toml"]["hash"] =
        blake3::hash(invalid.as_bytes()).to_hex().to_string().into();
    assert!(Manifest::decode(toml::to_string(&package).unwrap().as_bytes(), humans).is_err());
}

#[test]
fn wheel_rotation_is_explicit_portable_and_content_addressed() {
    use nfm_sim::legacy_physics::WheelRotation;
    let default: RaceOptions = toml::from_str("").unwrap();
    assert_eq!(
        default.wheel_rotation,
        WheelRotation::CompressionWithStretch
    );
    assert_eq!(
        default
            .load(PlayerCount::new(1).unwrap())
            .unwrap()
            .wheel_rotation(),
        WheelRotation::CompressionWithStretch,
    );
    let mut hashes = std::collections::HashSet::new();
    for choice in [
        WheelRotation::Compression,
        WheelRotation::CompressionWithStretch,
    ] {
        let options = RaceOptions {
            wheel_rotation: choice,
            ..RaceOptions::default()
        };
        let restored: RaceOptions = toml::from_str(&toml::to_string(&options).unwrap()).unwrap();
        assert_eq!(restored, options);
        let definition = restored.load(PlayerCount::new(1).unwrap()).unwrap();
        assert_eq!(definition.wheel_rotation(), choice);
        assert!(hashes.insert(definition.fingerprint()));
    }
}

#[test]
fn removed_motion_rotation_model_remains_unsupported() {
    assert!(toml::from_str::<RaceOptions>("wheel_rotation = \"motion\"").is_err());
}
