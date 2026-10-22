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
        tick_hz: 120,
        seed: u64::MAX,
        laps: Some(3),
        repair_limit: RepairLimit::Limited(2),
        directory: None,
    };
    let encoded = Manifest::from_options(&options, humans)
        .unwrap()
        .encode()
        .unwrap();
    let received = Manifest::decode(&encoded, humans)
        .unwrap()
        .local_options(None)
        .unwrap();
    assert_eq!(received, options);
    assert_eq!(
        received.load(humans).unwrap().fingerprint(),
        options.load(humans).unwrap().fingerprint()
    );
    let mut invalid = options;
    invalid.grid.pop();
    assert!(Manifest::from_options(&invalid, humans).is_err());
    assert!(invalid.load(humans).is_err());
}
#[test]
fn host_paths_are_replaced_with_portable_keys_and_client_owned_roots() {
    let humans = PlayerCount::new(1).unwrap();
    let root = std::env::temp_dir().join("nfm-manifest-host");
    let local_root = std::env::temp_dir().join("nfm-manifest-client");
    let options = RaceOptions {
        directory: Some(root.clone()),
        stage: root.join("custom/track.txt").to_str().unwrap().into(),
        cars: vec![root.join("custom/car.rad").to_str().unwrap().into()],
        ..RaceOptions::default()
    };
    let bytes = Manifest::from_options(&options, humans)
        .unwrap()
        .encode()
        .unwrap();
    assert!(
        !std::str::from_utf8(&bytes)
            .unwrap()
            .contains("nfm-manifest-host")
    );
    let decoded = Manifest::decode(&bytes, humans).unwrap();
    assert!(decoded.local_options(None).is_err());
    let local = decoded.local_options(Some(local_root.clone())).unwrap();
    assert_eq!(local.stage, "custom/track.txt");
    assert_eq!(local.cars, ["custom/car.rad"]);
    assert_eq!(local.directory, Some(local_root));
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
        "laps = 0",
        "bots = 0\nai = [{}]",
        "paint = [{}, {}, {}]",
        "unknown = true",
    ] {
        assert!(
            Manifest::decode(source.as_bytes(), humans).is_err(),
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
        "music = 'music/song.mod'",
    )
    .unwrap();
    let row = include_str!("../../nfm-sim/tests/fixtures/custom_car.csv")
        .lines()
        .next()
        .unwrap()
        .split(',')
        .collect::<Vec<_>>();
    let car = format!(
        "{}\nstat({})\nphysics({})",
        include_str!("../../../assets/models/2000tornados.rad"),
        row[..5].join(","),
        row[5..21].join(",")
    );
    std::fs::write(host.path().join("cars/custom.rad"), car).unwrap();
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
    drop(host);
    let cache = tempfile::tempdir().unwrap();
    let remote = Manifest::decode(&bytes, humans)
        .unwrap()
        .materialize_in(cache.path())
        .unwrap();
    assert_eq!(remote.load(humans).unwrap().fingerprint(), expected);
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
    std::fs::write(&path, "broken = [").unwrap();
    assert!(user_data::load_progress(&path).is_err());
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
