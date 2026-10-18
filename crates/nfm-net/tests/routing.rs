mod common;
use nfm_net::{
    client::Client,
    config::{MatchConfig, Routing},
    server::Server,
};
use nfm_sim::player::PlayerSelection;
use nfm_sim::{
    input::Input,
    race::{Simulation, Track},
    roster::PlayerCount,
};
fn controls(frame: u32, player: usize) -> Input {
    Input::from_bits(
        if (frame / 7 + u32::try_from(player).unwrap()).is_multiple_of(2) {
            1
        } else {
            9
        },
    )
    .unwrap()
}
fn run(count: usize, routing: Routing) -> u64 {
    let players = PlayerCount::new(count).unwrap();
    let config = MatchConfig {
        players,
        routing,
        ..MatchConfig::default()
    };
    let mut server = Server::bind("127.0.0.1:0".parse().unwrap(), 123, config).unwrap();
    let mut clients = (0..count)
        .map(|id| {
            Client::join(
                server.local_addr().unwrap(),
                u64::try_from(id + 1).unwrap(),
                PlayerSelection::default(),
            )
            .unwrap()
        })
        .collect::<Vec<_>>();
    common::synchronize(&mut server, &mut clients);
    let mut expected = Simulation::with_players(Track::default(), players);
    for frame in 0..100 {
        expected.step((0..count).map(|id| controls(frame, id)).collect::<Vec<_>>());
    }
    common::drive(&mut clients, 100, controls, |clients, now| {
        common::pump_at(&mut server, clients, now);
    });
    for client in &clients {
        assert_eq!(client.config(), Some(config));
        assert_eq!(
            client.session().unwrap().confirmed_snapshot(100).unwrap(),
            expected.snapshot()
        );
        if count > 1 {
            let stats = client.routing_stats();
            match routing {
                Routing::Direct => {
                    assert!(stats.direct_batches > 0);
                    assert_eq!(stats.relayed_batches, 0);
                }
                Routing::Relay => {
                    assert!(stats.relayed_batches > 0);
                    assert_eq!(stats.direct_batches, 0);
                }
            }
        }
    }
    expected.snapshot().digest()
}
#[test]
fn direct_mesh_and_server_relay_produce_identical_races() {
    for count in [1, 3, 4, 8] {
        assert_eq!(run(count, Routing::Direct), run(count, Routing::Relay));
    }
}
#[test]
fn direct_hints_cannot_finalize_without_the_authority() {
    let players = PlayerCount::new(3).unwrap();
    let mut server = Server::bind(
        "127.0.0.1:0".parse().unwrap(),
        456,
        MatchConfig {
            players,
            routing: Routing::Direct,
            ..MatchConfig::default()
        },
    )
    .unwrap();
    let mut clients = (0..3)
        .map(|id| {
            Client::join(
                server.local_addr().unwrap(),
                id + 1,
                PlayerSelection::default(),
            )
            .unwrap()
        })
        .collect::<Vec<_>>();
    common::synchronize(&mut server, &mut clients);
    drop(server);
    for _ in 0..40 {
        for client in &mut clients {
            client.advance(Input::from_bits(1).unwrap()).unwrap();
        }
        for client in &mut clients {
            client.poll().unwrap();
        }
    }
    for client in clients {
        let session = client.session().unwrap();
        assert_eq!(
            session.frame(),
            u32::try_from(nfm_net::config::prediction_window(30)).unwrap()
        );
        assert_eq!(session.confirmed_through(), None);
        assert!(
            session
                .official_snapshot()
                .is_none_or(|snapshot| snapshot.frame == 0)
        );
    }
}

#[test]
fn discovery_spans_multiple_query_batches_for_a_large_roster() {
    let players = PlayerCount::new(40).unwrap();
    let mut server = Server::bind(
        "127.0.0.1:0".parse().unwrap(),
        789,
        MatchConfig {
            players,
            routing: Routing::Direct,
            ..MatchConfig::default()
        },
    )
    .unwrap();
    let mut clients = (0..players.get())
        .map(|id| {
            Client::join(
                server.local_addr().unwrap(),
                u64::try_from(id + 1).unwrap(),
                PlayerSelection::default(),
            )
            .unwrap()
        })
        .collect::<Vec<_>>();
    common::synchronize(&mut server, &mut clients);
    let mut slots = clients
        .iter()
        .map(|client| client.player().unwrap())
        .collect::<Vec<_>>();
    slots.sort_unstable();
    assert_eq!(slots, (0..40).collect::<Vec<u8>>());
    for client in clients {
        assert_eq!(
            client.session().unwrap().snapshot().cars.len(),
            players.get()
        );
    }
}
