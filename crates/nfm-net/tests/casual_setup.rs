use nfm_content::{RaceOptions, manifest::Manifest};
use nfm_net::casual::{Peer, setup::Setup};
use nfm_sim::player::PlayerSelection;
use nfm_sim::{
    ai::config::{Combat, Goal, Profile},
    definition::CarPaint,
    roster::PlayerCount,
};
use std::{
    net::TcpStream,
    time::{Duration, Instant},
};

#[test]
fn host_distributes_all_settings_and_waits_for_loaded_guests_before_udp_handoff() {
    let humans = PlayerCount::new(3).unwrap();
    let options = options();
    let definition = options.load(humans).unwrap();
    let bytes = Manifest::pack(&options, humans, options.directory.as_deref())
        .unwrap()
        .encode()
        .unwrap();
    let host = Setup::host(
        "127.0.0.1:0".parse().unwrap(),
        None,
        definition.humans(),
        900,
        PlayerSelection::default(),
    )
    .unwrap();
    let invitation = host.local_addr().unwrap();
    let guest1 = Setup::join(invitation, None, None, 901, PlayerSelection::default()).unwrap();
    let guest2 = Setup::join(invitation, None, None, 902, PlayerSelection::default()).unwrap();
    let mut setups = [host, guest1, guest2];
    let deadline = Instant::now() + Duration::from_secs(5);
    while setups[1..].iter().any(|guest| guest.manifest().is_none()) {
        for setup in &mut setups {
            setup.poll().unwrap();
        }
        if setups[0].selections().is_some() {
            setups[0]
                .publish_content(definition.fingerprint(), bytes.clone())
                .unwrap();
            setups[0].provide_definition(definition.clone()).unwrap();
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    for guest in &setups[1..] {
        let received = Manifest::decode(guest.manifest().unwrap(), guest.players().unwrap())
            .unwrap()
            .local_options()
            .unwrap();
        assert_eq!(received, options);
        assert_eq!(
            received.load(humans).unwrap().fingerprint(),
            definition.fingerprint()
        );
    }
    setups[1].provide_definition(definition.clone()).unwrap();
    for _ in 0..5 {
        for setup in &mut setups {
            setup.poll().unwrap();
            assert!(setup.take_peer().unwrap().is_none());
        }
    }
    setups[2].provide_definition(definition).unwrap();
    let mut peers = [None, None, None];
    while peers.iter().any(Option::is_none) {
        for (slot, setup) in setups.iter_mut().enumerate() {
            if peers[slot].is_none() {
                setup.poll().unwrap();
                peers[slot] = setup.take_peer().unwrap();
            }
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    let mut slots = peers.iter().flatten().map(Peer::player).collect::<Vec<_>>();
    slots.sort_unstable();
    assert_eq!(slots, [0, 1, 2]);
    assert!(
        TcpStream::connect_timeout(&invitation, Duration::from_millis(100)).is_err(),
        "setup listener must close after handoff"
    );
    drop(setups);
    while !peers.iter().flatten().all(Peer::started) {
        for peer in peers.iter_mut().flatten() {
            peer.poll().unwrap();
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn options() -> RaceOptions {
    RaceOptions {
        experimental_scaling: true,
        wheel_rotation: nfm_sim::legacy_physics::WheelRotation::Compression,
        scheduled_roughness: true,
        java_bug_fixes: true,
        ambush_spots: None,
        grid: Vec::new(),
        names: Vec::new(),
        stage: "8".into(),
        cars: vec![
            "formula7".into(),
            "king".into(),
            "nimi".into(),
            "radicalone".into(),
            "drmonster".into(),
        ],
        bots: 2,
        ai: vec![
            Profile {
                goals: vec![Goal::Combat(Combat::default())],
                ..Profile::default()
            },
            Profile::default(),
        ],
        paint: vec![CarPaint {
            primary: Some([120, 30, 240]),
            ..CarPaint::default()
        }],
        seed: 123,
        tick_hz: 120,
        ai_planning_interval_ticks: Some(6),
        laps: Some(3),
        repair_limit: nfm_content::RepairLimit::Limited(2),
        directory: None,
    }
}
