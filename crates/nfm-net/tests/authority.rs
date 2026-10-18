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
