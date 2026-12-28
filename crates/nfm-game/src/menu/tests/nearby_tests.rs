use super::*;

fn lobby_hint(app: &mut App) -> String {
    app.world_mut()
        .query::<(&ui::Label, &Text)>()
        .iter(app.world())
        .find_map(|(label, text)| matches!(label, ui::Label::Hint).then(|| text.0.clone()))
        .unwrap()
}

#[test]
#[ignore = "requires local networking; run just test-game-network"]
fn network_lan_listing_uses_listener_identity_and_respects_visibility_after_controls_transfer() {
    let (mut host, mut guest, address) = casual_lobby();
    assert!(lobby_hint(&mut host).contains(&format!("Local port {} | ", address.port())));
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
        navigation::Intent::Choose(network::Choice::Nearby),
    );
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
fn nearby_browser_back_returns_to_multiplayer() {
    let mut app = home_app();
    activate(
        &mut app,
        navigation::Intent::Choose(network::Choice::JoinCasual),
    );
    let (commands, incoming) = async_channel::bounded(32);
    let (_events, events) = async_channel::bounded(32);
    let node = nfm_nearby::radio::Node {
        id: 42,
        commands,
        events,
    };
    let hub = nfm_net::nearby::Hub::new(node, nfm_net::protocol::VERSION).unwrap();
    app.world_mut()
        .resource_mut::<nearby::Nearby>()
        .inject_radio(nearby::NativeKind::Bluetooth, hub);
    activate(
        &mut app,
        navigation::Intent::Choose(network::Choice::Nearby),
    );
    assert_eq!(*app.world().resource::<Page>(), Page::Nearby);
    assert!(!incoming.is_closed());
    action(&mut app, Action::Back);
    pump_apps(&mut [&mut app], |_| incoming.is_closed());
    assert_eq!(*app.world().resource::<Page>(), Page::Multiplayer);
    assert_eq!(app.world().resource::<nearby::Nearby>().games, []);
}

#[test]
#[ignore = "requires local networking; run just test-game-network"]
fn network_nearby_host_choices_explain_connections_and_back_restores_initial_focus() {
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
    for platform in ["Windows", "Linux", "macOS"] {
        assert!(tip(&mut app).contains(platform));
    }
    #[cfg(target_os = "linux")]
    {
        focus(&mut app, Intent::Menu(Action::HostDirect));
        app.update();
        assert!(tip(&mut app).contains("nfm-wifi-direct"));
        assert!(tip(&mut app).contains("Wi-Fi and Wi-Fi Direct together"));
        assert!(!app.world().resource::<nearby::Nearby>().direct.searching());
    }
    focus(&mut app, Intent::Menu(Action::HostBluetooth));
    app.update();
    assert!(tip(&mut app).contains("No Wi-Fi"));
    for platform in ["Windows", "Linux", "macOS"] {
        assert!(tip(&mut app).contains(platform));
    }
    #[cfg(any(target_os = "linux", target_os = "windows"))]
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
    host.world_mut()
        .resource_mut::<nearby::Nearby>()
        .inject_radio(nearby::NativeKind::Bluetooth, a.clone());
    *host.world_mut().resource_mut::<Page>() = Page::Nearby;
    host.update();
    activate(
        &mut host,
        navigation::Intent::Menu(Action::ChooseNearbyHost),
    );
    activate(&mut host, navigation::Intent::Menu(Action::HostBluetooth));
    let id = room_view(&host).unwrap().members[0].id;
    let mut browser = home_app();
    browser
        .world_mut()
        .resource_mut::<nearby::Nearby>()
        .inject_radio(nearby::NativeKind::Bluetooth, b);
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
    let compatibility = browser
        .world_mut()
        .query_filtered::<&Text, With<ui::StageTip>>()
        .single(browser.world())
        .unwrap()
        .0
        .clone();
    assert!(compatibility.contains("No Wi-Fi"));
    for platform in ["Windows", "Linux", "macOS"] {
        assert!(compatibility.contains(platform));
    }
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
    for app in [&mut host, &mut browser] {
        let hint = lobby_hint(app);
        assert!(hint.contains("Bluetooth LE | "), "{hint}");
        assert!(!hint.contains("Local port"), "{hint}");
    }
    assert!(
        room_view(&browser)
            .unwrap()
            .members
            .iter()
            .all(|m| m.address.native())
    );
}

struct PendingJoin {
    app: App,
    incoming: async_channel::Receiver<nfm_nearby::radio::Command>,
    events: async_channel::Sender<nfm_nearby::radio::Event>,
    answer: futures::channel::oneshot::Receiver<()>,
}

fn pending_bluetooth_join() -> PendingJoin {
    use nfm_nearby::radio::{Command, Node};
    let (commands, incoming) = async_channel::bounded(32);
    let (events, output) = async_channel::bounded(32);
    let hub = nfm_net::nearby::Hub::new(
        Node {
            id: 42,
            commands,
            events: output,
        },
        nfm_net::protocol::VERSION,
    )
    .unwrap();
    let mut app = home_app();
    let mut nearby = app.world_mut().resource_mut::<nearby::Nearby>();
    nearby.inject_radio(nearby::NativeKind::Bluetooth, hub);
    nearby.selected = Some(nearby::Game {
        target: nearby::Target::Native {
            address: nfm_net::NativeAddress {
                node: 77,
                port: 7000,
            },
            radio: nearby::NativeKind::Bluetooth,
        },
        info: nfm_nearby::direct::Advertisement {
            id: 77,
            protocol: nfm_net::protocol::VERSION,
            title: "Connecting game".into(),
            port: 7000,
            players: 1,
            capacity: 8,
            racing: false,
        },
    });
    *app.world_mut().resource_mut::<Page>() = Page::NearbyDetails;
    action(&mut app, Action::JoinNearby(false));
    assert!(app.world().resource::<network::NetworkMenu>().connecting());
    let answer = {
        use nfm_nearby::radio::{PairingPrompt, PairingRequest};
        let (request, answer) = PairingRequest::channel(PairingPrompt::Compare("056701".into()));
        let request = std::cell::Cell::new(Some(request));
        pump_apps(&mut [&mut app], |apps| {
            while let Ok(command) = incoming.try_recv() {
                if let Command::PairOnJoin { peer, options } = command {
                    assert_eq!(peer, 77);
                    assert!(!options.keep);
                    assert!(options.prompts.try_send(request.take().unwrap()).is_ok());
                }
            }
            apps[0]
                .world()
                .resource::<nearby::Nearby>()
                .pairing
                .prompt()
                .is_some()
        });
        app.update();
        assert!(lobby_hint(&mut app).contains("056701"));
        assert!(
            app.world_mut()
                .query::<(&ui::Label, &Text)>()
                .iter(app.world())
                .any(|(label, text)| matches!(label, ui::Label::Context)
                    && text.0.contains("s left"))
        );
        assert_eq!(*app.world().resource::<Page>(), Page::NearbyConnecting);
        answer
    };
    PendingJoin {
        app,
        incoming,
        events,
        answer,
    }
}

#[test]
fn failed_join_dismisses_the_code_and_late_approval_cannot_hide_the_error() {
    use nfm_nearby::radio::Event;
    let PendingJoin {
        mut app,
        events,
        mut answer,
        incoming: _incoming,
    } = pending_bluetooth_join();
    let (id, _) = app
        .world()
        .resource::<nearby::Nearby>()
        .pairing
        .action()
        .unwrap();
    events
        .try_send(Event::ConnectionFailed {
            peer: 77,
            reason: "Bluetooth setup timed out".into(),
        })
        .unwrap();
    pump_apps(&mut [&mut app], |apps| {
        !apps[0]
            .world()
            .resource::<network::NetworkMenu>()
            .connecting()
    });
    assert!(answer.try_recv().is_err());
    assert!(
        app.world()
            .resource::<nearby::Nearby>()
            .pairing
            .action()
            .is_none()
    );
    action(&mut app, Action::ApprovePairing(id));
    assert!(lobby_hint(&mut app).contains("Bluetooth setup timed out"));
    action(&mut app, Action::Back);
    assert_eq!(*app.world().resource::<Page>(), Page::NearbyDetails);
}

#[test]
fn backing_out_of_native_setup_disconnects_the_carrier_before_late_completion() {
    use nfm_nearby::radio::{Command, Event};
    let PendingJoin {
        mut app,
        incoming,
        events,
        mut answer,
    } = pending_bluetooth_join();
    action(&mut app, Action::Back);
    assert!(answer.try_recv().is_err());
    assert_eq!(*app.world().resource::<Page>(), Page::NearbyDetails);
    nfm_runtime::block_on(async {
        let disconnected = async {
            while let Ok(command) = incoming.recv().await {
                if matches!(command, Command::Disconnect) {
                    return;
                }
            }
            panic!("native driver closed without disconnecting");
        };
        futures::pin_mut!(disconnected);
        assert!(matches!(
            futures::future::select(
                disconnected,
                Box::pin(nfm_runtime::sleep(Duration::from_secs(2)))
            )
            .await,
            futures::future::Either::Left(_)
        ));
    })
    .unwrap();
    events.try_send(Event::Connected(77)).unwrap();
    app.update();
    assert!(!app.world().resource::<network::NetworkMenu>().connecting());
    assert!(
        app.world()
            .resource::<network::NetworkMenu>()
            .lobby
            .is_none()
    );
}

#[test]
fn bluetooth_host_closes_only_on_terminal_radio_failure() {
    use nfm_nearby::radio::{Event, Node};
    let (commands, _input) = async_channel::bounded(32);
    let (events, output) = async_channel::bounded(32);
    let hub = nfm_net::nearby::Hub::bluetooth(
        Node {
            id: 10,
            commands,
            events: output,
        },
        nfm_net::protocol::VERSION,
    )
    .unwrap();
    let mut app = home_app();
    app.world_mut()
        .resource_mut::<nearby::Nearby>()
        .inject_radio(nearby::NativeKind::Bluetooth, hub);
    *app.world_mut().resource_mut::<Page>() = Page::NearbyHost;
    app.update();
    activate(&mut app, navigation::Intent::Menu(Action::HostBluetooth));
    pump_apps(&mut [&mut app], |apps| {
        *apps[0].world().resource::<Page>() == Page::Lobby
    });
    events
        .try_send(Event::ConnectionFailed {
            peer: 42,
            reason: "guest left".into(),
        })
        .unwrap();
    pump_apps(&mut [&mut app], |_| events.is_empty());
    app.update();
    assert!(
        app.world()
            .resource::<network::NetworkMenu>()
            .lobby
            .is_some()
    );
    events
        .try_send(Event::Failed("Pairing renewal failed".into()))
        .unwrap();
    pump_apps(&mut [&mut app], |apps| {
        *apps[0].world().resource::<Page>() == Page::Nearby
    });
    app.update();
    let menu = app.world().resource::<network::NetworkMenu>();
    assert!(menu.lobby.is_none());
    let message = "Bluetooth lobby closed. Pairing renewal failed";
    assert_eq!(menu.error.as_deref(), Some(message));
    assert_eq!(lobby_hint(&mut app), message);
}

#[cfg(target_os = "linux")]
#[test]
fn bluetooth_lobby_automatically_requests_pairing_and_preserves_guest_consent() {
    use nfm_nearby::radio::{Command, Event, HostPairing, Node};
    let (commands, input) = async_channel::bounded(32);
    let (events, output) = async_channel::bounded(32);
    let hub = nfm_net::nearby::Hub::new(
        Node {
            id: 10,
            commands,
            events: output,
        },
        nfm_net::protocol::VERSION,
    )
    .unwrap();
    let mut app = home_app();
    app.world_mut()
        .resource_mut::<nearby::Nearby>()
        .inject_radio(nearby::NativeKind::Bluetooth, hub.clone());
    *app.world_mut().resource_mut::<Page>() = Page::NearbyHost;
    app.update();
    activate(&mut app, navigation::Intent::Menu(Action::HostBluetooth));
    let policy_sent = std::cell::Cell::new(false);
    let prompt_sender = std::cell::RefCell::new(None);
    pump_apps(&mut [&mut app], |_| {
        while let Ok(command) = input.try_recv() {
            if let Command::HostPairings { keep } = command {
                policy_sent.set(!keep);
            }
            if let Command::AllowPairing(Some(sender)) = command {
                assert!(policy_sent.get());
                prompt_sender.replace(Some(sender));
                return true;
            }
        }
        false
    });
    let sender = prompt_sender.into_inner().unwrap();
    for policy in [
        HostPairing::Blocked,
        HostPairing::Temporary,
        HostPairing::Allowed,
        HostPairing::Failed,
    ] {
        events.try_send(Event::HostPairing(policy)).unwrap();
        pump_apps(&mut [&mut app], |_| hub.host_pairing() == Some(policy));
        app.update();
        let lobby = app
            .world()
            .resource::<network::NetworkMenu>()
            .lobby
            .as_ref()
            .unwrap();
        let nearby = app.world().resource::<nearby::Nearby>();
        assert_eq!(
            nearby.lobby_radio_notice(lobby).is_some(),
            policy != HostPairing::Allowed
        );
        assert_eq!(
            nearby.can_confirm_guest(lobby),
            policy == HostPairing::Temporary
        );
        if policy == HostPairing::Temporary {
            verify_guest_prompt(&mut app, &sender);
        }
        assert!(hub.error().is_none());
    }
    assert!(
        !std::iter::from_fn(|| input.try_recv().ok())
            .any(|c| matches!(c, Command::AllowPairing(_)))
    );
    events
        .try_send(Event::HostPairing(HostPairing::Temporary))
        .unwrap();
    pump_apps(&mut [&mut app], |_| {
        hub.host_pairing() == Some(HostPairing::Temporary)
    });
    // A still-advertised room must stop accepting requests away from
    // the lobby, then provide a fresh channel when the host returns.
    *app.world_mut().resource_mut::<Page>() = Page::Cars;
    app.update();
    assert!(sender.is_closed());
    *app.world_mut().resource_mut::<Page>() = Page::Lobby;
    app.update();
    let _worker = nfm_runtime::spawn(async move {
        let mut reopened = None;
        while let Ok(command) = input.recv().await {
            if let Command::AllowPairing(Some(sender)) = command {
                reopened = Some(sender);
                continue;
            }
            if matches!(command, Command::AllowPairing(None)) {
                assert!(reopened.is_some());
                events
                    .send(Event::HostPairing(HostPairing::Blocked))
                    .await
                    .unwrap();
                break;
            }
        }
    })
    .unwrap();
    app.world_mut().write_message(AppExit::Success);
    app.update();
    assert_eq!(hub.host_pairing(), Some(HostPairing::Blocked));
}

#[cfg(target_os = "linux")]
fn verify_guest_prompt(
    app: &mut App,
    sender: &async_channel::Sender<nfm_nearby::radio::PairingRequest>,
) {
    use nfm_nearby::radio::{PairingPrompt, PairingRequest};
    let _loading = app
        .world_mut()
        .resource_mut::<network::NetworkMenu>()
        .hold_received_for_test();
    for (prompt, expected, approve) in [
        (PairingPrompt::Compare("012345".into()), "012345", false),
        (PairingPrompt::Compare("012345".into()), "012345", true),
        (
            PairingPrompt::Incoming("guest".into()),
            "No code provided",
            false,
        ),
        (
            PairingPrompt::Incoming("guest".into()),
            "No code provided",
            true,
        ),
    ] {
        let (request, mut result) = PairingRequest::channel(prompt);
        assert!(sender.try_send(request).is_ok());
        pump_apps(&mut [app], |apps| {
            apps[0]
                .world()
                .resource::<nearby::Nearby>()
                .host_pairing
                .action()
                .is_some()
        });
        app.update();
        assert!(lobby_hint(app).contains(expected));
        let (id, _) = app
            .world()
            .resource::<nearby::Nearby>()
            .host_pairing
            .action()
            .unwrap();
        let decline = button(
            app,
            navigation::Intent::Menu(Action::GuestPairing(id, false)),
        );
        assert_eq!(
            app.world()
                .resource::<bevy::input_focus::InputFocus>()
                .get(),
            Some(decline)
        );
        if !approve && expected == "No code provided" {
            action(app, Action::Back);
            assert_eq!(*app.world().resource::<Page>(), Page::Lobby);
        } else {
            activate(
                app,
                navigation::Intent::Menu(Action::GuestPairing(id, approve)),
            );
        }
        assert_eq!(result.try_recv().ok(), approve.then_some(Some(())));
    }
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

#[test]
fn bluetooth_hotspot_listing_opens_wifi_setup_instead_of_a_native_lobby() {
    let (host, guest, _tasks) = native_message_hubs();
    let mut app = home_app();
    app.world_mut()
        .resource_mut::<nearby::Nearby>()
        .inject_radio(nearby::NativeKind::Bluetooth, guest);
    *app.world_mut().resource_mut::<Page>() = Page::Nearby;
    let mut properties = nfm_nearby::direct::Advertisement {
        id: host.id(),
        protocol: nfm_net::protocol::VERSION,
        title: "Hotspot".into(),
        port: nfm_nearby::bootstrap::PORT,
        players: 1,
        capacity: 7,
        racing: false,
    }
    .properties();
    properties.insert("bootstrap".into(), "1".into());
    host.command(nfm_nearby::radio::Command::Advertise(Some(properties)))
        .unwrap();
    pump_apps(&mut [&mut app], |apps| {
        apps[0]
            .world()
            .resource::<nearby::Nearby>()
            .game(host.id())
            .is_some()
    });
    let game = app
        .world()
        .resource::<nearby::Nearby>()
        .game(host.id())
        .unwrap();
    assert_eq!(game.transport_label(), "Wi-Fi via Bluetooth");
    assert!(game.description().contains("interrupted"));
    action(&mut app, Action::SelectNearby(host.id()));
    action(&mut app, Action::JoinNearby(true));
    assert_eq!(
        app.world().resource::<nearby::Nearby>().connection_status(),
        "Getting Wi-Fi details over Bluetooth..."
    );
    action(&mut app, Action::Back);
    assert_eq!(*app.world().resource::<Page>(), Page::NearbyDetails);
}

#[test]
fn wifi_visibility_never_publishes_a_lan_listing() {
    use nfm_net::{
        link::{Network, Wifi},
        lobby::{Kind, Lobby, Settings},
    };
    let link = Wifi::pending(0);
    let mut lobby = Lobby::host_on(
        Network::Wifi(link.clone()),
        link.address().unwrap().into(),
        Kind::Casual,
        Settings::default(),
        nfm_sim::player::PlayerSelection::default(),
    )
    .unwrap();
    assert!(lobby.view().unwrap().listed);
    let mut nearby = nearby::Nearby::default();
    nearby.wifi_mode = Some(nearby::WifiMode::Hotspot);
    assert_eq!(
        nearby.lobby_transport(&lobby).as_deref(),
        Some("Wi-Fi hotspot")
    );
    assert!(nearby::announcement(&lobby, false).is_none());
    link.activate(([127, 0, 0, 1], 0).into()).unwrap();
    for listed in [false, true] {
        lobby.set_listed(listed).unwrap();
        assert!(nearby::announcement(&lobby, false).is_none());
        assert!(nearby::announcement(&lobby, true).is_none());
    }
}
