use super::*;
fn free_address() -> std::net::SocketAddr {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
}
fn regional_service(
    peers: Vec<std::net::SocketAddr>,
) -> (nfm_server::Service, std::net::SocketAddr) {
    let public = free_address();
    let internal = free_address();
    let node = nfm_net::region::Node::with_secret(
        nfm_net::region::Config {
            name: "test-region".into(),
            bind: internal,
            advertise: internal,
            public,
            peers,
            secret_env: "NFM_TEST_SECRET".into(),
        },
        "regional-test-secret-at-least-32-bytes",
    )
    .unwrap();
    let service = nfm_server::Service::with_node(
        nfm_config::Server {
            bind: public,
            ..default()
        },
        nfm_content::RaceOptions::default(),
        Some(node),
    )
    .unwrap();
    (service, internal)
}
#[track_caller]
fn regional_wait(
    services: &mut [&mut nfm_server::Service],
    apps: &mut [&mut App],
    done: impl Fn(&[&mut App]) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut previous = Instant::now();
    loop {
        for service in services.iter_mut() {
            service.poll().unwrap();
        }
        let now = Instant::now();
        let elapsed = now.duration_since(previous);
        previous = now;
        for app in apps.iter_mut() {
            update_network_fixture(app, elapsed);
        }
        if done(apps) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "regional game flow stalled: {:?}",
            apps.iter()
                .map(|a| (
                    a.world().get_resource::<Page>(),
                    a.world()
                        .get_resource::<network::NetworkMenu>()
                        .and_then(|n| n.error.as_deref()),
                    a.world()
                        .get_resource::<Race>()
                        .map(|r| (r.current.frame, &r.error))
                ))
                .collect::<Vec<_>>()
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn await_drained(services: &mut [&mut nfm_server::Service], apps: &mut [&mut App]) {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut previous = Instant::now();
    while !services[0].is_drained() {
        for service in services.iter_mut() {
            service.poll().unwrap();
        }
        let now = Instant::now();
        let elapsed = now.duration_since(previous);
        previous = now;
        for app in apps.iter_mut() {
            update_network_fixture(app, elapsed);
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn browse(app: &mut App, address: std::net::SocketAddr) {
    app.world_mut()
        .resource_mut::<network::NetworkMenu>()
        .choice = network::Choice::Server;
    open_mode(app);
    app.world_mut()
        .resource_mut::<network::NetworkMenu>()
        .address = address.to_string();
    action(app, Action::Confirm);
}
fn setup_room(
    services: &mut [&mut nfm_server::Service],
    address_a: std::net::SocketAddr,
    address_b: std::net::SocketAddr,
) -> (App, App, App, u64) {
    let (mut host, mut guest, mut browser) = (home_app(), home_app(), home_app());
    browse(&mut host, address_a);
    browse(&mut guest, address_b);
    browse(&mut browser, address_b);
    regional_wait(
        services,
        &mut [&mut host, &mut guest, &mut browser],
        |apps| {
            apps.iter().all(|a| {
                a.world()
                    .resource::<network::NetworkMenu>()
                    .directory
                    .as_ref()
                    .is_some_and(nfm_net::rooms::Client::connected)
            })
        },
    );
    action(&mut host, Action::HostRoom);
    action(&mut host, Action::Visibility);
    action(&mut host, Action::CreateRoom);
    regional_wait(
        services,
        &mut [&mut host, &mut guest, &mut browser],
        |apps| {
            room_view(apps[0]).is_some()
                && apps[1]
                    .world()
                    .resource::<network::NetworkMenu>()
                    .directory
                    .as_ref()
                    .is_some_and(|d| d.rooms.len() == 1)
        },
    );
    let id = guest
        .world()
        .resource::<network::NetworkMenu>()
        .directory
        .as_ref()
        .unwrap()
        .rooms[0]
        .id;
    activate(&mut guest, navigation::Intent::Menu(Action::SelectRoom(id)));
    choose_room_role(&mut guest, false);
    regional_wait(
        services,
        &mut [&mut host, &mut guest, &mut browser],
        |apps| {
            apps[..2]
                .iter()
                .all(|a| room_view(a).is_some_and(|v| v.members.len() == 2) && ready(a.world()))
        },
    );
    (host, guest, browser, id)
}
fn start_race(services: &mut [&mut nfm_server::Service], apps: &mut [&mut App]) {
    ready_player(apps[0]);
    ready_player(apps[1]);
    regional_wait(services, apps, |apps| {
        apps[..2]
            .iter()
            .all(|a| room_view(a).is_some_and(nfm_net::lobby::View::can_start) && ready(a.world()))
    });
    action(apps[0], Action::Confirm);
    regional_wait(services, apps, |apps| {
        apps[..2].iter().all(|a| {
            a.world()
                .get_resource::<Race>()
                .is_some_and(|r| r.mode.ready() && r.current.frame > 10)
        })
    });
}
#[test]
#[ignore = "requires local networking; run just test-game-network"]
fn network_regional_races_stay_discoverable_during_drain_and_the_room_moves_after_return() {
    draining_race(false);
}
#[test]
#[ignore = "requires local networking; run just test-game-network"]
fn network_regional_races_retarget_when_the_replacement_drains_before_race_end() {
    draining_race(true);
}
fn draining_race(chain: bool) {
    let (mut a, seed) = regional_service(vec![]);
    let (mut b, _) = regional_service(vec![seed]);
    let (address_a, address_b) = (a.local_addr().unwrap(), b.local_addr().unwrap());
    let (mut host, mut guest, mut browser, id) =
        setup_room(&mut [&mut a, &mut b], address_a, address_b);
    let owner = room_view(&host).unwrap().owner;
    let (mut c, _) = regional_service(vec![seed]);
    let address_c = c.local_addr().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while a.regional_peers().len() != 2
        || b.regional_peers().len() != 2
        || c.regional_peers().len() != 2
    {
        a.poll().unwrap();
        b.poll().unwrap();
        c.poll().unwrap();
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    start_race(
        &mut [&mut a, &mut b, &mut c],
        &mut [&mut host, &mut guest, &mut browser],
    );
    let frame = host.world().resource::<Race>().current.frame;
    let destination = a
        .regional_peers()
        .iter()
        .find(|p| p.public == address_b)
        .unwrap()
        .id;
    a.drain_to(destination).unwrap();
    regional_wait(
        &mut [&mut a, &mut b, &mut c],
        &mut [&mut host, &mut guest, &mut browser],
        |apps| {
            apps[..2]
                .iter()
                .all(|a| a.world().resource::<Race>().current.frame > frame + 20)
                && apps[2]
                    .world()
                    .resource::<network::NetworkMenu>()
                    .directory
                    .as_ref()
                    .unwrap()
                    .rooms
                    .iter()
                    .any(|r| r.id == id && r.racing && r.server == address_a)
        },
    );
    let final_address = if chain {
        let destination = b
            .regional_peers()
            .iter()
            .find(|p| p.public == address_c)
            .unwrap()
            .id;
        b.drain_to(destination).unwrap();
        address_c
    } else {
        address_b
    };
    // Returning to the waiting room is the handoff boundary. No live physics is moved.
    host.world_mut()
        .resource_mut::<network::Session>()
        .request_return();
    regional_wait(
        &mut [&mut a, &mut b, &mut c],
        &mut [&mut host, &mut guest, &mut browser],
        |apps| {
            apps[..2].iter().all(|a| {
                let Some(n) = a.world().get_resource::<network::NetworkMenu>() else {
                    return false;
                };
                a.world().get_resource::<Page>() == Some(&Page::Lobby)
                    && n.lobby.as_ref().is_some_and(|l| {
                        l.directory() == Some(final_address)
                            && l.view()
                                .is_some_and(|v| v.members.len() == 2 && v.owner == owner)
                    })
                    && ready(a.world())
            })
        },
    );
    start_race(
        &mut [&mut a, &mut b, &mut c],
        &mut [&mut host, &mut guest, &mut browser],
    );
    await_drained(
        &mut [&mut a, &mut b, &mut c],
        &mut [&mut host, &mut guest, &mut browser],
    );
}
