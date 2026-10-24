mod common;
use nfm_net::{client::Client, server::Server};
use nfm_sim::player::PlayerSelection;
use nfm_sim::{input::Input, race::Simulation};
use std::time::{Duration, Instant};

fn advance_pair(
    server: &mut Server,
    clients: &mut [Client; 2],
    inputs: [Input; 2],
    now: &mut Instant,
) {
    let previous = clients.each_ref().map(|c| c.session().unwrap().frame());
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        for ((client, input), frame) in clients.iter_mut().zip(inputs).zip(previous) {
            if client.session().unwrap().frame() == frame {
                client.advance_at(input, *now).unwrap();
            }
        }
        common::pump_at(server, clients, *now);
        if clients
            .iter()
            .zip(previous)
            .all(|(c, frame)| c.session().unwrap().frame() > frame && c.pending_inputs() == 0)
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "clients did not advance the chosen input tick"
        );
        std::thread::yield_now();
    }
    let hz = clients[0].session().unwrap().tick_hz();
    *now += Duration::from_nanos(1_000_000_000_u64.div_ceil(u64::from(hz)));
}

fn restart_match(
    finish: bool,
    routing: nfm_net::config::Routing,
) -> (Server, [Client; 2], nfm_sim::race::Snapshot) {
    use nfm_sim::{
        definition::RaceDefinition,
        race::{Axis, Checkpoint},
        roster::PlayerCount,
    };
    use std::sync::Arc;
    let base = RaceDefinition::practice(PlayerCount::default());
    let mut track = base.track().clone();
    if finish {
        track.checkpoints = vec![Checkpoint {
            x: -300,
            y: 250,
            z: 0,
            axis: Axis::Z,
        }];
        track.laps = 1;
    }
    let definition = Arc::new(RaceDefinition::new(track, base.cars().to_vec(), 0).unwrap());
    let initial = Simulation::from_definition(&definition).snapshot();
    let mut server = Server::bind(
        "127.0.0.1:0".parse().unwrap(),
        902,
        nfm_net::config::MatchConfig {
            players: definition.humans(),
            routing,
            ..Default::default()
        },
    )
    .unwrap();
    let mut clients = [
        Client::join(server.local_addr().unwrap(), 10, PlayerSelection::default()).unwrap(),
        Client::join(server.local_addr().unwrap(), 20, PlayerSelection::default()).unwrap(),
    ];
    common::synchronize_content(&mut server, &mut clients, &definition);
    (server, clients, initial)
}

#[test]
fn unanimous_authoritative_restarts_work_mid_race_and_after_a_winner() {
    use nfm_net::{config::Routing, session::SessionView};
    for routing in [Routing::Direct, Routing::Relay] {
        for finish in [false, true] {
            let (mut server, mut clients, initial) = restart_match(finish, routing);
            let mut now = Instant::now();
            for _ in 0..30 {
                advance_pair(&mut server, &mut clients, [Input::NEUTRAL; 2], &mut now);
            }
            assert_eq!(
                server.snapshot().unwrap().race.outcome.is_finished(),
                finish
            );
            for _ in 0..20 {
                advance_pair(
                    &mut server,
                    &mut clients,
                    [Input::NEUTRAL.with_restart(0), Input::NEUTRAL],
                    &mut now,
                );
            }
            let waiting = server.snapshot().unwrap();
            assert_eq!(waiting.race.restart.round, 0);
            assert_eq!(waiting.race.restart.votes.len(), 1);
            let deadline = Instant::now() + Duration::from_secs(10);
            while !clients.iter().all(|client| {
                client
                    .session()
                    .unwrap()
                    .official_snapshot()
                    .is_some_and(|snapshot| snapshot.race.restart.round == 1)
            }) {
                advance_pair(
                    &mut server,
                    &mut clients,
                    [Input::NEUTRAL.with_restart(0); 2],
                    &mut now,
                );
                assert!(
                    Instant::now() < deadline,
                    "restart did not confirm: {routing:?} finished={finish}"
                );
            }
            let restarted = server.snapshot().unwrap();
            assert_eq!(restarted.race.restart.round, 1);
            assert_eq!(restarted.cars, initial.cars);
            assert_eq!(restarted.random, initial.random);
            for client in &clients {
                assert!(!client.session().unwrap().is_finished());
                assert_eq!(client.session().unwrap().snapshot().cars, initial.cars);
                assert_eq!(
                    client.session().unwrap().diagnostics().connections[0].player,
                    None
                );
            }
            let rejected = clients.each_ref().map(Client::rejected_inputs);
            for _ in 0..10 {
                for client in &mut clients {
                    client
                        .advance_at(Input::from_bits(Input::UP).unwrap(), now)
                        .unwrap();
                }
                common::settle_inputs(&mut server, &mut clients, now);
                let hz = clients[0].session().unwrap().tick_hz();
                now += Duration::from_nanos(1_000_000_000_u64.div_ceil(u64::from(hz)));
            }
            assert_eq!(clients.each_ref().map(Client::rejected_inputs), rejected);
        }
    }
}

fn late_proposal(accepted: bool) {
    let mut server = Server::bind(
        "127.0.0.1:0".parse().unwrap(),
        900,
        nfm_net::config::MatchConfig::default(),
    )
    .unwrap();
    let mut clients = [
        Client::join(server.local_addr().unwrap(), 10, PlayerSelection::default()).unwrap(),
        Client::join(server.local_addr().unwrap(), 20, PlayerSelection::default()).unwrap(),
    ];
    // This fixture's 166/250 ms arrival times and frame-9 expectations are
    // deliberately specified at 30 Hz, independently of application defaults.
    let definition = nfm_sim::definition::RaceDefinition::practice(server.config().players)
        .with_tick_hz(30)
        .unwrap();
    common::synchronize_content(&mut server, &mut clients, &definition);
    let now = Instant::now();
    let up = Input::from_bits(Input::UP).unwrap();
    for _ in 0..8 {
        clients[0].advance(up).unwrap();
        server.poll(now).unwrap();
    }
    common::settle_inputs(&mut server, &mut clients[..1], now);
    // The second client has not sampled tick zero or polled the authority clock.
    // Its input really travels through UDP after the chosen server deadline.
    let arrived = now + Duration::from_millis(if accepted { 166 } else { 250 });
    server.poll(arrived).unwrap();
    clients[1].advance(up).unwrap();
    common::settle_inputs(&mut server, &mut clients[1..], arrived);
    let finalized = now + Duration::from_millis(500);
    server.poll(finalized).unwrap();

    let remote = if accepted { up } else { Input::NEUTRAL };
    let mut inputs = [Input::NEUTRAL; 2];
    inputs[usize::from(clients[0].player().unwrap())] = up;
    inputs[usize::from(clients[1].player().unwrap())] = remote;
    let mut reference = Simulation::from_definition(&definition);
    for _ in 0..10 {
        reference.step(inputs);
    }
    assert_eq!(server.snapshot().unwrap(), reference.snapshot());
    for client in &mut clients {
        client.poll().unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            client.poll().unwrap();
            client.advance(Input::NEUTRAL).unwrap();
            if client
                .session()
                .unwrap()
                .official_snapshot()
                .is_some_and(|snapshot| snapshot.frame == 9)
            {
                break;
            }
            assert!(Instant::now() < deadline, "canonical frames did not arrive");
            std::thread::yield_now();
        }
        let official = client.session().unwrap().official_snapshot().unwrap();
        let mut reference = Simulation::from_definition(&definition);
        for _ in 0..official.frame {
            reference.step(inputs);
        }
        assert_eq!(*official, reference.snapshot());
    }
    let corrected = usize::from(!accepted);
    assert!(clients[corrected].session().unwrap().rollbacks() > 0);
    assert_eq!(clients[1].rejected_inputs() > 0, !accepted);
    assert_eq!(
        clients[1].diagnostics().unwrap().dropped_ticks,
        Some(clients[1].rejected_inputs())
    );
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
fn winner_keeps_the_world_simulating_neutrally_and_only_verified_results_stop_proposals() {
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
    let mut server = Server::bind(
        "127.0.0.1:0".parse().unwrap(),
        901,
        nfm_net::config::MatchConfig {
            players: definition.humans(),
            routing: Routing::Relay,
            ..Default::default()
        },
    )
    .unwrap();
    let mut clients = [
        Client::join(server.local_addr().unwrap(), 10, PlayerSelection::default()).unwrap(),
        Client::join(server.local_addr().unwrap(), 20, PlayerSelection::default()).unwrap(),
    ];
    common::synchronize_content(&mut server, &mut clients, &definition);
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
        common::settle_inputs(&mut server, &mut clients, time);
        for client in &mut clients {
            client
                .advance_at(Input::from_bits(31).unwrap(), time)
                .unwrap();
        }
    }
    let server_state = server.snapshot().unwrap();
    assert!(server_state.frame > finished.frame);
    while reference.frame() < server_state.frame {
        reference.step([Input::NEUTRAL; 2]);
    }
    assert_eq!(server_state, reference.snapshot());
    for client in &clients {
        let session = client.session().unwrap();
        assert!(session.is_finished());
        for snapshot in [
            session.snapshot(),
            session.official_snapshot().unwrap().clone(),
        ] {
            let mut expected = Simulation::from_definition(&definition);
            while expected.frame() < snapshot.frame {
                expected.step([Input::NEUTRAL; 2]);
            }
            assert_eq!(snapshot, expected.snapshot());
        }
    }
}

#[test]
fn scheduling_diagnostics_detect_a_stall_without_changing_simulation_state() {
    let (mut server, mut clients, _) = restart_match(false, nfm_net::config::Routing::Relay);
    let mut now = Instant::now();
    advance_pair(&mut server, &mut clients, [Input::NEUTRAL; 2], &mut now);
    assert!(server.take_performance(now).is_none());
    // A delayed room receives no intervening polls. Catch-up remains bounded.
    now += Duration::from_secs(10);
    server.poll(now).unwrap();
    let before = server.snapshot().unwrap().digest();
    let stats = server.take_performance(now).unwrap();
    assert!(stats.ticks > 0);
    assert!(stats.work > Duration::ZERO);
    assert!(stats.max_tick_work <= stats.work);
    assert!(stats.max_backlog > 16);
    assert_eq!(stats.max_ticks_per_batch, 16);
    assert!(stats.larger_tick_batches > 0);
    assert!(stats.backlog > 0);
    assert!(stats.overdue_ticks > 0);
    assert!(stats.max_lateness > Duration::from_secs(1));
    assert_eq!(server.next_wake(now), Duration::ZERO);
    assert!(server.take_performance(now).is_none());
    assert_eq!(server.snapshot().unwrap().digest(), before);
}
