mod common;
use nfm_content::{RaceOptions, manifest::Manifest};
use nfm_net::{
    casual::{Peer, setup::Setup},
    client::Client,
    config::{MatchConfig, Routing},
    server::Server,
};
use nfm_sim::{
    definition::CarPaint, input::Input, player::PlayerSelection, race::PlayerId,
    roster::PlayerCount,
};
use std::time::{Duration, Instant};

fn selection(index: u8) -> PlayerSelection {
    PlayerSelection {
        nickname: Some(format!("Driver {index}")),
        car: Some("king".into()),
        paint: Some(CarPaint {
            primary: Some([index * 40, 100, 220]),
            secondary: Some([240, 50, index * 30]),
        }),
    }
}
fn options() -> RaceOptions {
    RaceOptions {
        stage: "practice".into(),
        bots: 1,
        tick_hz: 120,
        ..RaceOptions::default()
    }
}
fn pause(deadline: Instant) {
    assert!(
        Instant::now() < deadline,
        "player selection startup timed out"
    );
    std::thread::sleep(Duration::from_millis(1));
}
#[test]
fn authoritative_roster_collects_choices_before_loading_and_runs_both_routes() {
    for routing in [Routing::Direct, Routing::Relay] {
        let options = options();
        let humans = PlayerCount::new(2).unwrap();
        let base = options.load(humans).unwrap();
        let bytes = Manifest::from_options(&options, humans)
            .unwrap()
            .encode()
            .unwrap();
        let mut server = Server::with_manifest(
            "127.0.0.1:0".parse().unwrap(),
            800,
            MatchConfig {
                players: humans,
                routing,
                ..MatchConfig::default()
            },
            &base,
            bytes,
        )
        .unwrap();
        server.collect_selections();
        let address = server.local_addr().unwrap();
        let choices = [selection(1), selection(2)];
        let mut clients = [
            Client::join_with_selection(address, 101, choices[0].clone()).unwrap(),
            Client::join_with_selection(address, 102, choices[1].clone()).unwrap(),
        ];
        let deadline = Instant::now() + Duration::from_secs(10);
        let players = loop {
            common::pump(&mut server, &mut clients);
            if let Some(players) = server.selections() {
                break players;
            }
            pause(deadline);
        };
        assert!(clients.iter().all(|client| client.config().is_none()));
        let selected = options.with_players(&players).unwrap();
        let expected = selected.load(humans).unwrap();
        server
            .publish_content(
                (*expected).clone(),
                Manifest::from_options(&selected, humans)
                    .unwrap()
                    .encode()
                    .unwrap(),
            )
            .unwrap();
        while clients.iter().any(|client| client.manifest().is_none()) {
            common::pump(&mut server, &mut clients);
            pause(deadline);
        }
        for (client, choice) in clients.iter_mut().zip(&choices) {
            let received = Manifest::decode(client.manifest().unwrap(), humans)
                .unwrap()
                .local_options(None)
                .unwrap();
            let slot = usize::from(client.player().unwrap());
            assert_eq!(
                received.names[slot],
                choice.nickname.as_ref().unwrap().as_str()
            );
            assert_eq!(received.cars[slot], "king");
            assert_eq!(received.paint[slot], choice.paint.unwrap());
            assert_eq!(received.cars[2], "2000tornados");
            assert_eq!(received.names[2], "Bot 1");
            let definition = received.load(humans).unwrap();
            assert_eq!(definition.fingerprint(), expected.fingerprint());
            client.provide_definition(definition).unwrap();
        }
        common::synchronize(&mut server, &mut clients);
        common::drive(
            &mut clients,
            30,
            |_, _| Input::from_bits(Input::UP).unwrap(),
            |clients, now| common::pump_at(&mut server, clients, now),
        );
        assert_eq!(
            clients[0].session().unwrap().confirmed_snapshot(30),
            clients[1].session().unwrap().confirmed_snapshot(30)
        );
    }
}
#[test]
fn casual_host_collects_three_players_and_hands_off_the_final_roster() {
    let choices = [selection(1), selection(2), selection(3)];
    let humans = PlayerCount::new(3).unwrap();
    let host = Setup::selecting_host(
        "127.0.0.1:0".parse().unwrap(),
        None,
        humans,
        501,
        choices[0].clone(),
    )
    .unwrap();
    let address = host.local_addr().unwrap();
    let mut guest1 = Setup::join(address, None, None, 502).unwrap();
    guest1.select(choices[1].clone()).unwrap();
    let mut guest2 = Setup::join(address, None, None, 503).unwrap();
    guest2.select(choices[2].clone()).unwrap();
    let mut setups = [host, guest1, guest2];
    let deadline = Instant::now() + Duration::from_secs(10);
    let players = loop {
        for setup in &mut setups {
            setup.poll().unwrap();
        }
        if let Some(players) = setups[0].selections() {
            break players;
        }
        pause(deadline);
    };
    assert!(setups.iter().all(|setup| setup.manifest().is_none()));
    let selected = options().with_players(&players).unwrap();
    let definition = selected.load(humans).unwrap();
    let bytes = Manifest::from_options(&selected, humans)
        .unwrap()
        .encode()
        .unwrap();
    setups[0]
        .publish_content(definition.fingerprint(), bytes)
        .unwrap();
    setups[0].provide_definition(definition.clone()).unwrap();
    let mut loaded = [true, false, false];
    let mut peers = [None, None, None];
    while peers.iter().any(Option::is_none) {
        for (slot, setup) in setups.iter_mut().enumerate() {
            if peers[slot].is_some() {
                continue;
            }
            setup.poll().unwrap();
            if !loaded[slot]
                && let Some(bytes) = setup.manifest()
            {
                let received = Manifest::decode(bytes, humans)
                    .unwrap()
                    .local_options(None)
                    .unwrap();
                let player = setup.player().unwrap();
                assert_eq!(
                    received.names[usize::from(player)],
                    choices[slot].nickname.as_ref().unwrap().as_str()
                );
                let content = received.load(humans).unwrap();
                assert_eq!(content.fingerprint(), definition.fingerprint());
                assert_eq!(
                    content.paint(PlayerId(player)),
                    choices[slot].paint.unwrap()
                );
                setup.provide_definition(content).unwrap();
                loaded[slot] = true;
            }
            peers[slot] = setup.take_peer().unwrap();
        }
        pause(deadline);
    }
    while !peers.iter().flatten().all(Peer::started) {
        for peer in peers.iter_mut().flatten() {
            peer.poll().unwrap();
        }
        pause(deadline);
    }
    assert!(peers.iter().flatten().all(Peer::started));
}
