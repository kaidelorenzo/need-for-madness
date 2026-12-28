use super::*;
use bevy::input::{
    ButtonState,
    keyboard::{Key, KeyboardInput},
};

fn address_app(choice: network::Choice) -> App {
    let mut app = home_app();
    app.world_mut()
        .spawn((Window::default(), bevy::window::PrimaryWindow));
    app.world_mut()
        .resource_mut::<network::NetworkMenu>()
        .choice = choice;
    open_mode(&mut app);
    assert_eq!(*app.world().resource::<Page>(), Page::Address);
    app
}
fn key(app: &mut App, code: KeyCode, logical: Key, text: Option<&str>, state: ButtonState) {
    app.world_mut().write_message(KeyboardInput {
        key_code: code,
        logical_key: logical,
        text: text.map(Into::into),
        state,
        repeat: false,
        window: Entity::PLACEHOLDER,
    });
    app.update();
}
pub(super) fn tap(app: &mut App, code: KeyCode, logical: Key, text: Option<&str>) {
    key(app, code, logical.clone(), text, ButtonState::Pressed);
    key(app, code, logical, None, ButtonState::Released);
}
pub(super) fn command(app: &mut App, code: KeyCode, character: &str) {
    let (modifier, logical) = if cfg!(target_os = "macos") {
        (KeyCode::SuperLeft, Key::Super)
    } else {
        (KeyCode::ControlLeft, Key::Control)
    };
    key(app, modifier, logical.clone(), None, ButtonState::Pressed);
    tap(app, code, Key::Character(character.into()), None);
    key(app, modifier, logical, None, ButtonState::Released);
}
fn value(app: &App) -> &str {
    &app.world().resource::<network::NetworkMenu>().address
}

#[test]
fn native_address_editing_keeps_the_cursor_selection_and_system_clipboard() {
    let mut app = address_app(network::Choice::Server);
    let entity = app
        .world_mut()
        .query_filtered::<Entity, With<text_entry::Field>>()
        .single(app.world())
        .unwrap();
    tap(
        &mut app,
        KeyCode::KeyE,
        Key::Character("example.org:7000".into()),
        Some("example.org:7000"),
    );
    assert_eq!(value(&app), "example.org:7000");
    assert!(
        app.world().get::<text_entry::Field>(entity).is_some(),
        "validation must preserve the editor entity"
    );
    tap(&mut app, KeyCode::Home, Key::Home, None);
    for _ in 0..7 {
        tap(&mut app, KeyCode::ArrowRight, Key::ArrowRight, None);
    }
    tap(
        &mut app,
        KeyCode::Minus,
        Key::Character("-test".into()),
        Some("-test"),
    );
    assert_eq!(value(&app), "example-test.org:7000");
    tap(&mut app, KeyCode::End, Key::End, None);
    key(
        &mut app,
        KeyCode::ShiftLeft,
        Key::Shift,
        None,
        ButtonState::Pressed,
    );
    for _ in 0..4 {
        tap(&mut app, KeyCode::ArrowLeft, Key::ArrowLeft, None);
    }
    key(
        &mut app,
        KeyCode::ShiftLeft,
        Key::Shift,
        None,
        ButtonState::Released,
    );
    tap(
        &mut app,
        KeyCode::Digit3,
        Key::Character("3456".into()),
        Some("3456"),
    );
    assert_eq!(value(&app), "example-test.org:3456");
    command(&mut app, KeyCode::KeyA, "a");
    command(&mut app, KeyCode::KeyC, "c");
    assert_eq!(
        app.world()
            .non_send::<crate::clipboard::Clipboard>()
            .read()
            .unwrap(),
        value(&app)
    );
    command(&mut app, KeyCode::KeyX, "x");
    assert_eq!(value(&app), "");
    app.world_mut()
        .non_send_mut::<crate::clipboard::Clipboard>()
        .set_text("[::1]:3456\n".into())
        .unwrap();
    command(&mut app, KeyCode::KeyV, "v");
    assert_eq!(value(&app), "[::1]:3456");
    tap(&mut app, KeyCode::Home, Key::Home, None);
    tap(&mut app, KeyCode::Delete, Key::Delete, None);
    assert_eq!(value(&app), "::1]:3456");
    assert!(app.world().get::<text_entry::Field>(entity).is_some());
}

#[test]
#[ignore = "requires local networking; run just test-game-network"]
fn network_server_hostname_connects_asynchronously_and_can_be_cancelled() {
    let server = TestRoomServer::new();
    let mut app = address_app(network::Choice::Server);
    app.world_mut()
        .resource_mut::<network::NetworkMenu>()
        .address = format!("localhost:{}", server.address.port());
    action(&mut app, Action::Confirm);
    assert_eq!(*app.world().resource::<Page>(), Page::Address);
    assert!(app.world().resource::<network::NetworkMenu>().connecting());
    wait(&mut app, |w| {
        w.resource::<network::NetworkMenu>()
            .directory
            .as_ref()
            .is_some_and(nfm_net::rooms::Client::connected)
    });
    assert_eq!(*app.world().resource::<Page>(), Page::Rooms);
    action(&mut app, Action::Back);
    app.world_mut()
        .resource_mut::<network::NetworkMenu>()
        .address = "localhost:3456".into();
    action(&mut app, Action::Confirm);
    action(&mut app, Action::Back);
    for _ in 0..5 {
        app.update();
    }
    assert!(!app.world().resource::<network::NetworkMenu>().connecting());
    assert!(
        app.world()
            .resource::<network::NetworkMenu>()
            .directory
            .is_none()
    );
    assert_eq!(*app.world().resource::<Page>(), Page::Multiplayer);
    action(&mut app, Action::Connected);
    assert_eq!(*app.world().resource::<Page>(), Page::Multiplayer);
}

#[test]
#[ignore = "requires local networking; run just test-game-network"]
fn network_server_browser_connects_to_an_ipv6_listener() {
    let mut service = nfm_server::Service::bind(
        nfm_config::Server {
            bind: "[::1]:0".parse().unwrap(),
            ..default()
        },
        nfm_content::RaceOptions::default(),
    )
    .unwrap();
    let mut app = address_app(network::Choice::Server);
    app.world_mut()
        .resource_mut::<network::NetworkMenu>()
        .address = service.local_addr().unwrap().to_string();
    action(&mut app, Action::Confirm);
    server_wait(&mut service, &mut [&mut app], |apps| {
        apps[0]
            .world()
            .resource::<network::NetworkMenu>()
            .directory
            .as_ref()
            .is_some_and(nfm_net::rooms::Client::connected)
    });
    assert_eq!(*app.world().resource::<Page>(), Page::Rooms);
}

// Graphical apps shape these editors in UiPlugin. Headless menu tests need the
// same Parley layout for cursor navigation, without rendering glyph atlases.
pub(super) fn shape_editors(
    mut fields: Query<&mut bevy::text::EditableText>,
    mut fonts: ResMut<bevy::text::FontCx>,
    mut layout: ResMut<bevy::text::LayoutCx>,
) {
    for mut field in &mut fields {
        field.editor_mut().refresh_layout(&mut fonts, &mut layout.0);
    }
}

#[test]
#[ignore = "requires local networking; run just test-game-network"]
fn network_p2p_players_join_using_hostnames_or_ipv6() {
    for bind in ["127.0.0.1:0", "[::1]:0"] {
        let mut host = home_app();
        {
            let mut menu = host.world_mut().resource_mut::<network::NetworkMenu>();
            menu.choice = network::Choice::HostCasual;
            menu.address = bind.into();
        }
        open_mode(&mut host);
        let endpoint = host
            .world()
            .resource::<network::NetworkMenu>()
            .lobby
            .as_ref()
            .unwrap()
            .host_addr()
            .socket()
            .unwrap();
        let mut guest = address_app(network::Choice::JoinCasual);
        guest
            .world_mut()
            .resource_mut::<network::NetworkMenu>()
            .address = if endpoint.is_ipv4() {
            format!("localhost:{}", endpoint.port())
        } else {
            endpoint.to_string()
        };
        action(&mut guest, Action::Confirm);
        pump_apps(&mut [&mut host, &mut guest], |apps| {
            apps.iter()
                .all(|app| room_view(app).is_some_and(|view| view.members.len() == 2))
        });
    }
}
