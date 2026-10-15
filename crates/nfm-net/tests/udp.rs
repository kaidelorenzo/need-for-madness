use nfm_net::{client::Client, server::Server};
use nfm_sim::{input::Input, race::Simulation};
use std::time::{Duration, Instant};
#[test]
fn two_clients_converge_to_authoritative_inputs_over_real_udp() {
    let mut server = Server::bind("127.0.0.1:0".parse().unwrap(), 42).unwrap();
    let mut a = Client::connect(server.local_addr().unwrap(), 10).unwrap();
    let mut b = Client::connect(server.local_addr().unwrap(), 20).unwrap();
    let start = Instant::now();
    for _ in 0..4 {
        server.poll(start).unwrap();
        a.poll().unwrap();
        b.poll().unwrap();
    }
    assert!(server.started());
    assert!(a.started());
    assert!(b.started());
    let up = Input::from_bits(1).unwrap();
    let turn = Input::from_bits(9).unwrap();
    let mut reference = Simulation::default();
    for frame in 0..120 {
        a.advance(up).unwrap();
        b.advance(turn).unwrap();
        reference.step([up, turn]);
        // Deliver inputs before advancing the simulated server deadline.
        server
            .poll(start + Duration::from_millis(frame * 34))
            .unwrap();
        a.poll().unwrap();
        b.poll().unwrap();
    }
    for _ in 0..8 {
        server.poll(start + Duration::from_millis(4200)).unwrap();
        a.poll().unwrap();
        b.poll().unwrap();
    }
    assert_eq!(a.session().unwrap().snapshot(), reference.snapshot());
    assert_eq!(b.session().unwrap().snapshot(), reference.snapshot());
    assert!(a.session().unwrap().confirmed_through().unwrap() >= 119);
    assert!(b.session().unwrap().confirmed_through().unwrap() >= 119);
}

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
                let gameplay = matches!(packet, Packet::Authority { .. } | Packet::Inputs { .. });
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
#[test]
fn udp_loss_reordering_and_duplicates_converge_without_sending_state() {
    let mut server = Server::bind("127.0.0.1:0".parse().unwrap(), 99).unwrap();
    let mut links = [
        LossyLink::new(server.local_addr().unwrap()),
        LossyLink::new(server.local_addr().unwrap()),
    ];
    let mut clients = [
        Client::connect(links[0].front.local_addr().unwrap(), 10).unwrap(),
        Client::connect(links[1].front.local_addr().unwrap(), 20).unwrap(),
    ];
    let start = Instant::now();
    for _ in 0..16 {
        for link in &mut links {
            link.pump();
        }
        server.poll(start).unwrap();
        for client in &mut clients {
            client.poll().unwrap();
        }
    }
    assert!(clients.iter().all(Client::started));
    for frame in 0..120_u64 {
        clients[0]
            .advance(Input::from_bits(if frame % 30 < 15 { 1 } else { 5 }).unwrap())
            .unwrap();
        clients[1]
            .advance(Input::from_bits(if frame % 40 < 20 { 1 } else { 9 }).unwrap())
            .unwrap();
        for round in 0..4 {
            for link in &mut links {
                link.pump();
            }
            server
                .poll(start + Duration::from_millis(frame * 34 + round))
                .unwrap();
            for client in &mut clients {
                client.poll().unwrap();
            }
        }
    }
    // Real UDP uses the client's real retry timer. Drain a finite run until
    // its tail is confirmed, including a lost last input with no future ticks.
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        for link in &mut links {
            link.pump();
        }
        server.poll(Instant::now()).unwrap();
        for client in &mut clients {
            client.poll().unwrap();
        }
        if clients
            .iter()
            .all(|client| client.session().unwrap().confirmed_through() == Some(119))
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "finite UDP run did not confirm its tail"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    let mut reference = Simulation::default();
    for frame in 0..120 {
        reference.step([
            Input::from_bits(if frame % 30 < 15 { 1 } else { 5 }).unwrap(),
            Input::from_bits(if frame % 40 < 20 { 1 } else { 9 }).unwrap(),
        ]);
    }
    for client in &clients {
        assert_eq!(client.session().unwrap().snapshot(), reference.snapshot());
        assert_eq!(client.session().unwrap().confirmed_through(), Some(119));
    }
}

#[test]
fn clients_recover_the_input_timeline_after_a_short_startup_stall() {
    let mut server = Server::bind("127.0.0.1:0".parse().unwrap(), 101).unwrap();
    let mut clients = [
        Client::connect(server.local_addr().unwrap(), 10).unwrap(),
        Client::connect(server.local_addr().unwrap(), 20).unwrap(),
    ];
    let start = Instant::now();
    for _ in 0..4 {
        server.poll(start).unwrap();
        for client in &mut clients {
            client.poll().unwrap();
        }
    }
    // Missing inputs stay unconfirmed, regardless of elapsed wall time.
    for _ in 0..4 {
        server.poll(start + Duration::from_secs(1)).unwrap();
        for client in &mut clients {
            client.poll().unwrap();
        }
    }
    assert_eq!(server.frame(), 0);
    for step in 0..20 {
        for client in &mut clients {
            client.advance(Input::from_bits(1).unwrap()).unwrap();
        }
        server
            .poll(start + Duration::from_millis(1000 + step * 34))
            .unwrap();
        for client in &mut clients {
            client.poll().unwrap();
        }
    }
    for client in clients {
        let session = client.session().unwrap();
        assert!(session.frame() >= server.frame());
        assert!(
            session
                .snapshot()
                .cars
                .iter()
                .all(|car| car.physics.speed > 40.0),
            "new inputs never reached future server deadlines"
        );
    }
}
