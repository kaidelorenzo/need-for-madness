use super::*;

#[test]
fn lan_listing_uses_listener_identity_and_respects_visibility_after_controls_transfer() {
    let (mut host, mut guest, address) = casual_lobby();
    let announcement = |app: &App| {
        nearby::announcement(
            app.world()
                .resource::<network::NetworkMenu>()
                .lobby
                .as_ref()
                .unwrap(),
            false,
        )
    };
    assert!(announcement(&host).is_none(), "direct rooms start private");
    action(&mut host, Action::Visibility);
    let listed = announcement(&host).unwrap();
    assert_eq!(listed.bind, address);
    let owner = guest
        .world()
        .resource::<network::NetworkMenu>()
        .lobby
        .as_ref()
        .unwrap()
        .local_id();
    action(&mut host, Action::TransferHost(owner));
    pump_apps(&mut [&mut host, &mut guest], |apps| {
        apps.iter().all(|a| room_view(a).unwrap().owner == owner)
    });
    assert_eq!(announcement(&host).unwrap().id, listed.id);
    assert!(
        announcement(&guest).is_none(),
        "controls owner must not announce a nonexistent listener"
    );
    action(&mut guest, Action::Visibility);
    pump_apps(&mut [&mut host, &mut guest], |apps| {
        apps.iter().all(|a| !room_view(a).unwrap().listed)
    });
    assert!(announcement(&host).is_none());
}

/// Exercises real multicast discovery followed by the ordinary TCP lobby join.
#[test]
#[ignore = "requires local multicast; run explicitly on networking hosts"]
fn nearby_browser_discovers_a_public_game_and_joins_without_entering_an_address() {
    let (mut host, mut guest, _) = casual_lobby();
    action(&mut host, Action::Visibility);
    let id = host
        .world()
        .resource::<network::NetworkMenu>()
        .lobby
        .as_ref()
        .unwrap()
        .local_id();
    let mut browser = home_app();
    activate(
        &mut browser,
        navigation::Intent::Choose(network::Choice::JoinCasual),
    );
    activate(
        &mut browser,
        navigation::Intent::Choose(network::Choice::JoinCasual),
    );
    activate(&mut browser, navigation::Intent::Menu(Action::Nearby));
    assert_eq!(*browser.world().resource::<Page>(), Page::Nearby);
    pump_apps(&mut [&mut host, &mut guest, &mut browser], |apps| {
        apps[2]
            .world()
            .resource::<nearby::Nearby>()
            .game(id)
            .is_some()
    });
    activate(
        &mut browser,
        navigation::Intent::Menu(Action::SelectNearby(id)),
    );
    assert_eq!(*browser.world().resource::<Page>(), Page::NearbyDetails);
    activate(
        &mut browser,
        navigation::Intent::Menu(Action::JoinNearby(false)),
    );
    pump_apps(&mut [&mut host, &mut guest, &mut browser], |apps| {
        apps.iter()
            .all(|a| room_view(a).is_some_and(|v| v.members.len() == 3))
    });
    assert_eq!(*browser.world().resource::<Page>(), Page::Lobby);
    assert!(
        !browser
            .world()
            .resource::<network::NetworkMenu>()
            .lobby
            .as_ref()
            .unwrap()
            .is_spectator()
    );
}

#[test]
fn nearby_browser_back_returns_to_the_casual_connection_menu() {
    let mut app = home_app();
    activate(
        &mut app,
        navigation::Intent::Choose(network::Choice::JoinCasual),
    );
    activate(
        &mut app,
        navigation::Intent::Choose(network::Choice::JoinCasual),
    );
    activate(&mut app, navigation::Intent::Menu(Action::Nearby));
    assert_eq!(*app.world().resource::<Page>(), Page::Nearby);
    action(&mut app, Action::Back);
    assert_eq!(*app.world().resource::<Page>(), Page::Connection);
    assert_eq!(app.world().resource::<nearby::Nearby>().games, []);
}

#[test]
fn nearby_host_choices_explain_connections_and_back_restores_initial_focus() {
    use navigation::Intent;
    let mut app = home_app();
    *app.world_mut().resource_mut::<Page>() = Page::Nearby;
    app.update();
    activate(&mut app, Intent::Menu(Action::ChooseNearbyHost));
    assert_eq!(*app.world().resource::<Page>(), Page::NearbyHost);
    assert!(
        app.world()
            .resource::<network::NetworkMenu>()
            .lobby
            .is_none()
    );
    let tip = |app: &mut App| {
        app.world_mut()
            .query_filtered::<&Text, With<ui::StageTip>>()
            .single(app.world())
            .unwrap()
            .0
            .clone()
    };
    assert!(tip(&mut app).contains("already connected"));
    #[cfg(target_os = "linux")]
    {
        focus(&mut app, Intent::Menu(Action::HostHotspot));
        app.update();
        assert!(tip(&mut app).contains("interrupted"));
        focus(&mut app, Intent::Menu(Action::HostBluetooth));
        app.update();
        assert!(tip(&mut app).contains("No Wi-Fi"));
    }
    action(&mut app, Action::Back);
    assert_eq!(*app.world().resource::<Page>(), Page::Nearby);
    activate(&mut app, Intent::Menu(Action::ChooseNearbyHost));
    assert!(tip(&mut app).contains("already connected"));
    activate(&mut app, Intent::Menu(Action::HostNearby));
    assert_eq!(*app.world().resource::<Page>(), Page::Lobby);
    let room = room_view(&app).unwrap();
    assert!(room.listed);
    assert_eq!(room.kind, nfm_net::lobby::Kind::Casual);
}

/// Drive the actual menu and lobby over native message I/O, without IP endpoints.
#[test]
fn native_nearby_menu_connects_and_back_cancels_without_address_entry() {
    let (a, b, _tasks) = native_message_hubs();
    let mut host = home_app();
    host.world_mut().resource_mut::<nearby::Nearby>().hub = Some(a.clone());
    #[cfg(target_os = "linux")]
    {
        *host.world_mut().resource_mut::<Page>() = Page::Nearby;
        host.update();
        activate(
            &mut host,
            navigation::Intent::Menu(Action::ChooseNearbyHost),
        );
        activate(&mut host, navigation::Intent::Menu(Action::HostBluetooth));
    }
    #[cfg(not(target_os = "linux"))]
    {
        let mut network = host.world_mut().resource_mut::<network::NetworkMenu>();
        network.choice = network::Choice::HostCasual;
        network.native_host = Some(a);
        open_mode(&mut host);
        action(&mut host, Action::Visibility);
    }
    let id = room_view(&host).unwrap().members[0].id;
    let mut browser = home_app();
    browser.world_mut().resource_mut::<nearby::Nearby>().hub = Some(b);
    *browser.world_mut().resource_mut::<Page>() = Page::Nearby;
    pump_apps(&mut [&mut host, &mut browser], |apps| {
        apps[1]
            .world()
            .resource::<nearby::Nearby>()
            .game(id)
            .is_some()
    });
    activate(
        &mut browser,
        navigation::Intent::Menu(Action::SelectNearby(id)),
    );
    activate(
        &mut browser,
        navigation::Intent::Menu(Action::JoinNearby(false)),
    );
    assert_eq!(*browser.world().resource::<Page>(), Page::NearbyConnecting);
    let mut controls = browser.world_mut().query::<&navigation::Control>();
    assert!(
        !controls
            .iter(browser.world())
            .any(|c| c.intent == navigation::Intent::Entry)
    );
    action(&mut browser, Action::Back);
    assert_eq!(*browser.world().resource::<Page>(), Page::NearbyDetails);
    assert!(
        !browser
            .world()
            .resource::<network::NetworkMenu>()
            .connecting()
    );
    activate(
        &mut browser,
        navigation::Intent::Menu(Action::JoinNearby(false)),
    );
    pump_apps(&mut [&mut host, &mut browser], |apps| {
        apps.iter()
            .all(|app| room_view(app).is_some_and(|v| v.members.len() == 2))
    });
    assert_eq!(*browser.world().resource::<Page>(), Page::Lobby);
    assert!(
        room_view(&browser)
            .unwrap()
            .members
            .iter()
            .all(|m| m.address.native())
    );
}

fn native_message_hubs() -> (
    nfm_net::nearby::Hub,
    nfm_net::nearby::Hub,
    Vec<nfm_runtime::Task<()>>,
) {
    use nfm_nearby::radio::{Command, Event, Node};
    let (atx, arx) = async_channel::bounded(1024);
    let (btx, brx) = async_channel::bounded(1024);
    let (acmd, ain) = async_channel::bounded(1024);
    let (bcmd, bin) = async_channel::bounded(1024);
    let a = nfm_net::nearby::Hub::new(
        Node {
            id: 10,
            commands: acmd,
            events: arx,
        },
        nfm_net::protocol::VERSION,
    )
    .unwrap();
    let b = nfm_net::nearby::Hub::new(
        Node {
            id: 20,
            commands: bcmd,
            events: brx,
        },
        nfm_net::protocol::VERSION,
    )
    .unwrap();
    atx.try_send(Event::Connected(20)).unwrap();
    btx.try_send(Event::Connected(10)).unwrap();
    let mut tasks = Vec::new();
    for (id, commands, destination) in [(10, ain, btx), (20, bin, atx)] {
        tasks.push(
            nfm_runtime::spawn(async move {
                while let Ok(command) = commands.recv().await {
                    let event = match command {
                        Command::Send { bytes, .. } => Some(Event::Data { peer: id, bytes }),
                        Command::Advertise(Some(properties)) => Some(Event::Found {
                            peer: id,
                            properties,
                        }),
                        _ => None,
                    };
                    if let Some(event) = event
                        && destination.send(event).await.is_err()
                    {
                        break;
                    }
                }
            })
            .unwrap(),
        );
    }
    (a, b, tasks)
}
