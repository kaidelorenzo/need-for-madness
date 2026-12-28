use super::*;
use address_tests::tap;
use bevy::input::keyboard::Key;
use navigation::Intent;

pub(super) fn type_value(app: &mut App, text: &str) {
    address_tests::command(app, KeyCode::KeyA, "a");
    tap(
        app,
        KeyCode::Digit1,
        Key::Character(text.into()),
        Some(text),
    );
}

fn preferences_app(path: &std::path::Path) -> App {
    let (store, preferences) = settings::Store::open(path.to_path_buf());
    let mut app = app_with_preferences(
        crate::default_game_config(),
        true,
        browse::Browser::default(),
        preferences,
    );
    app.insert_resource(store);
    app.world_mut()
        .spawn((Window::default(), bevy::window::PrimaryWindow));
    app
}

#[test]
fn native_tick_rate_entry_edits_validates_saves_and_cancels() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("menu.toml");
    let mut app = preferences_app(&path);
    activate(&mut app, Intent::Settings);
    activate(
        &mut app,
        Intent::Menu(Action::EditTiming(settings::Timing::Physics)),
    );
    assert_eq!(
        *app.world().resource::<Page>(),
        Page::Timing(settings::Timing::Physics)
    );
    type_value(&mut app, "144");
    assert_eq!(app.world().resource::<settings::Panel>().timing, "144");
    tap(&mut app, KeyCode::Home, Key::Home, None);
    tap(&mut app, KeyCode::ArrowRight, Key::ArrowRight, None);
    tap(&mut app, KeyCode::Delete, Key::Delete, None);
    assert_eq!(app.world().resource::<settings::Panel>().timing, "14");
    tap(
        &mut app,
        KeyCode::Digit4,
        Key::Character("4".into()),
        Some("4"),
    );
    assert_eq!(app.world().resource::<settings::Panel>().timing, "144");
    type_value(&mut app, "1000");
    tap(&mut app, KeyCode::Enter, Key::Enter, None);
    assert_eq!(
        *app.world().resource::<Page>(),
        Page::Timing(settings::Timing::Physics)
    );
    assert_eq!(app.world().resource::<settings::Values>().tick_hz, 120);
    assert!(
        app.world()
            .resource::<network::NetworkMenu>()
            .error
            .is_some()
    );
    type_value(&mut app, "144");
    tap(&mut app, KeyCode::Enter, Key::Enter, None);
    assert!(app.world().resource::<settings::Panel>().open);
    assert_eq!(app.world().resource::<Defaults>().race.tick_hz, 144);
    preferences_saved(&mut app);
    assert_eq!(settings::Store::open(path.clone()).1.tick_hz, 144);
    activate(
        &mut app,
        Intent::Menu(Action::EditTiming(settings::Timing::Physics)),
    );
    type_value(&mut app, "999");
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
            .any(|control| control.intent
                == Intent::Menu(Action::EditTiming(settings::Timing::Physics)))
    );
}

#[test]
#[ignore = "requires local networking; run just test-game-network"]
fn network_newly_hosted_p2p_rooms_use_the_main_preference_without_a_room_rate_editor() {
    let preferences = nfm_config::Settings {
        tick_hz: 144,
        ai_planning_interval_ticks: Some(6),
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
    assert_eq!(
        room_view(&host)
            .unwrap()
            .settings
            .ai_planning_interval_ticks,
        Some(6)
    );
    let address = host
        .world()
        .resource::<network::NetworkMenu>()
        .lobby
        .as_ref()
        .unwrap()
        .host_addr()
        .socket()
        .unwrap();
    let mut guest = home_app();
    enter_casual(&mut guest, address, network::Choice::JoinCasual);
    pump_apps(&mut [&mut host, &mut guest], |apps| {
        apps.iter()
            .all(|app| room_view(app).is_some_and(|view| view.members.len() == 2))
    });
    assert_eq!(room_view(&guest).unwrap().settings.tick_hz, 144);
    assert_eq!(
        room_view(&guest)
            .unwrap()
            .settings
            .ai_planning_interval_ticks,
        Some(6)
    );
    assert_eq!(
        guest
            .world()
            .resource::<settings::Values>()
            .ai_planning_interval_ticks,
        None
    );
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
            .any(|control| control.intent
                == Intent::Menu(Action::EditTiming(settings::Timing::Physics)))
    );
}

#[test]
#[allow(
    clippy::too_many_lines,
    reason = "One editor lifecycle verifies validation, cancellation, persistence and race launch together"
)]
fn planning_interval_editor_validates_persists_cancels_and_restores_auto() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("menu.toml");
    let mut app = preferences_app(&path);
    let edit = Intent::Menu(Action::EditTiming(settings::Timing::Planning));
    activate(&mut app, Intent::Settings);
    activate(&mut app, edit);
    assert_eq!(app.world().resource::<settings::Panel>().timing, "6");
    tap(&mut app, KeyCode::ArrowDown, Key::ArrowDown, None);
    for invalid in ["0", "241", "1.5", "auto"] {
        type_value(&mut app, invalid);
        tap(&mut app, KeyCode::Enter, Key::Enter, None);
        assert_eq!(
            *app.world().resource::<Page>(),
            Page::Timing(settings::Timing::Planning)
        );
        assert!(
            app.world()
                .resource::<network::NetworkMenu>()
                .error
                .is_some()
        );
        assert_eq!(
            app.world()
                .resource::<settings::Values>()
                .ai_planning_interval_ticks,
            None
        );
    }
    type_value(&mut app, "6");
    tap(&mut app, KeyCode::Enter, Key::Enter, None);
    assert!(app.world().resource::<settings::Panel>().open);
    assert_eq!(
        app.world()
            .resource::<Defaults>()
            .race
            .ai_planning_interval_ticks,
        Some(6)
    );
    preferences_saved(&mut app);
    assert_eq!(
        settings::Store::open(path.clone())
            .1
            .ai_planning_interval_ticks,
        Some(6)
    );
    let row = button(&mut app, edit);
    assert!(caption(&app, row).contains("20.0 Hz"));
    activate(&mut app, edit);
    type_value(&mut app, "12");
    tap(&mut app, KeyCode::Escape, Key::Escape, None);
    assert_eq!(
        app.world()
            .resource::<settings::Values>()
            .ai_planning_interval_ticks,
        Some(6)
    );
    activate(&mut app, edit);
    activate(&mut app, Intent::Menu(Action::AutoPlanning));
    preferences_saved(&mut app);
    assert_eq!(
        settings::Store::open(path.clone())
            .1
            .ai_planning_interval_ticks,
        None
    );
    assert_eq!(
        app.world()
            .resource::<Defaults>()
            .race
            .ai_planning_interval_ticks,
        None
    );
    activate(&mut app, edit);
    focus(&mut app, Intent::Entry);
    type_value(&mut app, "6");
    tap(&mut app, KeyCode::Enter, Key::Enter, None);
    preferences_saved(&mut app);
    drop(app);
    let (_, preferences) = settings::Store::open(path);
    let mut reopened = app_with_preferences(
        crate::default_game_config(),
        true,
        browse::Browser::default(),
        preferences,
    );
    assert_eq!(
        reopened
            .world()
            .resource::<Defaults>()
            .race
            .ai_planning_interval_ticks,
        Some(6)
    );
    open_mode(&mut reopened);
    wait(&mut reopened, ready);
    start_race(&mut reopened);
    wait(&mut reopened, World::contains_resource::<Race>);
    assert_eq!(
        reopened
            .world()
            .resource::<Race>()
            .definition
            .ai_planning_interval_ticks(),
        6
    );
}

#[test]
fn settings_controls_reuse_widgets_without_leaking_focus_or_activation() {
    use bevy::{
        input::gamepad::{RawGamepadButtonChangedEvent, RawGamepadEvent},
        input_focus::{InputFocus, tab_navigation::TabIndex},
        ui::Pressed,
        ui_widgets::{Activate, Button},
    };

    let mut app = home_app();
    let focused = |app: &App| app.world().resource::<InputFocus>().get();
    focus(&mut app, Intent::Settings);
    settings_key(&mut app, KeyCode::Enter);
    let first = button(&mut app, Intent::Menu(Action::Nickname));
    let hdr = button(&mut app, Intent::Setting(settings::Row::Hdr, true));
    let back = button(&mut app, Intent::CloseSettings);
    assert_eq!(focused(&app), Some(first));

    for alt in [KeyCode::AltLeft, KeyCode::AltRight] {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(alt);
        settings_key(&mut app, KeyCode::Tab);
        assert_eq!(focused(&app), Some(first));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(alt);
    }
    settings_key(&mut app, KeyCode::Tab);
    let timing = button(
        &mut app,
        Intent::Menu(Action::EditTiming(settings::Timing::Physics)),
    );
    assert_eq!(focused(&app), Some(timing));
    let pad = app.world_mut().spawn(Gamepad::default()).id();
    for value in [1.0, 0.0] {
        app.world_mut()
            .write_message(RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(
                pad,
                GamepadButton::DPadUp,
                value,
            )));
        app.update();
    }
    assert_eq!(focused(&app), Some(first));
    app.world_mut().entity_mut(hdr).insert(Pressed);
    settings_key(&mut app, KeyCode::Escape);
    assert!(!app.world().resource::<settings::Panel>().open);
    let hdr_widget = app.world().entity(hdr);
    assert!(!hdr_widget.contains::<Pressed>());
    assert!(!hdr_widget.contains::<Button>());
    assert!(!hdr_widget.contains::<TabIndex>());
    assert!(!hdr_widget.contains::<navigation::Control>());
    assert_ne!(focused(&app), Some(first));

    let hdr_value = app.world().resource::<settings::Values>().display.hdr;
    app.world_mut().trigger(Activate { entity: hdr });
    app.update();
    assert_eq!(
        app.world().resource::<settings::Values>().display.hdr,
        hdr_value
    );

    activate(&mut app, Intent::Settings);
    assert_eq!(focused(&app), Some(first));
    assert_eq!(button(&mut app, Intent::CloseSettings), back);
    for expected in [!hdr_value, hdr_value, !hdr_value] {
        activate(&mut app, Intent::Setting(settings::Row::Hdr, true));
        assert_eq!(
            app.world().resource::<settings::Values>().display.hdr,
            expected
        );
        assert_eq!(
            button(&mut app, Intent::Setting(settings::Row::Hdr, true)),
            hdr
        );
        let caption = if expected { "HDR: On" } else { "HDR: Off" };
        assert!(
            app.world()
                .get::<Children>(hdr)
                .unwrap()
                .iter()
                .any(|child| {
                    app.world()
                        .get::<Text>(child)
                        .is_some_and(|text| text.0.starts_with(caption))
                })
        );
    }
}

#[test]
fn resolution_uses_physical_pixels_and_restores_the_preference_after_resize() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("menu.toml");
    let mut app = preferences_app(&path);
    let resize = |app: &mut App, width| {
        let world = app.world_mut();
        let mut window = world.query::<&mut Window>().single_mut(world).unwrap();
        window.resolution.set_scale_factor(2.0);
        window.resolution.set_physical_resolution(width, 1440);
    };
    resize(&mut app, 2560);
    activate(&mut app, Intent::Settings);
    let setting = Intent::Setting(settings::Row::Resolution, true);
    let row = button(&mut app, setting);
    activate(&mut app, setting);
    assert!(caption(&app, row).contains("1/2 (1280×720)"));
    activate(&mut app, setting);
    assert!(caption(&app, row).contains("1/4 (640×360)"));
    resize(&mut app, 2561);
    app.update();
    assert!(caption(&app, row).contains("Native (2561×1440)"));
    resize(&mut app, 3840);
    app.update();
    assert!(caption(&app, row).contains("1/4 (960×360)"));
    activate(&mut app, Intent::CloseSettings);
    preferences_saved(&mut app);
    assert_eq!(settings::Store::open(path).1.display.render_divisor, 4);
}

#[test]
fn planning_buttons_preview_the_rate_and_keep_auto_separate_from_custom_ticks() {
    let directory = tempfile::tempdir().unwrap();
    let mut app = preferences_app(&directory.path().join("menu.toml"));
    let edit = Intent::Menu(Action::EditTiming(settings::Timing::Planning));
    let auto = Intent::Menu(Action::AutoPlanning);
    let save = Intent::Menu(Action::Confirm);
    activate(&mut app, Intent::Settings);
    activate(&mut app, edit);
    let auto_button = button(&mut app, auto);
    assert_eq!(
        app.world()
            .resource::<bevy::input_focus::InputFocus>()
            .get(),
        Some(auto_button)
    );
    assert!(caption(&app, auto_button).contains("6 ticks (20.0 Hz)"));
    activate(&mut app, Intent::Menu(Action::AdjustPlanning(true)));
    assert_eq!(app.world().resource::<settings::Panel>().timing, "7");
    let save_button = button(&mut app, save);
    assert!(caption(&app, save_button).contains("17.1 Hz"));
    assert_eq!(
        app.world()
            .resource::<settings::Values>()
            .ai_planning_interval_ticks,
        None
    );
    activate(&mut app, save);
    assert_eq!(
        app.world()
            .resource::<settings::Values>()
            .ai_planning_interval_ticks,
        Some(7)
    );
    activate(&mut app, edit);
    let entry = button(&mut app, Intent::Entry);
    assert_eq!(
        app.world()
            .resource::<bevy::input_focus::InputFocus>()
            .get(),
        Some(entry)
    );
    for (value, increase) in [("1", false), ("240", true)] {
        type_value(&mut app, value);
        activate(&mut app, Intent::Menu(Action::AdjustPlanning(increase)));
        assert_eq!(app.world().resource::<settings::Panel>().timing, value);
    }
    type_value(&mut app, "0");
    activate(&mut app, auto);
    assert_eq!(
        app.world()
            .resource::<settings::Values>()
            .ai_planning_interval_ticks,
        None
    );
}

#[test]
fn theme_styles_new_fields_and_updates_the_cursor_in_place() {
    use crate::menu::theme::{SystemTheme, Theme};
    let directory = tempfile::tempdir().unwrap();
    let mut app = preferences_app(&directory.path().join("menu.toml"));
    app.insert_resource(SystemTheme(Theme::Light));
    activate(&mut app, Intent::Settings);
    activate(
        &mut app,
        Intent::Menu(Action::EditTiming(settings::Timing::Physics)),
    );
    let field = button(&mut app, Intent::Entry);
    for (theme, ink) in [(Theme::Light, Color::BLACK), (Theme::Dark, Color::WHITE)] {
        app.insert_resource(SystemTheme(theme));
        app.update();
        let entity = app.world().entity(field);
        assert_eq!(entity.get::<TextColor>().unwrap().0, ink);
        assert_eq!(
            entity.get::<bevy::text::TextCursorStyle>().unwrap().color,
            ink
        );
        assert_eq!(
            entity.get::<BackgroundColor>().unwrap().0.to_srgba().red > 0.9,
            theme == Theme::Light
        );
    }
}
