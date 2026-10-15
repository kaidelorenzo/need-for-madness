use nfm_net::{
    client::Client,
    config::{MatchConfig, Routing},
    server::Server,
};
use nfm_sim::{
    input::Input,
    race::{Simulation, Track},
    roster::PlayerCount,
};
use std::time::{Duration, Instant};

fn run(count: usize, routing: Routing) -> u64 {
    let players = PlayerCount::new(count).unwrap();
    let config = MatchConfig { players, routing };
    let mut server = Server::with_config("127.0.0.1:0".parse().unwrap(), 123, config).unwrap();
    let mut clients = (0..count)
        .map(|id| {
            Client::connect(server.local_addr().unwrap(), u64::try_from(id + 1).unwrap()).unwrap()
        })
        .collect::<Vec<_>>();
    let start = Instant::now();
    for _ in 0..12 {
        server.poll(start).unwrap();
        for client in &mut clients {
            client.poll().unwrap();
        }
    }
    assert!(server.started());
    assert!(clients.iter().all(Client::started));
    let controls = (0..count)
        .map(|id| Input::from_bits(if id % 2 == 0 { 1 } else { 9 }).unwrap())
        .collect::<Vec<_>>();
    let mut expected = Simulation::with_players(Track::default(), players);
    for frame in 0..100_u64 {
        for (client, &input) in clients.iter_mut().zip(&controls) {
            client.advance(input).unwrap();
        }
        for round in 0..3 {
            server
                .poll(start + Duration::from_millis(frame * 34 + round))
                .unwrap();
            for client in &mut clients {
                client.poll().unwrap();
            }
        }
        expected.step(&controls);
    }
    for round in 0..8 {
        server
            .poll(start + Duration::from_millis(3550 + round * 34))
            .unwrap();
        for client in &mut clients {
            client.poll().unwrap();
        }
    }
    for client in &clients {
        assert_eq!(client.config(), Some(config));
        assert_eq!(client.session().unwrap().snapshot(), expected.snapshot());
        assert_eq!(client.session().unwrap().confirmed_through(), Some(99));
        if count > 1 {
            let stats = client.routing_stats();
            match routing {
                Routing::Direct => {
                    assert!(stats.direct_batches > 0, "direct path was never exercised");
                    assert_eq!(stats.relayed_batches, 0);
                }
                Routing::Relay => {
                    assert!(stats.relayed_batches > 0, "relay path was never exercised");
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
fn direct_peers_reconcile_and_confirm_without_collector_polling() {
    let players = PlayerCount::new(3).unwrap();
    let mut server = Server::with_config(
        "127.0.0.1:0".parse().unwrap(),
        456,
        MatchConfig {
            players,
            routing: Routing::Direct,
        },
    )
    .unwrap();
    let mut clients = (0..3)
        .map(|id| Client::connect(server.local_addr().unwrap(), id + 1).unwrap())
        .collect::<Vec<_>>();
    for _ in 0..12 {
        server.poll(Instant::now()).unwrap();
        for client in &mut clients {
            client.poll().unwrap();
        }
    }
    // Bootstrap is complete. The collector never polls again.
    let mut expected = Simulation::with_players(Track::default(), players);
    for frame in 0..60 {
        let controls = [
            Input::from_bits(if frame % 7 < 3 { 5 } else { 1 }).unwrap(),
            Input::from_bits(9).unwrap(),
            Input::NEUTRAL,
        ];
        for (client, input) in clients.iter_mut().zip(controls) {
            client.advance(input).unwrap();
        }
        expected.step(controls);
        // Delay delivery to force prediction and automatic rollback.
        if frame % 5 == 4 {
            for client in clients.iter_mut().rev() {
                client.poll().unwrap();
            }
        }
    }
    for client in &mut clients {
        client.poll().unwrap();
        let session = client.session().unwrap();
        assert_eq!(session.confirmed_through(), Some(59));
        assert_eq!(session.snapshot(), expected.snapshot());
        assert!(session.rollbacks > 0);
    }
    assert_eq!(server.frame(), 0);
}
