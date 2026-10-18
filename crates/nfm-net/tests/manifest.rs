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
