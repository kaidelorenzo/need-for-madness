use super::*;
use crate::protocol::InputSample;
use nfm_sim::{input::Input, player::PlayerSelection};
use std::net::UdpSocket;

fn relay() -> (Server, UdpSocket, UdpSocket) {
    let source = UdpSocket::bind("127.0.0.1:0").unwrap();
    let observer = UdpSocket::bind("127.0.0.1:0").unwrap();
    for socket in [&source, &observer] {
        socket
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
    }
    let mut server = Server::bind(
        "127.0.0.1:0".parse().unwrap(),
        42,
        MatchConfig {
            routing: Routing::Relay,
            ..Default::default()
        },
    )
    .unwrap();
    for (socket, nonce) in [(&source, 10), (&observer, 20)] {
        server.peers.push(Peer {
            endpoint: crate::peer::IpEndpoint {
                address: socket.local_addr().unwrap(),
                nonce,
            },
            ready: true,
            selection: PlayerSelection::default(),
        });
    }
    server.state = State::Ready(Box::new(Loaded {
        definition: RaceDefinition::practice(server.config.players),
        publication: Publication {
            content: [0; 32],
            manifest: vec![1],
        },
    }));
    server.start_if_ready().unwrap();
    // Tokio's newly registered socket may initially be non-writable. Production
    // retries lost UDP datagrams; this single-delivery test waits for registration.
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match server.socket.send_to(&[], source.local_addr().unwrap()) {
            Ok(_) => break,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                assert!(Instant::now() < deadline, "socket never became writable");
                std::thread::yield_now();
            }
            Err(error) => panic!("socket failed: {error}"),
        }
    }
    source.recv(&mut [0; 1]).unwrap();
    (server, source, observer)
}

#[test]
fn relay_admits_only_accepted_samples_and_receipts_cover_every_proposal() {
    let (mut server, source, observer) = relay();
    let State::Running(running) = &mut server.state else {
        panic!("race not started")
    };
    running.timeline.finalize(); // Tick zero is irrevocably synthetic.
    let sample = |frame, input| InputSample { frame, input };
    let accepted = sample(1, Input::from_bits(Input::UP).unwrap());
    assert_eq!(
        running.timeline.offer(0, accepted, 0),
        InputReceipt::Accepted
    );
    let fresh = sample(2, Input::from_bits(Input::LEFT).unwrap());
    let rejected = vec![
        sample(0, accepted.input),
        sample(1, Input::from_bits(Input::DOWN).unwrap()),
        sample(u32::MAX, accepted.input),
    ];
    let mut batch = rejected.clone();
    batch.extend([accepted, fresh]);
    server
        .receive_inputs(source.local_addr().unwrap(), 0, 10, batch, Instant::now())
        .unwrap();
    let mut bytes = [0; MAX_PACKET];
    for (frame, receipt) in [
        (0, InputReceipt::Closed),
        (1, InputReceipt::Conflict),
        (u32::MAX, InputReceipt::TooEarly),
        (1, InputReceipt::Accepted),
        (2, InputReceipt::Accepted),
    ] {
        let size = source.recv(&mut bytes).unwrap();
        assert_eq!(
            Packet::decode(&bytes[..size]).unwrap(),
            Packet::Receipt {
                session: 42,
                nonce: 10,
                frame,
                receipt,
            }
        );
    }
    let size = observer.recv(&mut bytes).unwrap();
    assert_eq!(
        Packet::decode(&bytes[..size]).unwrap(),
        Packet::Inputs {
            session: 42,
            player: 0,
            nonce: 10,
            samples: vec![accepted, fresh],
        }
    );
    server
        .receive_inputs(
            source.local_addr().unwrap(),
            0,
            10,
            rejected,
            Instant::now(),
        )
        .unwrap();
    // Consume all receipts before checking that the rejected-only batch produced no hint.
    for _ in 0..3 {
        source.recv(&mut bytes).unwrap();
    }
    observer.set_nonblocking(true).unwrap();
    assert_eq!(
        observer.recv(&mut bytes).unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
}
