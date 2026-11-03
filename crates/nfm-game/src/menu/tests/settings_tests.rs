use super::*;
use address_tests::tap;
use bevy::input::keyboard::Key;
use navigation::Intent;

fn type_rate(app: &mut App, text: &str) {
    address_tests::command(app, KeyCode::KeyA, "a");
    tap(
        app,
        KeyCode::Digit1,
        Key::Character(text.into()),
        Some(text),
    );
}

#[test]
fn native_tick_rate_entry_edits_validates_saves_and_cancels() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("menu.toml");
    let (store, preferences) = settings::Store::open(path.clone());
    let mut app = app_with_preferences(
        crate::default_game_config(),
        true,
        browse::Browser::default(),
        preferences,
    );
    app.insert_resource(store);
    app.world_mut()
        .spawn((Window::default(), bevy::window::PrimaryWindow));
    activate(&mut app, Intent::Settings);
    activate(&mut app, Intent::Menu(Action::EditTickRate));
    assert_eq!(*app.world().resource::<Page>(), Page::TickRate);
    type_rate(&mut app, "144");
    assert_eq!(app.world().resource::<settings::Panel>().tick_rate, "144");
    tap(&mut app, KeyCode::Home, Key::Home, None);
    tap(&mut app, KeyCode::ArrowRight, Key::ArrowRight, None);
    tap(&mut app, KeyCode::Delete, Key::Delete, None);
    assert_eq!(app.world().resource::<settings::Panel>().tick_rate, "14");
    tap(
        &mut app,
        KeyCode::Digit4,
        Key::Character("4".into()),
        Some("4"),
    );
    assert_eq!(app.world().resource::<settings::Panel>().tick_rate, "144");
    type_rate(&mut app, "1000");
    tap(&mut app, KeyCode::Enter, Key::Enter, None);
    assert_eq!(*app.world().resource::<Page>(), Page::TickRate);
    assert_eq!(app.world().resource::<settings::Values>().tick_hz, 120);
    assert!(
        app.world()
            .resource::<network::NetworkMenu>()
            .error
            .is_some()
    );
    type_rate(&mut app, "144");
    tap(&mut app, KeyCode::Enter, Key::Enter, None);
    assert!(app.world().resource::<settings::Panel>().open);
    assert_eq!(app.world().resource::<Defaults>().race.tick_hz, 144);
    assert_eq!(settings::Store::open(path.clone()).1.tick_hz, 144);
    activate(&mut app, Intent::Menu(Action::EditTickRate));
    type_rate(&mut app, "999");
    tap(&mut app, KeyCode::Enter, Key::Enter, None);
    tap(&mut app, KeyCode::Escape, Key::Escape, None);
    assert!(app.world().resource::<settings::Panel>().open);
    assert_eq!(app.world().resource::<settings::Values>().tick_hz, 144);
    assert!(
        app.world()
            .resource::<network::NetworkMenu>()
            .error
            .is_none()
    );
    assert_eq!(settings::Store::open(path).1.tick_hz, 144);
    activate(&mut app, Intent::CloseSettings);
    open_mode(&mut app);
    assert!(
        !app.world_mut()
            .query::<&navigation::Control>()
            .iter(app.world())
            .any(|control| control.intent == Intent::Menu(Action::EditTickRate))
    );
}

#[test]
fn newly_hosted_p2p_rooms_use_the_main_preference_without_a_room_rate_editor() {
    let preferences = nfm_config::Settings {
        tick_hz: 144,
        ..Default::default()
    };
    let mut host = app_with_preferences(
        crate::default_game_config(),
        true,
        browse::Browser::default(),
        preferences,
    );
    {
        let mut menu = host.world_mut().resource_mut::<network::NetworkMenu>();
        menu.choice = network::Choice::HostCasual;
        menu.address = "127.0.0.1:0".into();
    }
    for _ in 0..8 {
        if !host.world().resource::<Page>().is_navigation() {
            break;
        }
        action(&mut host, Action::Confirm);
    }
    assert!(
        !host.world().resource::<Page>().is_navigation(),
        "page={:?} error={:?}",
        host.world().resource::<Page>(),
        host.world().resource::<network::NetworkMenu>().error
    );
    wait(&mut host, |world| {
        world
            .resource::<network::NetworkMenu>()
            .lobby
            .as_ref()
            .and_then(nfm_net::lobby::Lobby::view)
            .is_some()
    });
    assert_eq!(room_view(&host).unwrap().settings.tick_hz, 144);
    let address = host
        .world()
        .resource::<network::NetworkMenu>()
        .lobby
        .as_ref()
        .unwrap()
        .host_addr();
    let mut guest = home_app();
    enter_casual(&mut guest, address, network::Choice::JoinCasual);
    pump_apps(&mut [&mut host, &mut guest], |apps| {
        apps.iter()
            .all(|app| room_view(app).is_some_and(|view| view.members.len() == 2))
    });
    assert_eq!(room_view(&guest).unwrap().settings.tick_hz, 144);
    assert_eq!(
        guest.world().resource::<settings::Values>().tick_hz,
        120,
        "joining does not rewrite the local preference"
    );
    assert!(
        !host
            .world_mut()
            .query::<&navigation::Control>()
            .iter(host.world())
            .any(|control| control.intent == Intent::Menu(Action::EditTickRate))
    );
}
