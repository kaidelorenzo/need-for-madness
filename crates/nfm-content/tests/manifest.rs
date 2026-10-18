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
