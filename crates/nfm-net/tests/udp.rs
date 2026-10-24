mod common;
use nfm_net::{client::Client, config::prediction_window, server::Server};
use nfm_sim::player::PlayerSelection;
use nfm_sim::{input::Input, race::Simulation};
use std::time::{Duration, Instant};
/// A datagram proxy that drops, duplicates, delays, and reverses gameplay packets.
/// Handshake delivery is reliable so the test never waits on real timers.
struct LossyLink {
    front: std::net::UdpSocket,
    back: std::net::UdpSocket,
    client: Option<std::net::SocketAddr>,
    queued: Vec<(bool, Vec<u8>)>,
    sequence: u32,
}
impl LossyLink {
    fn new(server: std::net::SocketAddr) -> Self {
        let front = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        front.set_nonblocking(true).unwrap();
        let back = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        back.connect(server).unwrap();
        back.set_nonblocking(true).unwrap();
        Self {
            front,
            back,
            client: None,
            queued: vec![],
            sequence: 0,
        }
    }
    fn pump(&mut self) {
        use nfm_net::protocol::{MAX_PACKET, Packet};
        for (to_client, bytes) in std::mem::take(&mut self.queued).into_iter().rev() {
            if to_client {
                if let Some(client) = self.client {
                    self.front.send_to(&bytes, client).unwrap();
                }
            } else {
                self.back.send(&bytes).unwrap();
            }
        }
        for to_client in [false, true] {
            let mut buffer = [0; MAX_PACKET];
            loop {
                let len = if to_client {
                    match self.back.recv(&mut buffer) {
                        Ok(n) => n,
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                        Err(e) => panic!("{e}"),
                    }
                } else {
                    match self.front.recv_from(&mut buffer) {
                        Ok((n, address)) => {
                            self.client = Some(address);
                            n
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                        Err(e) => panic!("{e}"),
                    }
                };
                let packet = Packet::decode(&buffer[..len]).unwrap();
                let gameplay = matches!(packet, Packet::Ggrs { .. } | Packet::Inputs { .. });
                self.sequence += 1;
                if gameplay && self.sequence.is_multiple_of(4) {
                    continue;
                }
                self.queued.push((to_client, buffer[..len].to_vec()));
                if gameplay && self.sequence.is_multiple_of(7) {
                    self.queued.push((to_client, buffer[..len].to_vec()));
                }
            }
        }
    }
}

fn controls(frame: u32, player: usize) -> Input {
    Input::from_bits(
        if (frame / 13 + u32::try_from(player).unwrap()).is_multiple_of(2) {
            1
        } else {
            9
        },
    )
    .unwrap()
}
#[test]
fn udp_loss_reordering_and_duplicates_converge_without_sending_state() {
    let mut server = Server::bind(
        "127.0.0.1:0".parse().unwrap(),
        99,
        nfm_net::config::MatchConfig::default(),
    )
    .unwrap();
    let mut links = [
        LossyLink::new(server.local_addr().unwrap()),
        LossyLink::new(server.local_addr().unwrap()),
    ];
    let mut clients = [
        Client::join(
            links[0].front.local_addr().unwrap(),
            10,
            PlayerSelection::default(),
        )
        .unwrap(),
        Client::join(
            links[1].front.local_addr().unwrap(),
            20,
            PlayerSelection::default(),
        )
        .unwrap(),
    ];
    let mut finalized = None;
    let mut pump = |clients: &mut [Client], now| {
        for link in &mut links {
            link.pump();
        }
        common::pump_at(&mut server, clients, now);
        common::fixture_content(
            &mut server,
            clients,
            &nfm_sim::definition::RaceDefinition::practice(nfm_sim::roster::PlayerCount::default()),
        );
        if let Some(snapshot) = server.snapshot()
            && snapshot.frame == 120
        {
            finalized = Some(snapshot);
        }
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    while !clients.iter().all(Client::started) {
        pump(&mut clients, Instant::now());
        assert!(
            Instant::now() < deadline,
            "lossy GGRS synchronization timed out"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    common::drive(&mut clients, 120, controls, &mut pump);
    // Loss may push proposals beyond the acceptance deadline. Compare the
    // finalized authority timeline, including valid synthetic controls, rather
    // than assuming every generated proposal was accepted.
    let expected = finalized.expect("authority finalized boundary 120");
    for client in clients {
        let session = client.session().unwrap();
        assert_eq!(
            session.confirmed_snapshot(120).unwrap().digest(),
            expected.digest()
        );
        assert!(session.rollbacks() > 0);
    }
}
#[test]
fn prediction_stalls_and_resumes_without_changing_submitted_inputs() {
    let mut server = Server::bind(
        "127.0.0.1:0".parse().unwrap(),
        101,
        nfm_net::config::MatchConfig::default(),
    )
    .unwrap();
    let mut clients = [
        Client::join(server.local_addr().unwrap(), 10, PlayerSelection::default()).unwrap(),
        Client::join(server.local_addr().unwrap(), 20, PlayerSelection::default()).unwrap(),
    ];
    // This fixed 60-frame control recording retains its original clock.
    let definition = nfm_sim::definition::RaceDefinition::practice(server.config().players)
        .with_tick_hz(30)
        .unwrap();
    common::synchronize_content(&mut server, &mut clients, &definition);
    let up = Input::from_bits(1).unwrap();
    for _ in 0..40 {
        clients[0].advance(up).unwrap();
        clients[0].poll().unwrap();
        server.poll(Instant::now()).unwrap();
    }
    assert_eq!(
        clients[0].session().unwrap().frame(),
        u32::try_from(prediction_window(definition.tick_hz())).unwrap()
    );
    let before = clients[0].session().unwrap().snapshot();
    for _ in 0..20 {
        assert!(!clients[0].advance(Input::from_bits(2).unwrap()).unwrap());
    }
    assert_eq!(clients[0].session().unwrap().snapshot(), before);
    assert_eq!(clients[0].session().unwrap().confirmed_through(), None);
    common::drive(
        &mut clients,
        60,
        |_, _| up,
        |clients, now| common::pump_at(&mut server, clients, now),
    );
    let mut expected = Simulation::from_definition(&definition);
    for _ in 0..60 {
        expected.step([up, up]);
    }
    for client in clients {
        assert_eq!(
            client.session().unwrap().confirmed_snapshot(60).unwrap(),
            expected.snapshot()
        );
    }
}
