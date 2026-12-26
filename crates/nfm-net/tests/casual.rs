use nfm_net::{
    casual::Peer,
    casual::setup::Setup,
    protocol::{MAX_PACKET, Packet},
    session::SessionView,
};
use nfm_sim::player::PlayerSelection;
use nfm_sim::{definition::RaceDefinition, input::Input, race::Simulation, roster::PlayerCount};
use std::{
    io,
    net::{SocketAddr, UdpSocket},
    time::{Duration, Instant},
};

fn socket() -> UdpSocket {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    socket.set_nonblocking(true).unwrap();
    socket
}

// Actual UDP peers behind test-only endpoint forwarding. Packets keep their
// advertised source identity; faults are deterministic datagram operations.
struct Mesh {
    endpoints: Vec<UdpSocket>,
    destinations: Vec<SocketAddr>,
    queued: Vec<(usize, usize, Vec<u8>)>,
    sequence: usize,
    lossy: bool,
}
impl Mesh {
    fn peers(definitions: &[RaceDefinition]) -> (Self, Vec<Peer>) {
        let endpoints = (0..definitions.len()).map(|_| socket()).collect::<Vec<_>>();
        let sockets = (0..definitions.len()).map(|_| socket()).collect::<Vec<_>>();
        let advertised = endpoints
            .iter()
            .map(|socket| socket.local_addr().unwrap())
            .collect::<Vec<_>>();
        let destinations = sockets
            .iter()
            .map(|socket| socket.local_addr().unwrap())
            .collect();
        let mut sockets = sockets.into_iter();
        let host_socket = sockets.next().unwrap();
        let host = Setup::host_with_socket(
            nfm_runtime::UdpSocket::from_std(host_socket).unwrap(),
            Some(advertised[0]),
            (std::sync::Arc::new(definitions[0].clone())).humans(),
            100,
            PlayerSelection::default(),
        )
        .unwrap();
        let invitation = host.local_addr().unwrap();
        let mut setups = vec![host];
        for (slot, socket) in sockets.enumerate() {
            setups.push(
                Setup::join_with_socket(
                    invitation,
                    nfm_runtime::UdpSocket::from_std(socket).unwrap(),
                    Some(advertised[slot + 1]),
                    u64::try_from(slot + 1).unwrap(),
                    PlayerSelection::default(),
                )
                .unwrap(),
            );
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut peers = (0..definitions.len()).map(|_| None).collect::<Vec<_>>();
        while peers.iter().any(Option::is_none) {
            for (slot, setup) in setups.iter_mut().enumerate() {
                if peers[slot].is_some() {
                    continue;
                }
                setup.poll().unwrap();
                if slot == 0 && setup.selections().is_some() {
                    setup
                        .publish_content(
                            definitions[0].fingerprint(),
                            b"test-owned settings".to_vec(),
                        )
                        .unwrap();
                }
                if setup.manifest().is_some() {
                    setup
                        .provide_definition(std::sync::Arc::new(definitions[slot].clone()))
                        .unwrap();
                }
                peers[slot] = setup.take_peer().unwrap();
            }
            assert!(Instant::now() < deadline, "casual setup timed out");
            std::thread::sleep(Duration::from_millis(1));
        }
        let mut peers = peers.into_iter().map(Option::unwrap).collect::<Vec<_>>();
        peers.sort_by_key(Peer::player);
        drop(setups); // Gameplay has no setup connection or listener dependency.

        (
            Self {
                endpoints,
                destinations,
                queued: Vec::new(),
                sequence: 0,
                lossy: false,
            },
            peers,
        )
    }
    fn pump(&mut self) {
        for (source, destination, bytes) in std::mem::take(&mut self.queued).into_iter().rev() {
            self.endpoints[source]
                .send_to(&bytes, self.destinations[destination])
                .unwrap();
        }
        for (destination, endpoint) in self.endpoints.iter().enumerate() {
            let mut buffer = [0; MAX_PACKET + 1];
            loop {
                let (len, address) = match endpoint.recv_from(&mut buffer) {
                    Ok(packet) => packet,
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                    Err(error) => panic!("{error}"),
                };
                let source = self
                    .destinations
                    .iter()
                    .position(|peer| *peer == address)
                    .unwrap();
                let gameplay =
                    matches!(Packet::decode(&buffer[..len]).unwrap(), Packet::Ggrs { .. });
                self.sequence += 1;
                if self.lossy && gameplay && self.sequence.is_multiple_of(5) {
                    continue;
                }
                self.queued
                    .push((source, destination, buffer[..len].to_vec()));
                if self.lossy && gameplay && self.sequence.is_multiple_of(7) {
                    self.queued
                        .push((source, destination, buffer[..len].to_vec()));
                }
            }
        }
    }
}
fn pump(mesh: &mut Mesh, peers: &mut [Peer], now: Instant) {
    for _ in 0..3 {
        mesh.pump();
        for peer in &mut *peers {
            peer.poll_at(now).unwrap();
        }
    }
}
fn synchronize(mesh: &mut Mesh, peers: &mut [Peer]) -> Instant {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut now = Instant::now();
    while !peers.iter().all(Peer::started) {
        pump(mesh, peers, now);
        now += Duration::from_millis(20);
        assert!(
            Instant::now() < deadline,
            "casual synchronization timed out"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    now
}
fn input(frame: u32, player: usize) -> Input {
    Input::from_bits(
        if (frame / 9 + u32::try_from(player).unwrap()).is_multiple_of(2) {
            Input::UP
        } else {
            Input::UP | Input::RIGHT
        },
    )
    .unwrap()
}

#[test]
fn casual_setup_rejects_eight_drivers() {
    let result = Setup::host_with_socket(
        nfm_runtime::UdpSocket::from_std(socket()).unwrap(),
        None,
        PlayerCount::new(8).unwrap(),
        100,
        PlayerSelection::default(),
    );
    assert!(matches!(result, Err(nfm_net::Error::InvalidCasual(_))));
}

#[test]
fn serverless_mesh_replays_late_inputs_and_converges_with_packet_faults() {
    for humans in [2, 3, 6, 7] {
        let definition = nfm_content::RaceOptions {
            bots: u16::from(humans < 4),
            tick_hz: 60,
            ..Default::default()
        }
        .load(PlayerCount::new(humans).unwrap())
        .unwrap();
        let (mut mesh, mut peers) = Mesh::peers(&vec![(*definition).clone(); humans]);
        let mut now = synchronize(&mut mesh, &mut peers);
        // The first peer predicts remote controls before their owner submits them.
        for _ in 0..6 {
            let controls = input(peers[0].frame(), 0);
            peers[0].advance(controls).unwrap();
        }
        mesh.lossy = true;
        let target = 70;
        let mut reference = Simulation::from_definition(&definition);
        for frame in 0..target {
            reference.step(
                (0..humans)
                    .map(|slot| input(frame, slot))
                    .collect::<Vec<_>>(),
            );
        }
        let deadline = Instant::now() + Duration::from_secs(20);
        while !peers
            .iter()
            .all(|peer| peer.confirmed_snapshot(target).is_some())
        {
            for (slot, peer) in peers.iter_mut().enumerate() {
                if peer.confirmed_snapshot(target).is_none() {
                    peer.advance(input(peer.frame(), slot)).unwrap();
                }
            }
            pump(&mut mesh, &mut peers, now);
            now += Duration::from_millis(17);
            assert!(Instant::now() < deadline, "casual frames did not confirm");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(peers[0].rollbacks() > 0);
        for peer in &peers {
            assert_eq!(
                peer.confirmed_snapshot(target).unwrap(),
                reference.snapshot()
            );
        }
    }
}

#[test]
fn prediction_stalls_preserve_the_first_captured_input_then_resume() {
    let definition = RaceDefinition::practice(PlayerCount::default());
    let (mut mesh, mut peers) = Mesh::peers(&[definition.clone(), definition.clone()]);
    let mut now = synchronize(&mut mesh, &mut peers);
    let up = Input::from_bits(Input::UP).unwrap();
    let right = Input::from_bits(Input::UP | Input::RIGHT).unwrap();
    let attempts = definition.tick_hz() * 2; // More than the prediction horizon at any supported rate.
    for _ in 0..attempts {
        peers[0].advance(up).unwrap();
    }
    let stalled = peers[0].frame();
    let diagnostics = peers[0].diagnostics();
    assert!(diagnostics.waiting);
    assert_eq!(diagnostics.dropped_ticks, None);
    assert!(diagnostics.confirmation_lag_ms > 0);
    assert_eq!(diagnostics.connections.len(), 1);
    assert_eq!(diagnostics.connections[0].player, Some(1));
    assert!(stalled > 0 && stalled < attempts);
    for _ in 0..5 {
        assert!(!peers[0].advance(Input::NEUTRAL).unwrap());
        assert_eq!(peers[0].frame(), stalled);
    }
    let target = stalled + 10;
    let deadline = Instant::now() + Duration::from_secs(10);
    while !peers
        .iter()
        .all(|peer| peer.confirmed_snapshot(target).is_some())
    {
        for (slot, peer) in peers.iter_mut().enumerate() {
            if peer.confirmed_snapshot(target).is_none() {
                peer.advance(if slot == 0 { Input::NEUTRAL } else { right })
                    .unwrap();
            }
        }
        pump(&mut mesh, &mut peers, now);
        now += Duration::from_millis(20);
        assert!(Instant::now() < deadline);
    }
    let mut reference = Simulation::from_definition(&definition);
    for frame in 0..target {
        reference.step([if frame <= stalled { up } else { Input::NEUTRAL }, right]);
    }
    for peer in &peers {
        assert_eq!(
            peer.confirmed_snapshot(target).unwrap(),
            reference.snapshot()
        );
    }
}

#[test]
fn every_human_must_vote_to_restart_a_lossy_three_peer_race() {
    let definition = nfm_content::RaceOptions {
        bots: 1,
        tick_hz: 60,
        ..Default::default()
    }
    .load(PlayerCount::new(3).unwrap())
    .unwrap();
    let initial = Simulation::from_definition(&definition).snapshot();
    let (mut mesh, mut peers) = Mesh::peers(&vec![(*definition).clone(); 3]);
    let mut now = synchronize(&mut mesh, &mut peers);
    mesh.lossy = true;
    for _ in 0..30 {
        for (slot, peer) in peers.iter_mut().enumerate() {
            peer.advance(if slot < 2 {
                Input::NEUTRAL.with_restart(0)
            } else {
                Input::NEUTRAL
            })
            .unwrap();
        }
        pump(&mut mesh, &mut peers, now);
        now += Duration::from_millis(17);
    }
    for peer in &peers {
        assert_eq!(peer.snapshot().race.restart.round, 0);
        assert_eq!(peer.snapshot().race.restart.votes.len(), 2);
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    while !peers.iter().all(|peer| {
        peer.official_snapshot()
            .is_some_and(|snapshot| snapshot.race.restart.round == 1)
    }) {
        for peer in &mut peers {
            peer.advance(Input::NEUTRAL.with_restart(0)).unwrap();
        }
        pump(&mut mesh, &mut peers, now);
        now += Duration::from_millis(17);
        assert!(Instant::now() < deadline);
    }
    for _ in 0..10 {
        for peer in &mut peers {
            peer.advance(Input::NEUTRAL.with_restart(0)).unwrap();
        }
        pump(&mut mesh, &mut peers, now);
        now += Duration::from_millis(17);
    }
    for peer in &peers {
        let snapshot = peer.snapshot();
        assert_eq!(snapshot.race.restart.round, 1);
        assert!(snapshot.race.restart.votes.is_empty());
        assert_eq!(snapshot.cars, initial.cars);
        assert_eq!(snapshot.random, initial.random);
    }
}

#[test]
fn casual_content_mismatches_cannot_start() {
    let original = RaceDefinition::practice(PlayerCount::default());
    let painted = original
        .clone()
        .with_paint(&[nfm_sim::definition::CarPaint {
            primary: Some([1, 2, 3]),
            secondary: None,
        }])
        .unwrap();
    let mut host = Setup::host(
        "127.0.0.1:0".parse().unwrap(),
        None,
        original.humans(),
        500,
        PlayerSelection::default(),
    )
    .unwrap();
    let mut guest = Setup::join(
        host.local_addr().unwrap(),
        None,
        None,
        501,
        PlayerSelection::default(),
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while guest.manifest().is_none() {
        host.poll().unwrap();
        if host.selections().is_some() {
            host.publish_content(original.fingerprint(), b"settings".to_vec())
                .unwrap();
            host.provide_definition(std::sync::Arc::new(original.clone()))
                .unwrap();
        }
        guest.poll().unwrap();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(matches!(
        guest.provide_definition(std::sync::Arc::new(painted)),
        Err(nfm_net::Error::ContentMismatch)
    ));
    assert!(host.take_peer().unwrap().is_none());
    assert!(guest.take_peer().unwrap().is_none());
}

#[test]
fn a_peer_win_is_final_only_after_confirmation_then_simulates_without_controls() {
    use nfm_sim::race::{Axis, Checkpoint};
    let base = RaceDefinition::practice(PlayerCount::default());
    let mut track = base.track().clone();
    track.checkpoints = vec![Checkpoint {
        x: -300,
        y: 250,
        z: 0,
        axis: Axis::Z,
    }];
    track.laps = 1;
    let definition = RaceDefinition::new(track, base.cars().to_vec(), 0).unwrap();
    let (mut mesh, mut peers) = Mesh::peers(&[definition.clone(), definition]);
    let mut now = synchronize(&mut mesh, &mut peers);
    peers[0].advance(Input::NEUTRAL).unwrap();
    assert!(peers[0].snapshot().race.outcome.is_finished());
    assert!(!peers[0].is_finished());
    let deadline = Instant::now() + Duration::from_secs(10);
    while !peers.iter().all(SessionView::is_finished) {
        for peer in &mut peers {
            peer.advance(Input::NEUTRAL).unwrap();
        }
        pump(&mut mesh, &mut peers, now);
        now += Duration::from_millis(20);
        assert!(Instant::now() < deadline);
    }
    let result = peers[0].official_snapshot().unwrap().race.clone();
    let finished_frame = peers[0].snapshot().frame;
    for _ in 0..12 {
        for peer in &mut peers {
            peer.advance(Input::from_bits(31).unwrap()).unwrap();
        }
        pump(&mut mesh, &mut peers, now);
        now += Duration::from_millis(20);
    }
    for peer in &peers {
        assert!(peer.snapshot().frame > finished_frame);
        assert_eq!(peer.official_snapshot().unwrap().race, result);
    }
    // Terminal races retain their input streams so a unanimous vote can restart.
    let deadline = Instant::now() + Duration::from_secs(10);
    while !peers.iter().all(|peer| {
        peer.official_snapshot()
            .is_some_and(|snapshot| snapshot.race.restart.round == 1)
    }) {
        for peer in &mut peers {
            peer.advance(Input::NEUTRAL.with_restart(0)).unwrap();
        }
        pump(&mut mesh, &mut peers, now);
        now += Duration::from_millis(20);
        assert!(Instant::now() < deadline);
    }
    for peer in &peers {
        assert!(!peer.is_finished());
        assert!(peer.snapshot().race.restart.start_ticks > 0);
    }
}

#[test]
fn a_crashed_peer_does_not_stop_the_remaining_rollback_simulations() {
    let definition = nfm_content::RaceOptions {
        tick_hz: 60,
        ..Default::default()
    }
    .load(PlayerCount::new(3).unwrap())
    .unwrap();
    let (mut mesh, mut peers) = Mesh::peers(&vec![(*definition).clone(); 3]);
    let mut now = synchronize(&mut mesh, &mut peers);
    for _ in 0..30 {
        for peer in &mut peers {
            peer.advance(Input::from_bits(Input::UP).unwrap()).unwrap();
        }
        pump(&mut mesh, &mut peers, now);
        now += Duration::from_millis(17);
    }
    // Dropping the original host's UDP session must not rebuild the race or
    // renumber cars. GGRS reconciles the final disconnected-input boundary.
    drop(peers.remove(0));
    // Close the advertised port too. Until the room agrees on the departure,
    // the next hello can trigger a Windows UDP reset on either survivor.
    mesh.endpoints[0] = socket();
    mesh.queued.retain(|&(from, to, _)| from != 0 && to != 0);
    now += Duration::from_millis(100);
    pump(&mut mesh, &mut peers, now);
    for peer in &mut peers {
        peer.disconnect(0).unwrap();
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    while !peers.iter().all(|p| p.confirmed_snapshot(100).is_some()) {
        for peer in &mut peers {
            peer.advance(Input::from_bits(Input::UP).unwrap()).unwrap();
        }
        pump(&mut mesh, &mut peers, now);
        now += Duration::from_millis(17);
        assert!(
            Instant::now() < deadline,
            "surviving peers stopped after a disconnect"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        peers[0].confirmed_snapshot(100),
        peers[1].confirmed_snapshot(100)
    );
    assert_eq!(peers[0].player(), 1);
    assert_eq!(peers[1].player(), 2);
}
