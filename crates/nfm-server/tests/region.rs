use nfm_net::{
    lobby::Lobby,
    region::{Config, Node},
    rooms::Client,
};
use nfm_server::Service;
use nfm_sim::player::PlayerSelection;
use std::{
    net::{SocketAddr, TcpListener},
    time::{Duration, Instant},
};
fn port() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
}
fn instance(peers: Vec<SocketAddr>) -> (Service, SocketAddr) {
    let public = port();
    let internal = port();
    let config = Config {
        name: "test-region".into(),
        bind: internal,
        advertise: internal,
        public,
        peers,
        secret_env: "NFM_TEST_SECRET".into(),
    };
    let node = Node::with_secret(config, "test-secret-at-least-thirty-two-bytes").unwrap();
    let service = Service::with_node(
        nfm_config::Server {
            bind: public,
            ..Default::default()
        },
        nfm_content::RaceOptions::default(),
        Some(node),
    )
    .unwrap();
    (service, internal)
}
#[track_caller]
fn pump(
    servers: &mut [&mut Service],
    browsers: &mut [&mut Client],
    lobbies: &mut [&mut Lobby],
    mut done: impl FnMut(&[&mut Client], &[&mut Lobby]) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        for server in servers.iter_mut() {
            server.poll().unwrap();
        }
        for browser in browsers.iter_mut() {
            browser.poll().unwrap();
        }
        for lobby in lobbies.iter_mut() {
            lobby.poll().unwrap();
        }
        if done(browsers, lobbies) {
            return;
        }
        assert!(Instant::now() < deadline, "regional operation stalled");
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn invitations(
    servers: &mut [&mut Service],
    clients: &mut [&mut Client],
) -> Vec<nfm_net::rooms::Room> {
    let deadline = Instant::now() + Duration::from_secs(12);
    let mut rooms = vec![None; clients.len()];
    loop {
        for server in servers.iter_mut() {
            server.poll().unwrap();
        }
        for (client, room) in clients.iter_mut().zip(&mut rooms) {
            client.poll().unwrap();
            if let Some((invitation, _)) = client.take_invitation() {
                *room = Some(invitation);
            }
        }
        if rooms.iter().all(Option::is_some) {
            return rooms.into_iter().map(Option::unwrap).collect();
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn find_eventually(
    servers: &mut [&mut Service],
    client: &mut Client,
    key: &str,
) -> nfm_net::rooms::Room {
    let deadline = Instant::now() + Duration::from_secs(12);
    client.find(key, true).unwrap();
    loop {
        for server in servers.iter_mut() {
            server.poll().unwrap();
        }
        client.poll().unwrap();
        if let Some((room, _)) = client.take_invitation() {
            return room;
        }
        if let Some(error) = client.error.take() {
            assert!(error.contains("No room matches"), "{error}");
            // Replication is eventual: a freshly created private room may not
            // have reached this instance when the first lookup arrives.
            client.find(key, true).unwrap();
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn join_spectated(room: &nfm_net::rooms::Room, owner: u64) -> (Lobby, Lobby, PlayerSelection) {
    let selection = PlayerSelection {
        nickname: Some("Still me".into()),
        car: Some("2000tornados".into()),
        ..PlayerSelection::default()
    };
    let driver = Lobby::join_as(room.address, selection.clone(), owner, room.key.clone()).unwrap();
    let watcher = Lobby::spectate_as(
        room.address,
        PlayerSelection::default(),
        345,
        room.key.clone(),
    )
    .unwrap();
    (driver, watcher, selection)
}
#[test]
fn regional_directory_unifies_rooms_and_moves_a_waiting_room_without_new_identity() {
    let (mut a, seed) = instance(vec![]);
    let (mut b, _) = instance(vec![seed]);
    let mut browser_a = Client::connect(a.local_addr().unwrap()).unwrap();
    let mut browser_b = Client::connect(b.local_addr().unwrap()).unwrap();
    pump(
        &mut [&mut a, &mut b],
        &mut [&mut browser_a, &mut browser_b],
        &mut [],
        |c, _| c.iter().all(|c| c.connected()),
    );
    browser_a.create(true).unwrap();
    browser_b.create(false).unwrap();

    let mut created = invitations(&mut [&mut a, &mut b], &mut [&mut browser_a, &mut browser_b]);
    let room_b = created.pop().unwrap();
    let room_a = created.pop().unwrap();
    assert_ne!(room_a.id, room_b.id);
    pump(
        &mut [&mut a, &mut b],
        &mut [&mut browser_a, &mut browser_b],
        &mut [],
        |c, _| c.iter().all(|c| c.rooms.len() == 1),
    );
    assert_eq!(browser_a.rooms, browser_b.rooms);
    let invitation = find_eventually(&mut [&mut a, &mut b], &mut browser_a, &room_b.key);
    assert_eq!(invitation.server, b.local_addr().unwrap());
    let (mut driver, mut watcher, selection) = join_spectated(&room_a, browser_a.nonce);
    pump(
        &mut [&mut a, &mut b],
        &mut [&mut browser_a, &mut browser_b],
        &mut [&mut driver, &mut watcher],
        |_, l| {
            l.iter().all(|p| {
                p.view()
                    .is_some_and(|v| v.members.len() == 1 && v.spectators.len() == 1)
            })
        },
    );
    let custom = include_str!("../../../assets/cars/simple.rad").to_owned();
    let model = driver.share_car(custom.clone()).unwrap();
    driver.cache_content(vec![7; 200_000]).unwrap();
    pump(
        &mut [&mut a, &mut b],
        &mut [&mut browser_a, &mut browser_b],
        &mut [&mut driver, &mut watcher],
        |_, l| l.iter().all(|p| p.shared_cars().contains_key(&model)),
    );
    let old = driver.view().unwrap().clone();
    let identity = driver.local_id();
    let target = a.regional_peers()[0].id;
    a.drain_to(target).unwrap();
    pump(
        &mut [&mut a, &mut b],
        &mut [&mut browser_a, &mut browser_b],
        &mut [&mut driver, &mut watcher],
        |c, l| {
            c.iter().all(|c| c.address == b_address(&room_b))
                && l.iter()
                    .all(|p| p.host_addr() != room_a.address && p.view().is_some())
        },
    );
    assert_eq!(driver.local_id(), identity);
    assert_eq!(driver.shared_cars().get(&model), Some(&custom));
    assert_eq!(watcher.shared_cars().get(&model), Some(&custom));
    let view = driver.view().unwrap();
    assert_eq!(view.owner, old.owner);
    assert_eq!(view.settings, old.settings);
    assert_eq!(view.members[0].selection, selection);
    assert_eq!(view.spectators, old.spectators);
    assert!(!view.members[0].ready);
    pump(
        &mut [&mut a, &mut b],
        &mut [&mut browser_a, &mut browser_b],
        &mut [&mut driver, &mut watcher],
        |c, _| {
            c.iter().all(|c| {
                c.rooms.len() == 1
                    && c.rooms[0].id == room_a.id
                    && c.rooms[0].generation == room_a.generation + 1
            })
        },
    );
    pump(
        &mut [&mut a, &mut b],
        &mut [&mut browser_a, &mut browser_b],
        &mut [&mut driver, &mut watcher],
        |_, _| true,
    );
    let deadline = Instant::now() + Duration::from_secs(12);
    while !a.is_drained() {
        a.poll().unwrap();
        b.poll().unwrap();
        browser_a.poll().unwrap();
        browser_b.poll().unwrap();
        driver.poll().unwrap();
        watcher.poll().unwrap();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn b_address(room: &nfm_net::rooms::Room) -> SocketAddr {
    room.server
}
