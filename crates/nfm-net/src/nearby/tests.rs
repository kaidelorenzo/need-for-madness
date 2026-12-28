use super::*;
use std::{
    io::{Read, Write},
    time::Duration,
};

struct Pair {
    a: Hub,
    b: Hub,
    _forward: Vec<nfm_runtime::Task<()>>,
}

#[test]
fn failed_invite_reports_the_radio_error_and_allows_retry() {
    let (commands, input) = async_channel::bounded(4);
    let (events, output) = async_channel::bounded(4);
    let hub = Hub::new(
        radio::Node {
            id: 1,
            commands,
            events: output,
        },
        42,
    )
    .unwrap();
    run(async {
        for reason in ["Bluetooth handshake timed out", "Check Bluetooth pairing"] {
            let reply = async {
                assert!(matches!(input.recv().await, Ok(radio::Command::Invite(2))));
                events
                    .send(radio::Event::ConnectionFailed {
                        peer: 2,
                        reason: reason.into(),
                    })
                    .await
                    .unwrap();
            };
            let (result, ()) = futures::join!(
                hub.connect(NativeAddress {
                    node: 2,
                    port: 7000
                }),
                reply
            );
            assert_eq!(result.err().unwrap().to_string(), reason);
        }
    });
}
fn pair() -> Pair {
    let (atx, arx) = async_channel::bounded(1024);
    let (btx, brx) = async_channel::bounded(1024);
    let (acmd, ain) = async_channel::bounded(1024);
    let (bcmd, bin) = async_channel::bounded(1024);
    let a = Hub::new(
        radio::Node {
            id: 10,
            commands: acmd,
            events: arx,
        },
        42,
    )
    .unwrap();
    let b = Hub::new(
        radio::Node {
            id: 20,
            commands: bcmd,
            events: brx,
        },
        42,
    )
    .unwrap();
    atx.try_send(radio::Event::Connected(20)).unwrap();
    btx.try_send(radio::Event::Connected(10)).unwrap();
    let mut tasks = Vec::new();
    for (id, commands, destination) in [(10, ain, btx), (20, bin, atx)] {
        tasks.push(
            nfm_runtime::spawn(async move {
                while let Ok(command) = commands.recv().await {
                    if let radio::Command::Send { bytes, .. } = command
                        && destination
                            .send(radio::Event::Data { peer: id, bytes })
                            .await
                            .is_err()
                    {
                        break;
                    }
                }
            })
            .unwrap(),
        );
    }
    Pair {
        a,
        b,
        _forward: tasks,
    }
}
fn run<T>(future: impl std::future::Future<Output = T>) -> T {
    nfm_runtime::block_on(async {
        futures::pin_mut!(future);
        match futures::future::select(future, Box::pin(nfm_runtime::sleep(Duration::from_secs(5))))
            .await
        {
            futures::future::Either::Left((value, _)) => value,
            futures::future::Either::Right(_) => panic!("native I/O did not finish"),
        }
    })
    .unwrap()
}
async fn write_all(stream: &mut Stream, mut bytes: &[u8]) {
    while !bytes.is_empty() {
        match stream.write(bytes) {
            Ok(count) => {
                assert!(count != 0);
                bytes = &bytes[count..];
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => nfm_io::ready(stream).await,
            Err(e) => panic!("{e}"),
        }
    }
}
async fn read_exact(stream: &mut Stream, bytes: &mut [u8]) {
    let mut offset = 0;
    while offset < bytes.len() {
        match stream.read(&mut bytes[offset..]) {
            Ok(count) => {
                assert!(count != 0);
                offset += count;
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => nfm_io::ready(stream).await,
            Err(e) => panic!("{e}"),
        }
    }
}
#[test]
fn native_control_streams_preserve_bytes_beyond_the_flow_control_window() {
    let pair = pair();
    let mut listener = pair.a.listen(7000).unwrap();
    let mut sender = run(pair.b.connect(listener.local_addr())).unwrap();
    let (mut receiver, source) = listener.accept().unwrap();
    assert_eq!(source.node, pair.b.id());
    let bytes: Vec<_> = (0..2_000_000)
        .map(|i| u8::try_from(i % 251).unwrap())
        .collect();
    let mut actual = vec![0; bytes.len()];
    run(async {
        futures::join!(
            write_all(&mut sender, &bytes),
            read_exact(&mut receiver, &mut actual)
        );
    });
    assert_eq!(actual, bytes);
    let mut reply = [0; 6];
    run(async {
        futures::join!(
            write_all(&mut receiver, b"return"),
            read_exact(&mut sender, &mut reply)
        );
    });
    assert_eq!(&reply, b"return");
}
#[test]
fn native_datagrams_keep_source_identity_and_do_not_become_reliable_stream_data() {
    let pair = pair();
    let listener = pair.a.listen(7000).unwrap();
    let _control = run(pair.b.connect(listener.local_addr())).unwrap();
    let mut incoming = pair.a.bind(0).unwrap();
    let outgoing = pair.b.bind(0).unwrap();
    let destination = incoming.local_addr();
    assert_eq!(outgoing.send_to(b"inputs", destination).unwrap(), 6);
    run(async {
        let mut buffer = [0; 32];
        loop {
            match incoming.recv_from(&mut buffer) {
                Ok((length, source)) => {
                    assert_eq!(&buffer[..length], b"inputs");
                    assert_eq!(source, outgoing.local_addr());
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    nfm_io::ready(&mut incoming).await;
                }
                Err(e) => panic!("{e}"),
            }
        }
    });
}
#[test]
fn native_missing_services_fail_and_closed_listener_ports_can_be_reused() {
    let pair = pair();
    assert!(
        run(pair.b.connect(NativeAddress {
            node: pair.a.id(),
            port: 9000
        }))
        .is_err()
    );
    let listener = pair.a.listen(9000).unwrap();
    assert!(pair.a.listen(9000).is_err());
    drop(listener);
    assert_eq!(pair.a.listen(9000).unwrap().local_addr().port, 9000);
    let datagram = pair.a.bind(9000).unwrap();
    assert!(pair.a.bind(9000).is_err());
    drop(datagram);
    assert_eq!(pair.a.bind(9000).unwrap().local_addr().port, 9000);
}

fn lobby_pump(
    host: &mut crate::lobby::Lobby,
    guest: &mut crate::lobby::Lobby,
    done: impl Fn(&crate::lobby::Lobby, &crate::lobby::Lobby) -> bool,
) {
    let until = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        host.poll().unwrap();
        guest.poll().unwrap();
        if done(host, guest) {
            break;
        }
        assert!(
            std::time::Instant::now() < until,
            "native lobby did not converge"
        );
        std::thread::yield_now();
    }
}
#[test]
fn native_lobby_shares_settings_selections_roles_and_commits_real_mesh_endpoints() {
    use crate::{
        link::{Network, Route},
        lobby::{Kind, Lobby, Settings},
    };
    use nfm_sim::player::PlayerSelection;
    let pair = pair();
    let host = Lobby::host_on(
        Network::Nearby(pair.a.clone()),
        NativeAddress {
            node: pair.a.id(),
            port: 7000,
        }
        .into(),
        Kind::Casual,
        Settings::default(),
        PlayerSelection::default(),
    )
    .unwrap();
    let Route::Nearby(address) = host.host_addr() else {
        panic!("native endpoint");
    };
    let stream = run(pair.b.connect(address)).unwrap();
    let guest = Lobby::from_stream(
        crate::link::Stream::from(stream),
        PlayerSelection::default(),
        false,
    )
    .unwrap();
    play_nearby_race(host, guest, true);
}

#[test]
#[cfg(target_os = "linux")]
fn wifi_lobby_and_race_only_use_the_selected_local_addresses() {
    use crate::{
        link::{Network, Wifi},
        lobby::{Kind, Lobby, Settings},
    };
    use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, UdpSocket};
    let group = IpAddr::from([127, 0, 0, 1]);
    let other = IpAddr::from([127, 0, 0, 2]);
    let link = Wifi::pending(0);
    let mut host = Lobby::host_on(
        Network::Wifi(link.clone()),
        link.address().unwrap().into(),
        Kind::Casual,
        Settings::default(),
        nfm_sim::player::PlayerSelection::default(),
    )
    .unwrap();
    host.poll().unwrap();
    assert!(link.activate(([0; 4], 0).into()).is_err());
    link.activate(SocketAddr::new(group, 0)).unwrap();
    link.activate(SocketAddr::new(group, 0)).unwrap();
    assert!(link.activate(SocketAddr::new(other, 0)).is_err());
    let endpoint = link.address().unwrap();
    let lan = SocketAddr::new(other, endpoint.port());
    assert!(TcpStream::connect(lan).is_err());
    let _lan_tcp = TcpListener::bind(lan).unwrap();
    let _lan_udp = UdpSocket::bind(lan).unwrap();
    let network = Network::Wifi(Wifi::client(SocketAddr::new(other, 0)).unwrap());
    let stream = run(network.connect(endpoint.into(), false)).unwrap();
    assert_eq!(stream.local_addr().unwrap().socket().unwrap().ip(), other);
    let guest =
        Lobby::from_stream(stream, nfm_sim::player::PlayerSelection::default(), false).unwrap();
    assert!(matches!(guest.network(), Network::Wifi(_)));
    let standby = guest.local_addr().unwrap().socket().unwrap();
    assert_eq!(standby.ip(), other);
    assert!(TcpStream::connect(SocketAddr::new(group, standby.port())).is_err());
    play_nearby_race(host, guest, false);
}

fn play_nearby_race(mut host: crate::lobby::Lobby, mut guest: crate::lobby::Lobby, native: bool) {
    use nfm_sim::player::PlayerSelection;
    lobby_pump(&mut host, &mut guest, |h, g| {
        h.view().unwrap().members.len() == 2 && h.view() == g.view()
    });
    let mut settings = host.view().unwrap().settings.clone();
    settings.stage = 7;
    host.settings(settings).unwrap();
    let selection = PlayerSelection {
        nickname: Some("Nearby driver".into()),
        car: Some("2000tornados".into()),
        paint: Some(nfm_sim::definition::CarPaint {
            primary: Some([30, 80, 220]),
            secondary: Some([180, 25, 60]),
        }),
    };
    guest.select(selection.clone(), false).unwrap();
    lobby_pump(&mut host, &mut guest, |h, g| {
        h.view() == g.view()
            && h.view()
                .unwrap()
                .members
                .iter()
                .any(|m| m.selection == selection)
    });
    assert_eq!(guest.view().unwrap().settings.stage, 7);
    guest.set_spectating(true, selection.clone()).unwrap();
    lobby_pump(&mut host, &mut guest, |h, g| {
        h.view() == g.view() && g.is_spectator()
    });
    guest.set_spectating(false, selection.clone()).unwrap();
    lobby_pump(&mut host, &mut guest, |h, g| {
        h.view() == g.view() && !g.is_spectator()
    });
    host.select(PlayerSelection::default(), true).unwrap();
    guest.select(selection, true).unwrap();
    lobby_pump(&mut host, &mut guest, |h, g| {
        h.view() == g.view() && h.view().unwrap().can_start()
    });
    host.start(vec![1, 2, 3]).unwrap();
    let mut launches = [None, None];
    let until = std::time::Instant::now() + Duration::from_secs(5);
    while launches.iter().any(Option::is_none) {
        host.poll().unwrap();
        guest.poll().unwrap();
        if launches[0].is_none() {
            launches[0] = host.take_launch().unwrap();
        }
        if launches[1].is_none() {
            launches[1] = guest.take_launch().unwrap();
        }
        assert!(
            std::time::Instant::now() < until,
            "native race did not commit"
        );
        std::thread::yield_now();
    }
    assert_eq!(
        launches[0].as_ref().unwrap().manifest,
        launches[1].as_ref().unwrap().manifest
    );
    assert_race_agrees(launches, native);
}
fn assert_race_agrees<const N: usize>(launches: [Option<crate::lobby::Launch>; N], native: bool) {
    let definition = nfm_content::RaceOptions {
        stage: "7".into(),
        bots: 0,
        tick_hz: 120,
        ..Default::default()
    }
    .load(nfm_sim::roster::PlayerCount::new(N).unwrap())
    .unwrap();
    let mut connections = Vec::new();
    for launch in launches.into_iter().flatten() {
        assert_eq!(launch.host.native(), native);
        assert!(
            launch
                .view
                .members
                .iter()
                .all(|p| p.address.native() == native && p.address.reachable())
        );
        connections.push(launch.into_casual(&definition).unwrap());
    }
    let target = 90;
    let mut reference = nfm_sim::race::Simulation::from_definition(&definition);
    for frame in 0..target {
        reference.step(std::array::from_fn::<_, N, _>(|i| {
            controls(frame, u8::try_from(i).unwrap())
        }));
    }
    let until = std::time::Instant::now() + Duration::from_secs(10);
    while connections.iter().any(|c| {
        c.session()
            .and_then(|s| s.confirmed_snapshot(target))
            .is_none()
    }) {
        for connection in &mut connections {
            connection.poll().unwrap();
            if connection
                .session()
                .and_then(|s| s.confirmed_snapshot(target))
                .is_none()
            {
                let frame = connection.session().map_or(0, |s| s.snapshot().frame);
                connection
                    .advance(controls(frame, connection.player().unwrap()))
                    .unwrap();
            }
        }
        assert!(
            std::time::Instant::now() < until,
            "native GGRS race did not confirm"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    for connection in &connections {
        assert_eq!(
            connection
                .session()
                .and_then(|s| s.confirmed_snapshot(target))
                .unwrap(),
            reference.snapshot()
        );
    }
}

#[test]
fn native_graceful_departure_transfers_the_room_before_its_session_closes() {
    use crate::{
        link::Network,
        lobby::{Kind, Lobby, Settings},
    };
    use nfm_sim::player::PlayerSelection;
    let pair = pair();
    let mut host = Lobby::host_on(
        Network::Nearby(pair.a.clone()),
        NativeAddress {
            node: pair.a.id(),
            port: 7000,
        }
        .into(),
        Kind::Casual,
        Settings::default(),
        PlayerSelection::default(),
    )
    .unwrap();
    let crate::link::Route::Nearby(address) = host.host_addr() else {
        unreachable!()
    };
    let mut guest = Lobby::from_stream(
        run(pair.b.connect(address)).unwrap(),
        PlayerSelection::default(),
        false,
    )
    .unwrap();
    lobby_pump(&mut host, &mut guest, |h, g| {
        h.view().unwrap().members.len() == 2 && h.view() == g.view()
    });
    // Recovery metadata must be certified before testing a voluntary transfer.
    lobby_pump(&mut host, &mut guest, |_, g| g.rejoin_ticket().is_some());
    host.leave().unwrap();
    drop(host);
    let until = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        guest.poll().unwrap();
        if guest.is_host() && guest.view().unwrap().members.len() == 1 {
            break;
        }
        assert!(
            std::time::Instant::now() < until,
            "native room did not transfer"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(guest.host_addr().native());
}

fn controls(frame: u32, player: u8) -> nfm_sim::input::Input {
    use nfm_sim::input::Input;
    if frame < 10 {
        return Input::NEUTRAL;
    }
    let turn = if (frame / 20 + u32::from(player)).is_multiple_of(2) {
        Input::LEFT
    } else {
        Input::RIGHT
    };
    Input::from_bits(Input::UP | turn).unwrap()
}

#[test]
fn hotspot_credentials_use_a_separate_versioned_service_and_never_the_race_stream() {
    use nfm_nearby::bootstrap::{Credentials, Details, PORT};
    let pair = pair();
    let details = Details {
        protocol: 42,
        credentials: Credentials {
            ssid: "NFM example".into(),
            password: "temporary-passphrase".into(),
        },
        endpoint: "10.42.0.1:7000".parse().unwrap(),
    };
    let service = super::bootstrap::serve(&pair.a, &details).unwrap();
    let target = NativeAddress {
        node: pair.a.id(),
        port: PORT,
    };
    let actual = run(super::bootstrap::request(&pair.b, target, 42)).unwrap();
    assert_eq!(actual.endpoint, details.endpoint);
    assert_eq!(actual.credentials.password, details.credentials.password);
    assert!(run(super::bootstrap::request(&pair.b, target, 43)).is_err());
    assert!(
        pair.a.listen(7000).is_ok(),
        "setup does not occupy the race lobby port"
    );
    drop(service);
    assert!(run(super::bootstrap::request(&pair.b, target, 42)).is_err());
}

#[test]
fn bluetooth_race_with_two_guests_uses_only_host_links() {
    let mut radios = Vec::new();
    let mut senders = BTreeMap::new();
    let hubs = [10, 20, 30].map(|id| {
        let (commands, input) = async_channel::bounded(1024);
        let (tx, events) = async_channel::bounded(1024);
        radios.push((id, input));
        senders.insert(id, tx);
        Hub::bluetooth(
            radio::Node {
                id,
                commands,
                events,
            },
            42,
        )
        .unwrap()
    });
    for guest in [20, 30] {
        senders[&guest]
            .try_send(radio::Event::Connected(10))
            .unwrap();
        senders[&10]
            .try_send(radio::Event::Connected(guest))
            .unwrap();
    }
    let invalid = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut tasks = Vec::new();
    for (id, commands) in radios {
        let tx = senders.clone();
        let invalid = invalid.clone();
        tasks.push(
            nfm_runtime::spawn(async move {
                while let Ok(command) = commands.recv().await {
                    match command {
                        radio::Command::Send { peer, bytes, .. } if id == 10 || peer == 10 => {
                            if tx[&peer]
                                .send(radio::Event::Data { peer: id, bytes })
                                .await
                                .is_err()
                            {
                                break;
                            }
                        }
                        radio::Command::Invite(10) if id != 10 => {}
                        _ => invalid.store(true, std::sync::atomic::Ordering::Relaxed),
                    }
                }
            })
            .unwrap(),
        );
    }
    run_bluetooth_race(&hubs);
    assert!(!invalid.load(std::sync::atomic::Ordering::Relaxed));
}

fn run_bluetooth_race(hubs: &[Hub; 3]) {
    use crate::{
        link::Network,
        lobby::{Kind, Lobby, Settings},
    };
    use nfm_sim::player::PlayerSelection;
    let address = NativeAddress {
        node: 10,
        port: 7000,
    };
    let host = Lobby::host_on(
        Network::Nearby(hubs[0].clone()),
        address.into(),
        Kind::Casual,
        Settings::default(),
        PlayerSelection::default(),
    )
    .unwrap();
    let join = |hub: &Hub| {
        Lobby::from_stream(
            run(hub.connect(address)).unwrap(),
            PlayerSelection::default(),
            false,
        )
        .unwrap()
    };
    let mut rooms = [host, join(&hubs[1]), join(&hubs[2])];
    let until = std::time::Instant::now() + Duration::from_secs(8);
    let mut launches = [None, None, None];
    let mut ready = false;
    let mut started = false;
    while launches.iter().any(Option::is_none) {
        for (room, launch) in rooms.iter_mut().zip(&mut launches) {
            room.poll().unwrap();
            if launch.is_none() {
                *launch = room.take_launch().unwrap();
            }
        }
        if !ready
            && rooms
                .iter()
                .all(|r| r.view().is_some_and(|v| v.members.len() == 3))
        {
            for room in &mut rooms {
                room.select(PlayerSelection::default(), true).unwrap();
            }
            ready = true;
        } else if ready && !started && rooms[0].view().unwrap().can_start() {
            rooms[0].start(vec![1, 2, 3]).unwrap();
            started = true;
        }
        assert!(
            std::time::Instant::now() < until,
            "three-player lobby did not commit"
        );
        std::thread::yield_now();
    }
    assert_race_agrees(launches, true);
}
