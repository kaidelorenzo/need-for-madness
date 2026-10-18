mod common;
use nfm_net::{client::Client, server::Server};
use nfm_sim::{input::Input, race::Simulation};
use std::time::{Duration, Instant};

fn late_proposal(accepted: bool) {
    let mut server = Server::bind("127.0.0.1:0".parse().unwrap(), 900).unwrap();
    let mut clients = [
        Client::connect(server.local_addr().unwrap(), 10).unwrap(),
        Client::connect(server.local_addr().unwrap(), 20).unwrap(),
    ];
    common::synchronize(&mut server, &mut clients);
    let now = Instant::now();
    let up = Input::from_bits(Input::UP).unwrap();
    for _ in 0..8 {
        clients[0].advance(up).unwrap();
        server.poll(now).unwrap();
    }
    // The second client has not sampled tick zero or polled the authority clock.
    // Its input really travels through UDP after the chosen server deadline.
    let arrived = now + Duration::from_millis(if accepted { 166 } else { 250 });
    server.poll(arrived).unwrap();
    clients[1].advance(up).unwrap();
    server.poll(arrived).unwrap();
    let finalized = now + Duration::from_millis(500);
    server.poll(finalized).unwrap();

    let remote = if accepted { up } else { Input::NEUTRAL };
    let mut reference = Simulation::default();
    for _ in 0..10 {
        reference.step([up, remote]);
    }
    assert_eq!(server.snapshot().unwrap(), reference.snapshot());
    for client in &mut clients {
        client.poll().unwrap();
        for _ in 0..3 {
            client.advance(Input::NEUTRAL).unwrap();
            if client
                .session()
                .unwrap()
                .official_snapshot()
                .is_some_and(|snapshot| snapshot.frame == 9)
            {
                break;
            }
        }
        let official = client.session().unwrap().official_snapshot().unwrap();
        let mut reference = Simulation::default();
        for _ in 0..official.frame {
            reference.step([up, remote]);
        }
        assert_eq!(*official, reference.snapshot());
        assert!(client.session().unwrap().rollbacks() > 0);
    }
    assert_eq!(clients[1].rejected_inputs() > 0, !accepted);
}

#[test]
fn late_input_inside_the_window_reconciles_actual_physics() {
    late_proposal(true);
}

#[test]
fn finalized_synthetic_inputs_replace_rejected_local_predictions() {
    late_proposal(false);
}

#[test]
fn winner_freezes_the_world_and_only_verified_results_stop_proposals() {
    use nfm_net::config::Routing;
    use nfm_sim::{
        definition::RaceDefinition,
        race::{Axis, Checkpoint},
        roster::PlayerCount,
    };
    use std::sync::Arc;
    let base = RaceDefinition::practice(PlayerCount::default());
    let mut track = base.track().clone();
    track.checkpoints = vec![Checkpoint {
        x: -300,
        y: 250,
        z: 0,
        axis: Axis::Z,
    }];
    track.laps = 1;
    let definition = Arc::new(RaceDefinition::new(track, base.cars().to_vec(), 0).unwrap());
    let mut server = Server::with_definition(
        "127.0.0.1:0".parse().unwrap(),
        901,
        Routing::Relay,
        &definition,
    )
    .unwrap();
    let mut clients = [
        Client::with_definition(server.local_addr().unwrap(), 10, definition.clone()).unwrap(),
        Client::with_definition(server.local_addr().unwrap(), 20, definition.clone()).unwrap(),
    ];
    common::synchronize(&mut server, &mut clients);
    let now = Instant::now();
    for client in &mut clients {
        client.advance_at(Input::NEUTRAL, now).unwrap();
        let session = client.session().unwrap();
        assert!(session.snapshot().race.outcome.is_finished());
        assert!(
            !session.is_finished(),
            "a predicted result must not stop controls"
        );
    }
    server.poll(now).unwrap();
    let mut reference = Simulation::from_definition(&definition);
    reference.step([Input::NEUTRAL; 2]);
    let finished = reference.snapshot();
    assert!(finished.race.outcome.is_finished());
    for round in 1..=30 {
        let time = now + Duration::from_millis(round * 50);
        common::pump_at(&mut server, &mut clients, time);
        for client in &mut clients {
            client
                .advance_at(Input::from_bits(31).unwrap(), time)
                .unwrap();
        }
    }
    let server_state = server.snapshot().unwrap();
    assert_eq!(server_state.cars, finished.cars);
    assert_eq!(server_state.random, finished.random);
    for client in &clients {
        let session = client.session().unwrap();
        assert!(session.is_finished());
        assert_eq!(session.snapshot().cars, finished.cars);
        assert_eq!(session.official_snapshot().unwrap().cars, finished.cars);
    }
}
