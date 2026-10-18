mod common;
use nfm_content::RaceOptions;
use nfm_net::{client::Client, config::Routing, server::Server};
use nfm_sim::{definition::RaceDefinition, input::Input, race::Simulation, roster::PlayerCount};
use std::{sync::Arc, time::Instant};
fn definition(options: &RaceOptions, count: usize) -> Arc<RaceDefinition> {
    options.load(PlayerCount::new(count).unwrap()).unwrap()
}
#[test]
fn mismatched_stage_roster_seed_or_rules_never_start_the_race() {
    let base = RaceOptions {
        cars: vec!["formula7".into(), "king".into()],
        ..RaceOptions::default()
    };
    let expected = definition(&base, 2);
    for bad in [
        RaceOptions {
            paint: vec![nfm_sim::definition::CarPaint {
                primary: Some([255, 0, 0]),
                ..Default::default()
            }],
            ..base.clone()
        },
        RaceOptions {
            bots: 1,
            cars: vec!["formula7".into()],
            ..base.clone()
        },
        RaceOptions {
            stage: "2".into(),
            ..base.clone()
        },
        RaceOptions {
            tick_hz: 60,
            ..base.clone()
        },
        RaceOptions {
            seed: 77,
            ..base.clone()
        },
        RaceOptions {
            cars: vec!["king".into(), "formula7".into()],
            ..base.clone()
        },
        RaceOptions {
            repair_limit: nfm_content::RepairLimit::Limited(1),
            ..base.clone()
        },
    ] {
        let mut server = Server::with_definition(
            "127.0.0.1:0".parse().unwrap(),
            555,
            Routing::Relay,
            &expected,
        )
        .unwrap();
        let address = server.local_addr().unwrap();
        let mut good = Client::with_definition(address, 10, expected.clone()).unwrap();
        let mut bad = Client::with_definition(address, 20, definition(&bad, 2)).unwrap();
        let mut mismatch = false;
        for _ in 0..12 {
            server.poll(Instant::now()).unwrap();
            good.poll().unwrap();
            if let Err(error) = bad.poll() {
                assert!(error.to_string().contains("content mismatch"));
                mismatch = true;
                break;
            }
        }
        assert!(mismatch);
        assert!(!server.started());
        assert!(!good.started());
    }
}
#[test]
fn original_track_mixed_cars_and_seed_converge_on_both_routes() {
    for tick_hz in [30, 120] {
        assert_routes_converge(tick_hz);
    }
}
fn assert_routes_converge(tick_hz: u32) {
    let options = RaceOptions {
        cars: vec!["formula7".into(), "king".into()],
        paint: vec![
            nfm_sim::definition::CarPaint {
                primary: Some([255, 0, 0]),
                secondary: None,
            },
            nfm_sim::definition::CarPaint {
                primary: None,
                secondary: Some([0, 255, 0]),
            },
        ],
        seed: 123,
        tick_hz,
        ..RaceOptions::default()
    };
    let definition = definition(&options, 2);
    let mut digests = Vec::new();
    for route in [Routing::Direct, Routing::Relay] {
        let mut server =
            Server::with_definition("127.0.0.1:0".parse().unwrap(), 556, route, &definition)
                .unwrap();
        let address = server.local_addr().unwrap();
        let mut clients = [
            Client::with_definition(address, 10, definition.clone()).unwrap(),
            Client::with_definition(address, 20, definition.clone()).unwrap(),
        ];
        common::synchronize(&mut server, &mut clients);
        let controls = |frame, player| {
            Input::from_bits(if player == 0 || frame * 30 < 100 * tick_hz {
                1
            } else {
                9
            })
            .unwrap()
        };
        let mut reference = Simulation::from_definition(&definition);
        for frame in 0..tick_hz * 6 {
            reference.step([controls(frame, 0), controls(frame, 1)]);
        }
        common::drive(&mut clients, tick_hz * 6, controls, |clients, now| {
            common::pump_at(&mut server, clients, now);
        });
        for client in &clients {
            assert_eq!(
                client
                    .session()
                    .unwrap()
                    .confirmed_snapshot(tick_hz * 6)
                    .unwrap(),
                reference.snapshot()
            );
        }
        digests.push(reference.snapshot().digest());
    }
    assert_eq!(digests[0], digests[1]);
}
#[test]
fn a_single_car_selection_expands_after_roster_negotiation() {
    let selection = RaceOptions::default().selection().unwrap();
    let definition = Arc::new(selection.for_humans(PlayerCount::new(3).unwrap()).unwrap());
    let mut server = Server::with_definition(
        "127.0.0.1:0".parse().unwrap(),
        557,
        Routing::Relay,
        &definition,
    )
    .unwrap();
    let mut clients = (0..3)
        .map(|id| {
            Client::with_definition(server.local_addr().unwrap(), id + 1, selection.clone())
                .unwrap()
        })
        .collect::<Vec<_>>();
    common::synchronize(&mut server, &mut clients);
    assert!(clients.iter().all(Client::started));
    assert!(
        clients
            .iter()
            .all(|client| client.session().unwrap().snapshot().cars.len() == 3)
    );
}

#[test]
fn bots_need_no_peers_and_recompute_after_late_human_inputs() {
    for route in [Routing::Direct, Routing::Relay] {
        let options = RaceOptions {
            bots: 2,
            ai: vec![
                nfm_sim::ai::config::Profile {
                    goals: vec![
                        nfm_sim::ai::config::Goal::Repair(nfm_sim::ai::config::Repair::default()),
                        nfm_sim::ai::config::Goal::Combat(nfm_sim::ai::config::Combat::default()),
                        nfm_sim::ai::config::Goal::Race(nfm_sim::ai::config::Racing::default()),
                    ],
                    ..nfm_sim::ai::config::Profile::default()
                },
                nfm_sim::ai::config::Profile::default(),
            ],
            ..RaceOptions::default()
        };
        let selection = options.selection().unwrap();
        let definition = options.load(PlayerCount::new(2).unwrap()).unwrap();
        let mut server =
            Server::with_definition("127.0.0.1:0".parse().unwrap(), 558, route, &definition)
                .unwrap();
        let mut clients = (0..2)
            .map(|id| {
                Client::with_definition(server.local_addr().unwrap(), id + 1, selection.clone())
                    .unwrap()
            })
            .collect::<Vec<_>>();
        common::synchronize(&mut server, &mut clients);
        assert_eq!(server.config().players.get(), 2);
        let controls = |frame, player| {
            Input::from_bits(if (frame / 7 + u32::try_from(player).unwrap()) % 2 == 0 {
                1
            } else {
                9
            })
            .unwrap()
        };
        let mut reference = Simulation::from_definition(&definition);
        for frame in 0..180 {
            reference.step([controls(frame, 0), controls(frame, 1)]);
        }
        let mut round = 0;
        common::drive(&mut clients, 180, controls, |clients, now| {
            round += 1;
            if round % 5 == 0 {
                common::pump_at(&mut server, clients, now);
            }
        });
        for client in clients {
            let session = client.session().unwrap();
            assert_eq!(
                session.confirmed_snapshot(180).unwrap(),
                reference.snapshot()
            );
            assert_eq!(session.snapshot().cars.len(), 4);
            assert!(session.rollbacks() > 0);
        }
    }
}

#[test]
fn mismatched_ai_settings_are_rejected_before_startup() {
    let expected = RaceOptions {
        bots: 1,
        ..RaceOptions::default()
    }
    .load(PlayerCount::new(2).unwrap())
    .unwrap();
    let mut profile = nfm_sim::ai::config::Profile::default();
    profile.goals.reverse();
    let bad = RaceOptions {
        bots: 1,
        ai: vec![profile],
        ..RaceOptions::default()
    }
    .selection()
    .unwrap();
    let mut server = Server::with_definition(
        "127.0.0.1:0".parse().unwrap(),
        559,
        Routing::Relay,
        &expected,
    )
    .unwrap();
    let mut client = Client::with_definition(server.local_addr().unwrap(), 1, bad).unwrap();
    let mut rejected = false;
    for _ in 0..12 {
        server.poll(Instant::now()).unwrap();
        if let Err(error) = client.poll() {
            assert!(matches!(error, nfm_net::Error::ContentMismatch));
            rejected = true;
            break;
        }
    }
    assert!(rejected);
    assert!(!server.started());
}

#[test]
fn joining_clients_load_server_settings_before_ready_and_converge_on_both_routes() {
    use nfm_content::{RepairLimit, manifest::Manifest};
    use nfm_net::config::MatchConfig;
    use nfm_sim::{ai::config::Profile, definition::CarPaint};
    for routing in [Routing::Direct, Routing::Relay] {
        let humans = PlayerCount::new(2).unwrap();
        let options = RaceOptions {
            stage: "8".into(),
            cars: vec![
                "formula7".into(),
                "king".into(),
                "2000tornados".into(),
                "nimi".into(),
            ],
            bots: 2,
            ai: vec![Profile::default(), Profile::default()],
            seed: 456,
            tick_hz: 120,
            laps: Some(3),
            repair_limit: RepairLimit::Limited(2),
            paint: vec![CarPaint {
                primary: Some([240, 30, 80]),
                secondary: Some([10, 20, 30]),
            }],
            ..RaceOptions::default()
        };
        let expected = options.load(humans).unwrap();
        let bytes = Manifest::from_options(&options, humans)
            .unwrap()
            .encode()
            .unwrap();
        assert!(bytes.len() > 1024, "exercise multiple datagrams");
        let mut server = Server::with_manifest(
            "127.0.0.1:0".parse().unwrap(),
            559,
            MatchConfig {
                players: humans,
                routing,
                ..MatchConfig::default()
            },
            &expected,
            bytes,
        )
        .unwrap();
        let mut clients = [
            Client::join(server.local_addr().unwrap(), 10).unwrap(),
            Client::join(server.local_addr().unwrap(), 20).unwrap(),
        ];
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        while clients.iter().any(|client| client.manifest().is_none()) {
            common::pump(&mut server, &mut clients);
            assert!(Instant::now() < deadline, "settings transfer timed out");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(
            !server.started(),
            "receiving settings must not acknowledge content"
        );
        assert!(clients.iter().all(|client| client.session().is_none()));
        let wrong = RaceOptions::default().load(humans).unwrap();
        assert!(clients[0].provide_definition(wrong).is_err());
        for client in &mut clients {
            let selected =
                Manifest::decode(client.manifest().unwrap(), client.config().unwrap().players)
                    .unwrap()
                    .local_options(None)
                    .unwrap();
            assert_eq!(selected, options);
            client
                .provide_definition(selected.load(humans).unwrap())
                .unwrap();
        }
        common::synchronize(&mut server, &mut clients);
        let controls = |_, _| Input::from_bits(1).unwrap();
        common::drive(&mut clients, 120, controls, |clients, now| {
            common::pump_at(&mut server, clients, now);
        });
        let mut reference = Simulation::from_definition(&expected);
        for _ in 0..120 {
            reference.step([controls(0, 0), controls(0, 1)]);
        }
        for client in &clients {
            assert_eq!(
                client
                    .session()
                    .unwrap()
                    .confirmed_snapshot(120)
                    .unwrap()
                    .digest(),
                reference.snapshot().digest()
            );
        }
    }
}

#[test]
fn settings_download_recovers_lost_requests_and_reordered_duplicate_udp_parts() {
    use nfm_net::{
        config::MatchConfig,
        protocol::{MAX_PACKET, PAYLOAD_BYTES, Packet},
    };
    use std::{net::UdpSocket, time::Duration};
    let humans = PlayerCount::new(1).unwrap();
    let definition = RaceDefinition::practice(humans);
    // Transport treats settings as opaque bytes; decoding belongs to nfm-content.
    let bytes = (0..PAYLOAD_BYTES * 4 + 41)
        .map(|i| u8::try_from(i % 251).unwrap())
        .collect::<Vec<_>>();
    let mut server = Server::with_manifest(
        "127.0.0.1:0".parse().unwrap(),
        560,
        MatchConfig {
            players: humans,
            ..MatchConfig::default()
        },
        &definition,
        bytes.clone(),
    )
    .unwrap();
    let upstream = server.local_addr().unwrap();
    let proxy = UdpSocket::bind("127.0.0.1:0").unwrap();
    proxy.set_nonblocking(true).unwrap();
    let mut client = Client::join(proxy.local_addr().unwrap(), 42).unwrap();
    let mut client_address = None;
    let mut dropped_request = false;
    let mut dropped_part = false;
    let mut now = Instant::now();
    let mut buffer = [0; MAX_PACKET + 1];
    for _ in 0..100 {
        client.poll_at(now).unwrap();
        let mut replies = Vec::new();
        while let Ok((len, source)) = proxy.recv_from(&mut buffer) {
            let packet = Packet::decode(&buffer[..len]).unwrap();
            if source == upstream {
                if matches!(packet, Packet::ManifestPart { .. }) && !dropped_part {
                    dropped_part = true;
                    continue;
                }
                replies.push(buffer[..len].to_vec());
            } else {
                client_address = Some(source);
                if matches!(packet, Packet::ManifestRequest { .. }) && !dropped_request {
                    dropped_request = true;
                    continue;
                }
                proxy.send_to(&buffer[..len], upstream).unwrap();
            }
        }
        if let Some(address) = client_address {
            for reply in replies.into_iter().rev() {
                proxy.send_to(&reply, address).unwrap();
                proxy.send_to(&reply, address).unwrap();
            }
        }
        server.poll(now).unwrap();
        if let Some(received) = client.manifest() {
            assert_eq!(received, bytes);
            assert!(dropped_request && dropped_part);
            assert!(!server.started());
            return;
        }
        now += Duration::from_millis(125);
    }
    panic!("manifest did not recover packet faults");
}

#[test]
fn settings_join_rejects_hosts_without_a_manifest_instead_of_using_a_local_race() {
    let mut server = Server::bind("127.0.0.1:0".parse().unwrap(), 561).unwrap();
    let mut client = Client::join(server.local_addr().unwrap(), 42).unwrap();
    client.poll().unwrap();
    server.poll(Instant::now()).unwrap();
    assert!(matches!(
        client.poll(),
        Err(nfm_net::Error::InvalidManifest)
    ));
    assert!(!server.started());
    assert!(client.session().is_none());
}
