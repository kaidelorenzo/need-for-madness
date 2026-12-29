use super::*;
use crate::{
    content::{ContentPlugin, ContentSourcesPlugin},
    race::{LocalPlayer, Race, RacePlugin},
};
use bevy::ecs::system::RunSystemOnce;
use std::time::{Duration, Instant};

fn home_app() -> App {
    launch_app(true)
}
fn launch_app(initially_open: bool) -> App {
    app_with_config(crate::default_game_config(), initially_open)
}
fn app_with_config(config: nfm_config::Config, initially_open: bool) -> App {
    app_with_browser(config, initially_open, browse::Browser::default())
}
fn app_with_browser(
    config: nfm_config::Config,
    initially_open: bool,
    browser: browse::Browser,
) -> App {
    let preferences = nfm_config::Settings {
        tick_hz: config.race.tick_hz,
        ai_planning_interval_ticks: config.race.ai_planning_interval_ticks,
        ..Default::default()
    };
    app_with_preferences(config, initially_open, browser, preferences)
}
fn app_with_preferences(
    mut config: nfm_config::Config,
    initially_open: bool,
    browser: browse::Browser,
    preferences: nfm_config::Settings,
) -> App {
    let configured_race = settings::ConfiguredRace(!initially_open);
    if initially_open {
        config.race.tick_hz = preferences.tick_hz;
        config.race.ai_planning_interval_ticks = preferences.ai_planning_interval_ticks;
    }
    let nfm_config::GameConfig {
        launch,
        player,
        assets,
    } = config.into_game().unwrap();
    let preferences = settings::Values::new(preferences);
    let sources = ContentSourcesPlugin::for_launch(&launch, assets.clone()).unwrap();
    let mut app = App::new();
    // Mirror VisibilityPlugin's mesh default in the headless menu.
    app.world_mut()
        .register_required_components::<Mesh3d, Visibility>();
    app.insert_resource(browser)
        .insert_resource(preferences)
        .insert_resource(configured_race);
    app.add_plugins(sources)
        .add_plugins((
            MinimalPlugins,
            bevy::asset::AssetPlugin::default(),
            bevy::input::InputPlugin,
            bevy::input_focus::InputDispatchPlugin,
        ))
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            Duration::from_millis(16),
        ))
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<StandardMaterial>>()
        .init_resource::<Assets<crate::presentation::CarMaterial>>()
        .insert_resource(LocalPlayer(player))
        .add_plugins((
            ContentPlugin,
            RacePlugin { launch, assets },
            MenuPlugin { initially_open },
            crate::presentation::PresentationPlugin,
        ));
    app.add_systems(
        PostUpdate,
        (
            bevy::ui::widget::update_editable_text_styles
                .after(bevy::text::load_font_assets_into_font_collection)
                .before(bevy::text::EditableTextSystems),
            address_tests::shape_editors.after(bevy::text::EditableTextSystems),
        ),
    );
    app.finish();
    app.cleanup();
    if initially_open {
        app.update();
        wait(&mut app, |world| {
            world.resource::<discovery::Discovery>().ready
        });
    }
    app
}
fn app() -> App {
    let mut app = home_app();
    open_mode(&mut app);
    app
}

fn wait(app: &mut App, done: impl Fn(&World) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done(app.world()) {
        app.update();
        assert!(Instant::now() < deadline, "menu loading timed out");
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn ready(world: &World) -> bool {
    world
        .get_resource::<PreviewStatus>()
        .is_some_and(|status| matches!(status, PreviewStatus::Ready))
}
fn preferences_saved(app: &mut App) {
    wait(app, |world| !world.resource::<settings::Store>().saving());
}
fn action(app: &mut App, action: Action) {
    app.world_mut().write_message(action);
    app.update();
}

#[test]
fn finished_track_waits_for_the_first_loading_frame_before_installing() {
    use preview_boot::FirstMenuFrame;
    let mut app = app();
    wait(&mut app, ready);
    let original = app.world().resource::<preview::Scene>().root;
    let first = FirstMenuFrame::default();
    app.insert_resource(first.clone());

    action(&mut app, Action::Next);
    wait(&mut app, |world| {
        world
            .get_resource::<preview::Building>()
            .is_some_and(preview::Building::finished)
    });
    app.update();
    assert!(!ready(app.world()));
    assert_eq!(app.world().resource::<preview::Scene>().root, original);
    action(&mut app, Action::Confirm);
    assert_eq!(*app.world().resource::<Page>(), Page::Tracks);

    first.submit_for_test();
    wait(&mut app, ready);
    assert_ne!(app.world().resource::<preview::Scene>().root, original);
    action(&mut app, Action::Confirm);
    assert_eq!(*app.world().resource::<Page>(), Page::Cars);
}

#[test]
fn returning_to_a_screen_restores_its_initial_focus_not_the_last_selection() {
    use bevy::input_focus::InputFocus;
    use navigation::Intent;
    let mut app = home_app();
    let initial = app.world().resource::<InputFocus>().get().unwrap();
    let initial = app
        .world()
        .get::<navigation::Control>(initial)
        .unwrap()
        .intent;
    focus(&mut app, Intent::Menu(Action::Controls));
    action(&mut app, Action::Controls);
    assert_eq!(*app.world().resource::<Page>(), Page::Controls);
    action(&mut app, Action::Back);
    assert_eq!(*app.world().resource::<Page>(), Page::Home);
    let entity = app.world().resource::<InputFocus>().get().unwrap();
    assert_eq!(
        app.world()
            .get::<navigation::Control>(entity)
            .unwrap()
            .intent,
        initial
    );
    focus(&mut app, Intent::Menu(Action::Controls));
    app.update();
    let entity = app.world().resource::<InputFocus>().get().unwrap();
    assert_eq!(
        app.world()
            .get::<navigation::Control>(entity)
            .unwrap()
            .intent,
        Intent::Menu(Action::Controls)
    );
}
fn start_race(app: &mut App) {
    if matches!(*app.world().resource::<Page>(), Page::Tracks | Page::Lobby) {
        action(app, Action::Confirm);
        assert_eq!(*app.world().resource::<Page>(), Page::Cars);
    }
    action(app, Action::Confirm);
    if app.world().contains_resource::<offline::Preparing>() {
        wait(app, |world| {
            !world.contains_resource::<offline::Preparing>()
        });
    }
}

#[test]
fn camera_finishes_without_blocking_and_waits_for_the_lineup() {
    let mut app = app();
    wait(&mut app, ready);
    action(&mut app, Action::Confirm);
    wait(&mut app, ready);
    let selection = *app.world().resource::<Selection>();
    let library = app.world().resource::<library::Library>();
    let options = app
        .world()
        .resource::<opponents::Pool>()
        .options(selection, &app.world().resource::<Defaults>().race, library)
        .unwrap()
        .with_players(&[library.player(selection, &app.world().resource::<LocalPlayer>().0)])
        .unwrap();
    let plan = LaunchPlan(options, nfm_sim::roster::PlayerCount::new(1).unwrap(), 0);
    let (pending, release) = offline::Preparing::controlled();
    app.insert_resource(pending);
    *app.world_mut().resource_mut::<Page>() = Page::Starting;
    for _ in 0..100 {
        app.update();
    }
    assert_eq!(*app.world().resource::<Page>(), Page::Starting);
    assert!(!app.world().contains_resource::<Race>());
    assert!(!app.world().contains_resource::<LaunchPlan>());
    release.send(Ok(plan)).ok().unwrap();
    wait(&mut app, |world| world.resource::<preview::Scene>().lineup);
    assert!(
        app.world()
            .contains_resource::<crate::race::startup::OfflinePreload>()
    );
    assert!(!app.world().contains_resource::<Race>());
    let opponents = app
        .world_mut()
        .query_filtered::<Entity, With<preview::GridArrival>>()
        .iter(app.world())
        .collect::<Vec<_>>();
    assert_eq!(opponents.len(), 6);
    let first_heights = opponents
        .iter()
        .map(|&entity| {
            assert!(app.world().get::<preview::GridArrival>(entity).is_some());
            app.world().get::<Transform>(entity).unwrap().translation.y
        })
        .collect::<Vec<_>>();
    for _ in 0..15 {
        app.update();
    }
    for (&entity, height) in opponents.iter().zip(first_heights) {
        assert!(app.world().get::<Transform>(entity).unwrap().translation.y < height);
    }
    assert!(!app.world().contains_resource::<Race>());
    wait(&mut app, World::contains_resource::<Race>);
    assert!(
        !app.world()
            .contains_resource::<crate::race::startup::OfflinePreload>()
    );
}

#[test]
fn failed_background_lineup_returns_to_car_selection_with_the_error() {
    let mut app = app();
    wait(&mut app, ready);
    action(&mut app, Action::Confirm);
    wait(&mut app, ready);
    let (pending, release) = offline::Preparing::controlled();
    app.insert_resource(pending);
    *app.world_mut().resource_mut::<Page>() = Page::Starting;
    release.send(Err("invalid custom car".into())).ok().unwrap();
    wait(&mut app, |world| *world.resource::<Page>() == Page::Cars);
    assert_eq!(
        app.world()
            .resource::<network::NetworkMenu>()
            .error
            .as_deref(),
        Some("invalid custom car")
    );
    assert!(!app.world().contains_resource::<Race>());
}

#[test]
fn escape_cancels_a_pending_offline_lineup() {
    let mut app = app();
    wait(&mut app, ready);
    action(&mut app, Action::Confirm);
    wait(&mut app, ready);
    let (pending, release) = offline::Preparing::controlled();
    app.insert_resource(pending);
    *app.world_mut().resource_mut::<Page>() = Page::Starting;
    settings_key(&mut app, KeyCode::Escape);
    assert_eq!(*app.world().resource::<Page>(), Page::Cars);
    assert!(!app.world().contains_resource::<offline::Preparing>());
    assert!(!app.world().contains_resource::<Race>());
    drop(release);
}
fn change_paint(app: &mut App) {
    wait(app, ready);
    action(app, Action::Paint(paint::Channel::Primary));
    action(app, Action::PaintHex([220, 55, 45]));
    action(app, Action::Back);
}
fn ready_player(app: &mut App) {
    if *app.world().resource::<Page>() == Page::Lobby {
        action(app, Action::Confirm);
    }
    action(app, Action::Ready);
}
fn assert_mixed_ai(profiles: &[nfm_sim::ai::config::Profile]) {
    use nfm_sim::ai::config::Profile;
    assert!(profiles.contains(&Profile::advanced_racer()));
    assert!(profiles.contains(&Profile::advanced_aggressor()));
    assert!(
        profiles
            .iter()
            .all(|profile| *profile == Profile::advanced_racer()
                || *profile == Profile::advanced_aggressor()
                || *profile == Profile::focused_racer()
                || *profile == Profile::advanced_hunter()
                || *profile == Profile::advanced_ambusher())
    );
}
fn assert_view(app: &App, camera: Entity, expected: Transform) {
    let view = app.world().get::<Transform>(camera).unwrap();
    assert!(
        view.translation.distance(expected.translation) < 0.001,
        "camera must retain the final menu view during countdown"
    );
    assert!(view.rotation.angle_between(expected.rotation) < 0.001);
}
#[test]
fn track_bounds_and_car_wrapping_launch_with_six_distinct_original_color_opponents() {
    let mut selection = Selection::default();
    browse::Browser::default().cycle(
        &mut selection,
        Page::Tracks,
        false,
        &library::Library::default(),
        &campaign::Campaigns::default(),
        network::Choice::Freeplay,
    );
    assert_eq!(selection.stage, 0);
    selection.stage = 26;
    browse::Browser::default().cycle(
        &mut selection,
        Page::Tracks,
        true,
        &library::Library::default(),
        &campaign::Campaigns::default(),
        network::Choice::Freeplay,
    );
    assert_eq!(selection.stage, 26);
    browse::Browser::default().cycle(
        &mut selection,
        Page::Cars,
        false,
        &library::Library::default(),
        &campaign::Campaigns::default(),
        network::Choice::Freeplay,
    );
    assert_eq!(selection.car, 15);
    let nfm_config::LaunchMode::Offline { race } =
        crate::default_game_config().into_game().unwrap().launch
    else {
        panic!("offline default");
    };
    let mut options = selection.options(&race);
    opponents::finalize(&mut options).unwrap();
    assert_eq!(options.cars[0], CAR_NAMES[15]);
    assert_eq!(options.bots, 6);
    assert_eq!(options.cars.len(), 7);
    assert_eq!(
        options
            .cars
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len(),
        7
    );
    assert!(
        options
            .cars
            .iter()
            .all(|car| CAR_NAMES.contains(&car.as_str()))
    );
    assert_eq!(options.paint.len(), 0);
    assert_mixed_ai(&options.ai);
}
#[test]
fn new_menu_races_choose_one_fresh_seed_before_launch_in_every_singleplayer_mode() {
    for choice in [
        network::Choice::Freeplay,
        network::Choice::Nfm1,
        network::Choice::Nfm2,
    ] {
        let mut app = home_app();
        let configured_seed = app.world().resource::<Defaults>().race.seed;
        let mut previous_seed = configured_seed;
        for _ in 0..2 {
            app.world_mut()
                .resource_mut::<network::NetworkMenu>()
                .choice = choice;
            open_mode(&mut app);
            wait(&mut app, ready);
            start_race(&mut app);
            assert_eq!(*app.world().resource::<Page>(), Page::Starting);
            let seed = app.world().resource::<LaunchPlan>().0.seed;
            assert_ne!(seed, previous_seed);
            for _ in 0..5 {
                app.update();
            }
            assert_eq!(app.world().resource::<LaunchPlan>().0.seed, seed);
            wait(&mut app, World::contains_resource::<Race>);
            assert_eq!(app.world().resource::<Race>().definition.seed(), seed);
            assert_eq!(
                app.world().resource::<Defaults>().race.seed,
                configured_seed
            );
            previous_seed = seed;
            app.world_mut()
                .resource_mut::<NextState<crate::race::RacePhase>>()
                .set(crate::race::RacePhase::Menu);
            app.update();
        }
    }
}

#[test]
fn stage_one_restores_daylight_after_a_night_preview() {
    let mut app = app();
    app.world_mut().resource_mut::<Selection>().stage = 7;
    app.update();
    wait(&mut app, ready);
    assert!(
        app.world()
            .resource::<nfm_sim::race::Track>()
            .atmosphere
            .lights_on
    );
    app.world_mut().resource_mut::<Selection>().stage = 0;
    app.update();
    wait(&mut app, ready);
    let track = app.world().resource::<nfm_sim::race::Track>();
    assert_eq!(track.name, "The Introductory Stage");
    assert_eq!(track.sky, [207, 232, 255]);
    assert!(!track.atmosphere.lights_on);
    assert!(!track.atmosphere.sky_flash);
    let sky = nfm_sim::scenery::snapped_color(track.sky, track.scenery.color_snap);
    let expected = Color::srgb_u8(sky[0], sky[1], sky[2]);
    assert_eq!(app.world().resource::<ClearColor>().0, expected);
    let camera = app.world().resource::<preview::Scene>().camera;
    let ambient = app.world().get::<AmbientLight>(camera).unwrap();
    assert_eq!(ambient.color, expected);
    assert_eq!(ambient.brightness, 5000.0);
    let (sun, shadows) = app
        .world_mut()
        .query::<(&DirectionalLight, &bevy::light::CascadeShadowConfig)>()
        .single(app.world())
        .unwrap();
    assert_eq!(sun.illuminance, 10000.0);
    assert!(sun.shadow_maps_enabled);
    assert_eq!(shadows.bounds, [60.0]);
}

#[test]
fn browsing_loads_real_content_without_starting_physics_and_launch_waits_for_descent() {
    let mut app = app();
    wait(&mut app, ready);
    assert_eq!(
        *app.world().resource::<State<RacePhase>>().get(),
        RacePhase::Menu
    );
    assert!(!app.world().contains_resource::<Race>());
    let mut scenery = app
        .world_mut()
        .query_filtered::<&Visibility, With<crate::presentation::OverviewScenery>>();
    assert!(scenery.iter(app.world()).count() > 0);
    assert!(
        scenery
            .iter(app.world())
            .all(|visibility| *visibility == Visibility::Inherited)
    );
    let first_root = app.world().resource::<preview::Scene>().root;
    let persistent_camera = app.world().resource::<preview::Scene>().camera;
    assert!(app.world().get::<ChildOf>(persistent_camera).is_none());
    action(&mut app, Action::Next);
    wait(&mut app, ready);
    let stage_two_root = app.world().resource::<preview::Scene>().root;
    assert_ne!(first_root, stage_two_root);
    assert_eq!(
        app.world().resource::<preview::Scene>().camera,
        persistent_camera
    );
    assert!(app.world().get_entity(first_root).is_err());
    action(&mut app, Action::Confirm);
    for _ in 0..90 {
        app.update();
    }
    let car_before = app.world().resource::<preview::Scene>().car;
    let framing_before = app.world().resource::<preview::Scene>().framing;
    action(&mut app, Action::Next);
    wait(&mut app, ready);
    let scene = app.world().resource::<preview::Scene>();
    assert_eq!(
        scene.root, stage_two_root,
        "car changes retain track geometry"
    );
    assert_ne!(scene.car, car_before);
    assert_eq!(scene.framing.car_focus, framing_before.car_focus);
    assert_eq!(scene.framing.car_offset, framing_before.car_offset);
    assert!(app.world().get_entity(car_before).is_err());
    assert!(!app.world().contains_resource::<Race>());
    action(&mut app, Action::Back);
    for _ in 0..90 {
        app.update();
    }
    let start_pose = app.world().resource::<preview::Scene>().framing.start;
    start_race(&mut app);
    assert_eq!(*app.world().resource::<Page>(), Page::Starting);
    let music = app.world().resource::<crate::audio::MenuMusic>();
    assert!(
        music.starting,
        "music changes when descent starts, before any Race exists"
    );
    assert_eq!(music.stage, "2");
    assert!(!app.world().contains_resource::<Race>());
    wait(&mut app, |world| world.resource::<preview::Scene>().lineup);
    assert!(app.world().resource::<preview::Scene>().lineup);
    let mut cars = app.world_mut().query::<&crate::presentation::CarVisual>();
    assert_eq!(cars.iter(app.world()).count(), 7);
    for _ in 0..30 {
        app.update();
    }
    assert!(
        !app.world().contains_resource::<Race>(),
        "descent must finish before countdown"
    );
    wait(&mut app, World::contains_resource::<Race>);
    let race = app.world().resource::<Race>();
    assert!(matches!(race.mode, crate::race::Mode::Offline(_)));
    assert_eq!(race.current.frame, 0, "browsing never advances simulation");
    assert_eq!(
        race.definition.track().name,
        nfm_content::Catalog::embedded().stage("2").unwrap().name
    );
    assert_eq!(
        race.definition.cars()[0].spec(),
        nfm_sim::car::BUILTIN_SPECS[1]
    );
    assert_eq!(race.definition.players().get(), 7);
    assert_eq!(race.definition.bot_count(), 6);
    assert_view(&app, persistent_camera, start_pose);
    for _ in 0..30 {
        app.update();
    }
    assert_view(&app, persistent_camera, start_pose);
    assert!(app.world().get::<Camera3d>(persistent_camera).is_some());
    assert_eq!(
        app.world_mut().query::<&Camera>().iter(app.world()).count(),
        1
    );
    assert!(!app.world().contains_resource::<Selection>());
    assert!(!app.world().contains_resource::<preview::Scene>());
    assert!(!app.world().contains_resource::<crate::audio::MenuMusic>());
    assert!(app.world().get_entity(stage_two_root).is_ok());
}

#[test]
fn preview_stays_covered_until_its_render_acknowledgement() {
    use crate::presentation::{PreviewGraphics, WaitForPreviewRenderer};
    let mut app = app();
    app.insert_resource(WaitForPreviewRenderer);
    wait(&mut app, World::contains_resource::<PreviewGraphics>);
    let overlay = app
        .world_mut()
        .query_filtered::<Entity, With<ui::Overlay>>()
        .single(app.world())
        .unwrap();
    let stage = app.world().resource::<preview::Scene>().root;
    assert_eq!(
        app.world().get::<Visibility>(stage),
        Some(&Visibility::Inherited)
    );
    assert!(!ready(app.world()));
    assert_eq!(
        app.world().get::<BackgroundColor>(overlay),
        Some(&BackgroundColor(Color::srgb(0.025, 0.035, 0.05)))
    );
    action(&mut app, Action::Confirm);
    assert_eq!(*app.world().resource::<Page>(), Page::Tracks);
    app.world()
        .resource::<PreviewGraphics>()
        .0
        .complete_for_test(Ok(()));
    app.update();
    assert!(ready(app.world()));
    assert_eq!(
        app.world().get::<BackgroundColor>(overlay),
        Some(&BackgroundColor(Color::NONE))
    );
    assert_eq!(app.world().resource::<preview::Scene>().root, stage);
    action(&mut app, Action::Confirm);
    assert_eq!(*app.world().resource::<Page>(), Page::Cars);
}

#[test]
fn buttons_replace_menu_shortcuts_and_failed_previews_cannot_launch() {
    let mut app = app();
    wait(&mut app, ready);
    for key in [KeyCode::KeyC, KeyCode::KeyP, KeyCode::F4] {
        settings_key(&mut app, key);
    }
    assert_eq!(*app.world().resource::<Page>(), Page::Tracks);
    assert!(!app.world().resource::<settings::Panel>().open);
    activate(&mut app, navigation::Intent::Menu(Action::Confirm));
    assert_eq!(*app.world().resource::<Page>(), Page::Cars);
    let car = app.world().resource::<Selection>().car;
    let focused_action = |app: &App| {
        app.world()
            .resource::<bevy::input_focus::InputFocus>()
            .get()
            .and_then(|entity| app.world().get::<navigation::Control>(entity))
            .map(|control| control.intent)
    };
    let focus = focused_action(&app);
    settings_key(&mut app, KeyCode::ArrowRight);
    assert_eq!(app.world().resource::<Selection>().car, (car + 1) % 16);
    assert_eq!(focused_action(&app), focus);
    settings_key(&mut app, KeyCode::Escape);
    assert_eq!(*app.world().resource::<Page>(), Page::Tracks);
    app.world_mut().resource_mut::<Selection>().stage = 99;
    app.update();
    wait(&mut app, |world| {
        matches!(world.resource::<PreviewStatus>(), PreviewStatus::Failed(_))
    });
    action(&mut app, Action::Confirm);
    assert_eq!(*app.world().resource::<Page>(), Page::Tracks);
    assert!(!app.world().contains_resource::<Race>());
    action(&mut app, Action::CycleCategory);
    wait(&mut app, ready);
    assert_eq!(
        *app.world().resource::<State<RacePhase>>().get(),
        RacePhase::Menu
    );
}

#[test]
fn native_buttons_and_focus_navigation_share_actions_and_back_paths() {
    use navigation::Intent;
    use network::Choice;
    let mut app = home_app();
    // Native widget activation is also emitted by Bevy's pointer-click handling.
    activate(&mut app, Intent::Choose(Choice::Freeplay));
    assert_eq!(*app.world().resource::<Page>(), Page::Singleplayer);
    settings_key(&mut app, KeyCode::ArrowDown);
    let focused = app
        .world()
        .resource::<bevy::input_focus::InputFocus>()
        .get()
        .unwrap();
    assert_eq!(
        app.world()
            .get::<navigation::Control>(focused)
            .unwrap()
            .intent,
        Intent::Choose(Choice::Nfm2)
    );
    settings_key(&mut app, KeyCode::Enter);
    assert_eq!(*app.world().resource::<Page>(), Page::Tracks);
    settings_key(&mut app, KeyCode::Escape);
    assert_eq!(*app.world().resource::<Page>(), Page::Singleplayer);
    settings_key(&mut app, KeyCode::Escape);
    assert_eq!(*app.world().resource::<Page>(), Page::Home);
    activate(&mut app, Intent::Menu(Action::Controls));
    assert_eq!(*app.world().resource::<Page>(), Page::Controls);
    settings_key(&mut app, KeyCode::Escape);
    assert_eq!(*app.world().resource::<Page>(), Page::Home);
    assert_eq!(app.world().resource::<Messages<AppExit>>().len(), 0);
}

#[test]
fn controller_can_browse_choose_a_car_and_start_without_keyboard_input() {
    use bevy::input::gamepad::{RawGamepadButtonChangedEvent, RawGamepadEvent};
    let mut app = app();
    wait(&mut app, ready);
    let pad = app.world_mut().spawn(Gamepad::default()).id();
    let tap =
        |app: &mut App, button| {
            app.world_mut().write_message(RawGamepadEvent::Button(
                RawGamepadButtonChangedEvent::new(pad, button, 1.0),
            ));
            app.update();
            app.world_mut().write_message(RawGamepadEvent::Button(
                RawGamepadButtonChangedEvent::new(pad, button, 0.0),
            ));
            app.update();
        };
    tap(&mut app, GamepadButton::RightTrigger);
    wait(&mut app, ready);
    assert_eq!(app.world().resource::<Selection>().stage, 1);
    tap(&mut app, GamepadButton::DPadDown);
    assert_eq!(app.world().resource::<Selection>().stage, 1);
    focus(&mut app, navigation::Intent::Menu(Action::Confirm));
    tap(&mut app, GamepadButton::South);
    assert_eq!(*app.world().resource::<Page>(), Page::Cars);
    tap(&mut app, GamepadButton::RightTrigger);
    wait(&mut app, ready);
    assert_eq!(app.world().resource::<Selection>().car, 1);
    tap(&mut app, GamepadButton::East);
    assert_eq!(*app.world().resource::<Page>(), Page::Tracks);
    activate(&mut app, navigation::Intent::Menu(Action::Confirm));
    focus(&mut app, navigation::Intent::Menu(Action::Confirm));
    tap(&mut app, GamepadButton::South);
    assert_eq!(*app.world().resource::<Page>(), Page::Starting);
    assert!(app.world().resource::<crate::audio::MenuMusic>().starting);
    assert!(!app.world().contains_resource::<Race>());
}

#[test]
fn keyboard_navigation_reacquires_focus_after_clicking_the_background() {
    use bevy::input_focus::{AcquireFocus, InputFocus};
    let mut app = home_app();
    let window = app.world_mut().spawn(Window::default()).id();
    let background = app.world_mut().spawn(ChildOf(window)).id();
    app.world_mut().trigger(AcquireFocus {
        focused_entity: background,
        window,
    });
    app.update();
    assert_eq!(app.world().resource::<InputFocus>().get(), None);
    settings_key(&mut app, KeyCode::ArrowDown);
    let first = app.world().resource::<InputFocus>().get().unwrap();
    assert!(
        app.world()
            .get::<navigation::Control>(first)
            .unwrap()
            .enabled
    );
    settings_key(&mut app, KeyCode::ArrowDown);
    let next = app.world().resource::<InputFocus>().get().unwrap();
    assert_ne!(first, next);
    settings_key(&mut app, KeyCode::Enter);
    assert_eq!(*app.world().resource::<Page>(), Page::Multiplayer);
}

#[test]
fn device_hints_change_in_place_without_replacing_buttons_or_focus() {
    use bevy::input::gamepad::{RawGamepadButtonChangedEvent, RawGamepadEvent};
    use navigation::Intent;
    let mut app = app();
    wait(&mut app, ready);
    let previous = button(&mut app, Intent::Menu(Action::Previous));
    let back = button(&mut app, Intent::Menu(Action::Back));
    let start = button(&mut app, Intent::Menu(Action::Confirm));
    focus(&mut app, Intent::Menu(Action::Confirm));
    app.update();
    assert!(
        caption(&app, previous).ends_with(
            &app.world()
                .resource::<crate::input::Prompts>()
                .badge(crate::input::PromptAction::Previous)
        )
    );
    assert!(
        caption(&app, back).ends_with(
            &app.world()
                .resource::<crate::input::Prompts>()
                .badge(crate::input::PromptAction::Back)
        )
    );
    assert!(
        caption(&app, start).ends_with(
            &app.world()
                .resource::<crate::input::Prompts>()
                .badge(crate::input::PromptAction::Select)
        )
    );
    let pad = app.world_mut().spawn(Gamepad::default()).id();
    // An otherwise unassigned menu button changes the prompt device, not the menu.
    app.world_mut()
        .write_message(RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(
            pad,
            GamepadButton::West,
            1.0,
        )));
    app.update();
    assert_eq!(button(&mut app, Intent::Menu(Action::Previous)), previous);
    assert_eq!(
        app.world()
            .resource::<bevy::input_focus::InputFocus>()
            .get(),
        Some(start)
    );
    assert!(caption(&app, previous).ends_with("[Left Bumper]"));
    assert!(caption(&app, back).ends_with("[East Button]"));
    assert!(caption(&app, start).ends_with("[South Button]"));
    app.world_mut()
        .write_message(bevy::input::mouse::MouseMotion {
            delta: Vec2::new(4.0, 0.0),
        });
    app.update();
    assert_eq!(button(&mut app, Intent::Menu(Action::Back)), back);
    assert!(
        caption(&app, previous).ends_with(
            &app.world()
                .resource::<crate::input::Prompts>()
                .badge(crate::input::PromptAction::Previous)
        )
    );
    assert!(
        caption(&app, back).ends_with(
            &app.world()
                .resource::<crate::input::Prompts>()
                .badge(crate::input::PromptAction::Back)
        )
    );
}

#[test]
fn pause_buttons_support_focus_controls_back_and_resume() {
    use crate::race::{PauseChoice, PausePage, RaceUi};
    use navigation::Intent;
    let mut app = app();
    wait(&mut app, ready);
    start_race(&mut app);
    wait(&mut app, World::contains_resource::<Race>);
    settings_key(&mut app, KeyCode::Escape);
    assert!(app.world().resource::<Time<Virtual>>().is_paused());
    focus(&mut app, Intent::Pause(PauseChoice::Resume));
    settings_key(&mut app, KeyCode::ArrowDown);
    let focused = app
        .world()
        .resource::<bevy::input_focus::InputFocus>()
        .get()
        .unwrap();
    assert_eq!(
        app.world()
            .get::<navigation::Control>(focused)
            .unwrap()
            .intent,
        Intent::Pause(PauseChoice::Restart)
    );
    activate(&mut app, Intent::Pause(PauseChoice::Controls));
    assert_eq!(app.world().resource::<RaceUi>().page, PausePage::Controls);
    activate(&mut app, Intent::PauseBack);
    assert_eq!(app.world().resource::<RaceUi>().page, PausePage::Menu);
    activate(&mut app, Intent::Pause(PauseChoice::Resume));
    assert_eq!(app.world().resource::<RaceUi>().page, PausePage::Closed);
    assert!(!app.world().resource::<Time<Virtual>>().is_paused());
}

#[test]
fn controller_can_restart_from_pause_and_with_the_left_bumper() {
    use crate::race::{PausePage, RaceUi};
    use bevy::input::gamepad::{RawGamepadButtonChangedEvent, RawGamepadEvent};
    let mut app = app();
    wait(&mut app, ready);
    start_race(&mut app);
    wait(&mut app, World::contains_resource::<Race>);
    let pad = app.world_mut().spawn(Gamepad::default()).id();
    let tap = |app: &mut App, button| {
        for value in [1.0, 0.0] {
            app.world_mut().write_message(RawGamepadEvent::Button(
                RawGamepadButtonChangedEvent::new(pad, button, value),
            ));
            app.update();
        }
    };
    tap(&mut app, GamepadButton::Start);
    assert_eq!(app.world().resource::<RaceUi>().page, PausePage::Menu);
    tap(&mut app, GamepadButton::DPadDown);
    let focused = app
        .world()
        .resource::<bevy::input_focus::InputFocus>()
        .get()
        .unwrap();
    assert_eq!(
        app.world()
            .get::<navigation::Control>(focused)
            .unwrap()
            .intent,
        navigation::Intent::Pause(crate::race::PauseChoice::Restart)
    );
    tap(&mut app, GamepadButton::South);
    wait(&mut app, |world| {
        world.resource::<Race>().current.race.restart.round == 1
    });
    assert!(!app.world().resource::<RaceUi>().is_open());
    assert!(!app.world().resource::<Time<Virtual>>().is_paused());
    tap(&mut app, GamepadButton::LeftTrigger);
    wait(&mut app, |world| {
        world.resource::<Race>().current.race.restart.round == 2
    });
    // A held bumper requests just once, rather than restarting each new round.
    app.world_mut()
        .write_message(RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(
            pad,
            GamepadButton::LeftTrigger,
            1.0,
        )));
    wait(&mut app, |world| {
        world.resource::<Race>().current.race.restart.round == 3
    });
    for _ in 0..30 {
        app.update();
    }
    assert_eq!(app.world().resource::<Race>().current.race.restart.round, 3);
}

#[test]
fn rapid_key_taps_are_not_coalesced_and_only_the_latest_selection_is_loaded() {
    use bevy::input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    };
    let mut app = app();
    wait(&mut app, ready);
    for _ in 0..3 {
        for state in [ButtonState::Pressed, ButtonState::Released] {
            app.world_mut().write_message(KeyboardInput {
                key_code: KeyCode::ArrowRight,
                logical_key: Key::ArrowRight,
                state,
                text: None,
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
        }
    }
    app.update();
    assert_eq!(app.world().resource::<Selection>().stage, 3);

    wait(&mut app, ready);
    assert_eq!(app.world().resource::<preview::Scene>().selection.stage, 3);
}

#[test]
fn loading_hides_previous_geometry_but_keeps_the_sky_and_transparent_menu() {
    let mut app = app();
    wait(&mut app, ready);
    let root = app.world().resource::<preview::Scene>().root;
    let camera = app.world().resource::<preview::Scene>().camera;
    let sky = app.world().resource::<ClearColor>().0;
    app.world_mut().resource_mut::<Selection>().stage = 3;
    // Observe the request frame before any asynchronous completion can replace it.
    app.world_mut().run_system_once(preview::request).unwrap();
    app.world_mut().run_system_once(ui::update).unwrap();
    assert!(matches!(
        app.world().resource::<PreviewStatus>(),
        PreviewStatus::Loading
    ));
    assert_eq!(
        *app.world().get::<Visibility>(root).unwrap(),
        Visibility::Hidden
    );
    assert!(app.world().get::<Camera3d>(camera).is_some());
    assert_eq!(app.world().resource::<ClearColor>().0, sky);
    let mut overlay = app
        .world_mut()
        .query_filtered::<&BackgroundColor, With<ui::Overlay>>();
    assert_eq!(overlay.single(app.world()).unwrap().0, Color::NONE);
    let mut texts = app.world_mut().query::<(&ui::Label, &Text)>();
    assert!(
        texts
            .iter(app.world())
            .any(|(label, text)| matches!(label, ui::Label::Title)
                && text.0 == app.world().resource::<library::Library>().stages[3].label)
    );
    wait(&mut app, ready);
    assert_eq!(
        *app.world()
            .get::<Visibility>(app.world().resource::<preview::Scene>().root)
            .unwrap(),
        Visibility::Inherited
    );
    let mut overlay = app
        .world_mut()
        .query_filtered::<&BackgroundColor, With<ui::Overlay>>();
    assert_eq!(overlay.single(app.world()).unwrap().0, Color::NONE);
}

#[test]
fn browsing_while_geometry_is_preparing_updates_labels_and_discards_the_old_job() {
    let mut app = app();
    wait(&mut app, ready);
    let original_root = app.world().resource::<preview::Scene>().root;
    action(&mut app, Action::Next);
    wait(&mut app, World::contains_resource::<preview::Building>);
    // Input and text update while a previous selection's real geometry task is
    // pending, rather than waiting for that preview to become visible first.
    for _ in 0..3 {
        app.world_mut().write_message(Action::Next);
    }
    app.update();
    assert_eq!(app.world().resource::<Selection>().stage, 4);
    assert!(matches!(
        app.world().resource::<PreviewStatus>(),
        PreviewStatus::Loading
    ));
    assert_eq!(app.world().resource::<preview::Scene>().root, original_root);
    let mut texts = app.world_mut().query::<(&ui::Label, &Text)>();
    assert!(
        texts
            .iter(app.world())
            .any(|(label, text)| matches!(label, ui::Label::Title)
                && text.0 == app.world().resource::<library::Library>().stages[4].label)
    );
    wait(&mut app, ready);
    assert_eq!(app.world().resource::<preview::Scene>().selection.stage, 4);
    assert!(!app.world().contains_resource::<preview::Building>());
    assert!(app.world().get_entity(original_root).is_err());
}

fn open_mode(app: &mut App) {
    while app.world().resource::<Page>().is_navigation() {
        action(app, Action::Confirm);
    }
}

#[test]
fn menu_stays_responsive_while_content_discovery_is_pending() {
    let mut app = home_app();
    app.world_mut().resource_mut::<discovery::Discovery>().ready = false;
    app.update();
    action(&mut app, Action::Confirm);
    assert_eq!(*app.world().resource::<Page>(), Page::Singleplayer);
    action(&mut app, Action::Confirm);
    assert_eq!(*app.world().resource::<Page>(), Page::Singleplayer);
    let loading = app
        .world_mut()
        .query::<(&ui::Label, &Text)>()
        .iter(app.world())
        .any(|(label, text)| matches!(label, ui::Label::Hint) && text.0.contains("Loading tracks"));
    assert!(loading);
    action(&mut app, Action::Back);
    assert_eq!(*app.world().resource::<Page>(), Page::Home);
    action(&mut app, Action::Controls);
    assert_eq!(*app.world().resource::<Page>(), Page::Controls);
    action(&mut app, Action::Back);
    app.world_mut().resource_mut::<discovery::Discovery>().ready = true;
    action(&mut app, Action::Confirm);
    action(&mut app, Action::Confirm);
    assert_eq!(*app.world().resource::<Page>(), Page::Tracks);
}

#[test]
fn home_navigation_is_hierarchical_and_back_retraces_it() {
    let mut app = home_app();
    assert_eq!(*app.world().resource::<Page>(), Page::Home);
    action(&mut app, Action::Confirm);
    assert_eq!(*app.world().resource::<Page>(), Page::Singleplayer);
    for choice in [
        network::Choice::Freeplay,
        network::Choice::Nfm1,
        network::Choice::Nfm2,
    ] {
        assert_eq!(
            app.world().resource::<network::NetworkMenu>().choice,
            choice
        );
        action(&mut app, Action::Next);
    }
    action(&mut app, Action::Back);
    action(&mut app, Action::Next);
    action(&mut app, Action::Confirm);
    assert_eq!(*app.world().resource::<Page>(), Page::Multiplayer);
    action(&mut app, Action::Confirm);
    assert_eq!(*app.world().resource::<Page>(), Page::Connection);
    action(&mut app, Action::Confirm);
    assert_eq!(*app.world().resource::<Page>(), Page::Address);
    app.world_mut()
        .resource_mut::<network::NetworkMenu>()
        .address = "invalid".into();
    action(&mut app, Action::Confirm);
    assert_eq!(*app.world().resource::<Page>(), Page::Address);
    assert!(
        app.world()
            .resource::<network::NetworkMenu>()
            .error
            .is_none()
    );
    for expected in [Page::Connection, Page::Multiplayer, Page::Home] {
        action(&mut app, Action::Back);
        assert_eq!(*app.world().resource::<Page>(), expected);
    }
}

#[test]
fn join_connect_requires_a_valid_host_address() {
    for choice in [network::Choice::Server, network::Choice::JoinCasual] {
        let mut app = home_app();
        app.world_mut()
            .resource_mut::<network::NetworkMenu>()
            .choice = choice;
        open_mode(&mut app);
        assert_eq!(*app.world().resource::<Page>(), Page::Address);
        for (address, valid) in [
            ("", false),
            (" ", false),
            ("invalid host", false),
            ("localhost", true),
            ("race.example.org:7001", true),
            ("0.0.0.0", false),
            ("127.0.0.1:0", false),
            ("192.168.1.2:99999", false),
            ("127.0.0.1", true),
            ("192.168.1.10:7001", true),
            ("::1", true),
            ("[::1]:7001", true),
        ] {
            app.world_mut()
                .resource_mut::<network::NetworkMenu>()
                .address = address.into();
            app.update();
            let mut controls = app.world_mut().query::<(Entity, &navigation::Control)>();
            let (button, enabled) = controls
                .iter(app.world())
                .find(|(_, c)| c.intent == navigation::Intent::Menu(Action::Confirm))
                .map(|(e, c)| (e, c.enabled))
                .unwrap();
            assert_eq!(enabled, valid, "{choice:?}: {address}");
            if !valid {
                app.world_mut().write_message(navigation::Press(button));
                app.update();
                // Enter in the text field also goes through the guarded action.
                action(&mut app, Action::Confirm);
                assert_eq!(*app.world().resource::<Page>(), Page::Address);
                let network = app.world().resource::<network::NetworkMenu>();
                assert!(network.lobby.is_none());
                assert!(network.error.is_none());
            }
        }
        action(&mut app, Action::Back);
        assert_eq!(
            *app.world().resource::<Page>(),
            if choice == network::Choice::Server {
                Page::Multiplayer
            } else {
                Page::Connection
            }
        );
        assert_eq!(app.world().resource::<network::NetworkMenu>().address, "");
    }
}

#[test]
#[ignore = "requires local networking; run just test-game-network"]
fn network_an_unavailable_server_shows_an_error_and_allows_retry_and_back() {
    let reserved = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let mut app = home_app();
    app.world_mut()
        .resource_mut::<network::NetworkMenu>()
        .choice = network::Choice::Server;
    open_mode(&mut app);
    app.world_mut()
        .resource_mut::<network::NetworkMenu>()
        .address = reserved.local_addr().unwrap().to_string();
    action(&mut app, Action::Confirm);
    assert_eq!(*app.world().resource::<Page>(), Page::Rooms);
    wait(&mut app, |w| {
        w.resource::<network::NetworkMenu>().error.is_some()
    });
    assert_eq!(app.world().resource::<Messages<AppExit>>().len(), 0);
    assert!(!app.world().contains_resource::<Race>());
    activate(&mut app, navigation::Intent::Menu(Action::Confirm));
    assert!(
        app.world()
            .resource::<network::NetworkMenu>()
            .directory
            .is_some()
    );
    action(&mut app, Action::Back);
    assert_eq!(*app.world().resource::<Page>(), Page::Address);
    assert!(
        app.world()
            .resource::<network::NetworkMenu>()
            .directory
            .is_none()
    );
}

#[test]
#[ignore = "requires local networking; run just test-game-network"]
fn network_configured_server_connections_open_the_room_browser_once() {
    let reserved = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let mut config = crate::default_game_config();
    config.client.connect = Some(reserved.local_addr().unwrap());
    let mut app = app_with_config(config, true);
    assert_eq!(*app.world().resource::<Page>(), Page::Rooms);
    assert_eq!(
        app.world().resource::<network::NetworkMenu>().choice,
        network::Choice::Server
    );
    action(&mut app, Action::Back);
    action(&mut app, Action::Back);
    action(&mut app, Action::Back);
    assert_eq!(*app.world().resource::<Page>(), Page::Home);
}

struct TestRoomServer {
    address: std::net::SocketAddr,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl TestRoomServer {
    fn new() -> Self {
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        let mut service = nfm_server::Service::bind(
            nfm_config::Server {
                bind: "127.0.0.1:0".parse().unwrap(),
                ..default()
            },
            nfm_config::Config::parse_server("").unwrap().race,
        )
        .unwrap();
        let address = service.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let thread = std::thread::spawn(move || {
            while !stopping.load(Ordering::Relaxed) {
                service.poll().unwrap();
                std::thread::sleep(Duration::from_millis(2));
            }
        });
        Self {
            address,
            stop,
            thread: Some(thread),
        }
    }
    fn browse(&self, app: &mut App) {
        app.world_mut()
            .resource_mut::<network::NetworkMenu>()
            .choice = network::Choice::Server;
        open_mode(app);
        app.world_mut()
            .resource_mut::<network::NetworkMenu>()
            .address = self.address.to_string();
        action(app, Action::Confirm);
        wait(app, |w| {
            w.resource::<network::NetworkMenu>()
                .directory
                .as_ref()
                .is_some_and(nfm_net::rooms::Client::connected)
        });
    }
}
impl Drop for TestRoomServer {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        self.thread.take().unwrap().join().unwrap();
    }
}

#[track_caller]
fn server_wait(
    service: &mut nfm_server::Service,
    apps: &mut [&mut App],
    ready: impl Fn(&[&mut App]) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        service.poll().unwrap();
        for app in apps.iter_mut() {
            app.update();
        }
        if ready(apps) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "server room operation timed out: {:?}",
            apps.iter()
                .map(|a| (
                    a.world().get_resource::<Page>().copied(),
                    *a.world().resource::<State<RacePhase>>().get(),
                    room_view(a).map(|v| (
                        v.owner,
                        v.members
                            .iter()
                            .map(|m| (m.id, m.ready))
                            .collect::<Vec<_>>()
                    )),
                    a.world()
                        .get_resource::<Race>()
                        .and_then(|r| r.error.as_deref())
                ))
                .collect::<Vec<_>>()
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn room_view(app: &App) -> Option<&nfm_net::lobby::View> {
    app.world()
        .get_resource::<network::NetworkMenu>()?
        .lobby
        .as_ref()?
        .view()
}
#[test]
#[allow(clippy::too_many_lines)]
#[ignore = "requires local networking; run just test-game-network"]
fn network_server_menu_browses_creates_and_joins_independent_rooms() {
    let config = nfm_config::Server {
        bind: "127.0.0.1:0".parse().unwrap(),
        ..default()
    };
    let defaults = nfm_content::RaceOptions {
        stage: "3".into(),
        bots: 6,
        tick_hz: 21,
        ..default()
    };
    let mut service = nfm_server::Service::bind(config, defaults).unwrap();
    let address = service.local_addr().unwrap();
    let mut first = home_app();
    let mut second = home_app();
    let mut other = home_app();
    for app in [&mut first, &mut second, &mut other] {
        app.world_mut()
            .resource_mut::<network::NetworkMenu>()
            .choice = network::Choice::Server;
        open_mode(app);
        app.world_mut()
            .resource_mut::<network::NetworkMenu>()
            .address = address.to_string();
        action(app, Action::Confirm);
        assert_eq!(*app.world().resource::<Page>(), Page::Rooms);
    }
    server_wait(
        &mut service,
        &mut [&mut first, &mut second, &mut other],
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
    action(&mut first, Action::HostRoom);
    action(&mut first, Action::Visibility);
    action(&mut first, Action::CreateRoom);
    server_wait(
        &mut service,
        &mut [&mut first, &mut second, &mut other],
        |apps| room_view(apps[0]).is_some(),
    );
    let id = second
        .world()
        .resource::<network::NetworkMenu>()
        .directory
        .as_ref()
        .unwrap()
        .rooms[0]
        .id;
    activate(
        &mut second,
        navigation::Intent::Menu(Action::SelectRoom(id)),
    );
    assert_eq!(*second.world().resource::<Page>(), Page::RoomDetails);
    assert!(
        second
            .world()
            .resource::<network::NetworkMenu>()
            .lobby
            .is_none()
    );
    choose_room_role(&mut second, false);
    action(&mut other, Action::HostRoom);
    action(&mut other, Action::Visibility);
    action(&mut other, Action::CreateRoom);
    server_wait(
        &mut service,
        &mut [&mut first, &mut second, &mut other],
        |apps| {
            room_view(apps[0]).is_some_and(|v| v.members.len() == 2)
                && room_view(apps[1]).is_some_and(|v| v.members.len() == 2)
                && room_view(apps[2]).is_some_and(|v| v.members.len() == 1)
                && apps.iter().all(|a| ready(a.world()))
        },
    );
    assert!(
        first
            .world()
            .resource::<network::NetworkMenu>()
            .lobby
            .as_ref()
            .unwrap()
            .is_host()
    );
    assert!(
        !second
            .world()
            .resource::<network::NetworkMenu>()
            .lobby
            .as_ref()
            .unwrap()
            .is_host()
    );
    assert!(
        other
            .world()
            .resource::<network::NetworkMenu>()
            .lobby
            .as_ref()
            .unwrap()
            .is_host()
    );
    // A guest cannot change the creator's settings.
    let settings = room_view(&second).unwrap().settings.clone();
    assert!(
        second
            .world_mut()
            .resource_mut::<network::NetworkMenu>()
            .lobby
            .as_mut()
            .unwrap()
            .settings(settings)
            .is_err()
    );
    action(&mut second, Action::Confirm);
    wait(&mut second, ready);
    action(&mut second, Action::Next);
    change_paint(&mut second);
    action(&mut second, Action::Back);
    action(&mut other, Action::Next);
    server_wait(
        &mut service,
        &mut [&mut first, &mut second, &mut other],
        |apps| {
            room_view(apps[0])
                .is_some_and(|v| v.members[1].selection.car.as_deref() == Some(CAR_NAMES[1]))
                && room_view(apps[2]).is_some_and(|v| v.settings.stage == 4)
                && apps.iter().all(|a| ready(a.world()))
        },
    );
    for limit in [2, 3, 4] {
        action(&mut first, Action::Capacity);
        server_wait(&mut service, &mut [&mut first, &mut second], |apps| {
            apps.iter()
                .all(|app| room_view(app).is_some_and(|view| view.settings.capacity.get() == limit))
        });
    }
    for app in [&mut first, &mut second, &mut other] {
        ready_player(app);
    }
    server_wait(
        &mut service,
        &mut [&mut first, &mut second, &mut other],
        |apps| {
            apps.iter()
                .all(|a| room_view(a).is_some_and(nfm_net::lobby::View::can_start))
        },
    );
    action(&mut first, Action::Confirm);
    action(&mut other, Action::Confirm);
    server_wait(
        &mut service,
        &mut [&mut first, &mut second, &mut other],
        |apps| {
            apps.iter().all(|a| {
                a.world()
                    .get_resource::<Race>()
                    .is_some_and(|r| r.mode.ready())
            })
        },
    );
    let a = first.world().resource::<Race>();
    let b = second.world().resource::<Race>();
    let c = other.world().resource::<Race>();
    assert_eq!(a.definition.fingerprint(), b.definition.fingerprint());
    assert_ne!(a.definition.fingerprint(), c.definition.fingerprint());
    assert_eq!(a.definition.humans().get(), 2);
    assert_eq!(c.definition.humans().get(), 1);
    assert_eq!(a.definition.bot_count(), 2);
    assert_eq!(c.definition.bot_count(), 6);
    assert_eq!(a.definition.tick_hz(), 21);
    assert_eq!(
        a.definition.track().name,
        nfm_content::Catalog::embedded().stage("3").unwrap().name
    );
    assert_eq!(
        c.definition.track().name,
        nfm_content::Catalog::embedded().stage("4").unwrap().name
    );
    let guest = b.mode.player().unwrap();
    assert_eq!(
        b.definition.cars()[guest].spec(),
        nfm_sim::car::BUILTIN_SPECS[1]
    );
    assert_eq!(
        b.definition
            .paint(nfm_sim::race::PlayerId(u8::try_from(guest).unwrap()))
            .primary,
        Some([220, 55, 45])
    );
    // Group return closes only that room's authority, preserving membership and the other race.
    first
        .world_mut()
        .resource_mut::<network::Session>()
        .request_return();
    server_wait(
        &mut service,
        &mut [&mut first, &mut second, &mut other],
        |apps| {
            apps[..2]
                .iter()
                .all(|a| a.world().get_resource::<Page>() == Some(&Page::Lobby))
        },
    );
    assert!(other.world().contains_resource::<Race>());
    server_wait(
        &mut service,
        &mut [&mut first, &mut second, &mut other],
        |apps| {
            apps[..2].iter().all(|a| {
                room_view(a)
                    .is_some_and(|v| v.members.len() == 2 && v.members.iter().all(|m| !m.ready))
            })
        },
    );
    // A creator leaving during the next race returns the remaining group and
    // transfers the room controls without affecting the other room.
    ready_player(&mut first);
    ready_player(&mut second);
    server_wait(
        &mut service,
        &mut [&mut first, &mut second, &mut other],
        |apps| {
            apps[..2].iter().all(|a| {
                ready(a.world()) && room_view(a).is_some_and(nfm_net::lobby::View::can_start)
            })
        },
    );
    action(&mut first, Action::Confirm);
    server_wait(
        &mut service,
        &mut [&mut first, &mut second, &mut other],
        |apps| {
            apps[..2].iter().all(|a| {
                a.world()
                    .get_resource::<Race>()
                    .is_some_and(|r| r.mode.ready())
            })
        },
    );
    return_to_menu(&mut first);
    server_wait(
        &mut service,
        &mut [&mut first, &mut second, &mut other],
        |apps| {
            room_view(apps[1]).is_some_and(|v| v.members.len() == 1)
                && apps[1]
                    .world()
                    .resource::<network::NetworkMenu>()
                    .lobby
                    .as_ref()
                    .is_some_and(nfm_net::lobby::Lobby::is_host)
        },
    );
    assert!(other.world().contains_resource::<Race>());
    action(&mut second, Action::Back);
    server_wait(
        &mut service,
        &mut [&mut first, &mut second, &mut other],
        |apps| *apps[1].world().resource::<Page>() == Page::Rooms,
    );
    server_wait(
        &mut service,
        &mut [&mut first, &mut second, &mut other],
        |apps| {
            apps[1]
                .world()
                .resource::<network::NetworkMenu>()
                .directory
                .as_ref()
                .is_some_and(|d| {
                    // Explicit departures release the final room immediately;
                    // no reconnect reservation is created for a deliberate exit.
                    d.rooms.len() == 1 && d.rooms[0].racing
                })
        },
    );
    for app in [&mut first, &mut second, &mut other] {
        return_to_menu(app);
    }
    service.poll().unwrap();
    assert!(std::net::TcpListener::bind(address).is_err());
}

#[test]
#[allow(clippy::too_many_lines)]
#[ignore = "requires local networking; run just test-game-network"]
fn network_interactive_lobbies_share_content_and_return_in_both_modes() {
    for (dedicated, custom) in [(false, false), (false, true), (true, true)] {
        let host_root = tempfile::tempdir().unwrap();
        let guest_root = tempfile::tempdir().unwrap();
        std::fs::create_dir(host_root.path().join("tracks")).unwrap();
        std::fs::create_dir(guest_root.path().join("cars")).unwrap();
        let track = include_str!("../../../../assets/stages/1.txt")
            .replace("name(The Introductory Stage)", "name(Custom lobby course)");
        std::fs::write(host_root.path().join("tracks/shared.txt"), track).unwrap();
        std::fs::create_dir(host_root.path().join("music")).unwrap();
        std::fs::write(
            host_root.path().join("music/shared.wav"),
            include_bytes!("../../../../assets/sounds/powerup.wav"),
        )
        .unwrap();
        std::fs::write(
            host_root.path().join("tracks/shared.toml"),
            "music = 'music/shared.wav'",
        )
        .unwrap();
        let row = include_str!("../../../nfm-sim/tests/fixtures/custom_car.csv")
            .lines()
            .next()
            .unwrap()
            .split(',')
            .collect::<Vec<_>>();
        let source = format!(
            "{}\nstat({})\nphysics({})",
            include_str!("../../../../assets/models/2000tornados.rad"),
            row[..5].join(","),
            row[5..21].join(",")
        );
        let custom_spec = nfm_sim::car::CarDefinition::custom(&source).unwrap().spec();
        std::fs::write(guest_root.path().join("cars/shared.rad"), source).unwrap();
        let make_app = |path: &std::path::Path| {
            let mut config = crate::default_game_config();
            if custom {
                config.race.directory = Some(path.to_owned());
            }
            app_with_config(config, true)
        };
        let mut host = make_app(host_root.path());
        let mut guest = make_app(guest_root.path());
        let server = dedicated.then(TestRoomServer::new);
        let address = if let Some(server) = &server {
            server.browse(&mut host);
            action(&mut host, Action::HostRoom);
            action(&mut host, Action::Visibility);
            action(&mut host, Action::CreateRoom);
            wait(&mut host, |w| {
                w.resource::<network::NetworkMenu>()
                    .lobby
                    .as_ref()
                    .and_then(nfm_net::lobby::Lobby::view)
                    .is_some()
            });
            server.browse(&mut guest);
            wait(&mut guest, |w| {
                !w.resource::<network::NetworkMenu>()
                    .directory
                    .as_ref()
                    .unwrap()
                    .rooms
                    .is_empty()
            });
            let room = guest
                .world()
                .resource::<network::NetworkMenu>()
                .directory
                .as_ref()
                .unwrap()
                .rooms[0]
                .id;
            activate(
                &mut guest,
                navigation::Intent::Menu(Action::SelectRoom(room)),
            );
            choose_room_role(&mut guest, false);
            host.world()
                .resource::<network::NetworkMenu>()
                .lobby
                .as_ref()
                .unwrap()
                .local_addr()
                .unwrap()
        } else {
            host.world_mut()
                .resource_mut::<network::NetworkMenu>()
                .choice = network::Choice::HostCasual;
            host.world_mut()
                .resource_mut::<network::NetworkMenu>()
                .address = "127.0.0.1:0".into();
            open_mode(&mut host);
            assert_eq!(*host.world().resource::<Page>(), Page::Lobby);
            let address = host
                .world()
                .resource::<network::NetworkMenu>()
                .lobby
                .as_ref()
                .unwrap()
                .local_addr()
                .unwrap();
            guest
                .world_mut()
                .resource_mut::<network::NetworkMenu>()
                .choice = network::Choice::JoinCasual;
            open_mode(&mut guest);
            guest
                .world_mut()
                .resource_mut::<network::NetworkMenu>()
                .address = address.to_string();
            action(&mut guest, Action::Confirm);
            address
        };
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            host.update();
            guest.update();
            let joined = host
                .world()
                .resource::<network::NetworkMenu>()
                .lobby
                .as_ref()
                .and_then(|l| l.view())
                .is_some_and(|v| v.members.len() == 2)
                && guest
                    .world()
                    .resource::<network::NetworkMenu>()
                    .lobby
                    .as_ref()
                    .and_then(|l| l.view())
                    .is_some_and(|v| v.members.len() == 2);
            if joined && ready(host.world()) && ready(guest.world()) {
                break;
            }
            assert!(Instant::now() < deadline, "join failed");
            std::thread::sleep(Duration::from_millis(1));
        }
        if custom {
            for _ in 0..3 {
                action(&mut host, Action::CycleCategory);
            }
            assert_eq!(
                host.world().resource::<browse::Browser>().groups().0,
                browse::TrackGroup::Custom
            );
        } else {
            action(&mut host, Action::Next);
        }
        for _ in 0..3 {
            action(&mut host, Action::Capacity);
        }
        action(&mut guest, Action::Confirm);
        action(
            &mut guest,
            if custom {
                Action::CycleCategory
            } else {
                Action::Next
            },
        );
        change_paint(&mut guest);
        action(&mut guest, Action::Back);
        // Wait for the host to observe the selection before explicit readiness.
        loop {
            host.update();
            guest.update();
            let changed = host
                .world()
                .resource::<network::NetworkMenu>()
                .lobby
                .as_ref()
                .unwrap()
                .view()
                .unwrap()
                .members[1]
                .selection
                .car
                .as_deref()
                .is_some_and(|key| {
                    if custom {
                        key.starts_with("cars/shared-")
                    } else {
                        key == CAR_NAMES[1]
                    }
                });
            if changed && ready(guest.world()) && ready(host.world()) && {
                let selection = guest.world().resource::<Selection>();
                let library = guest.world().resource::<library::Library>();
                if custom {
                    // The custom source is installed at race handoff. Before
                    // that, require its shared identity rather than a local
                    // catalog index or placeholder preview title.
                    room_view(&guest).is_some_and(|view| view.settings.custom_stage.is_some())
                } else {
                    library.stages[selection.stage].key == "2"
                }
            } {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "selection sync stalled: custom={custom} changed={changed} host_ready={} guest_ready={} host={:?} guest={:?} track={:?}",
                ready(host.world()),
                ready(guest.world()),
                host.world().resource::<Selection>(),
                guest.world().resource::<Selection>(),
                guest.world().resource::<library::Library>().stages
                    [guest.world().resource::<Selection>().stage]
                    .label
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        transfer_controls_round_trip(&mut host, &mut guest);
        ready_player(&mut host);
        action(&mut guest, Action::Confirm);
        action(&mut guest, Action::Confirm);
        assert_eq!(*guest.world().resource::<Page>(), Page::Cars);
        loop {
            host.update();
            guest.update();
            if host
                .world()
                .resource::<network::NetworkMenu>()
                .lobby
                .as_ref()
                .unwrap()
                .view()
                .unwrap()
                .can_start()
            {
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(*host.world().resource::<Page>(), Page::Cars);
        action(&mut host, Action::Confirm);
        assert!(
            host.world()
                .resource::<network::NetworkMenu>()
                .error
                .is_none(),
            "{:?}",
            host.world().resource::<network::NetworkMenu>().error
        );
        loop {
            host.update();
            guest.update();
            if [&host, &guest].iter().all(|a| {
                a.world()
                    .get_resource::<Race>()
                    .is_some_and(|r| r.mode.ready())
            }) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "race handoff failed: host {:?}, guest {:?}",
                host.world().resource::<State<RacePhase>>().get(),
                guest.world().resource::<State<RacePhase>>().get()
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        let a = host.world().resource::<Race>();
        let b = guest.world().resource::<Race>();
        assert_eq!(a.definition.fingerprint(), b.definition.fingerprint());
        assert_eq!(a.definition.seed(), b.definition.seed());
        assert_ne!(
            a.definition.seed(),
            host.world().resource::<Defaults>().race.seed
        );
        for app in [&host, &guest] {
            match &app.world().resource::<crate::audio::StageSong>().0 {
                crate::content::StageMusic::File(path) if custom => {
                    assert_eq!(
                        path.source(),
                        &bevy::asset::io::AssetSourceId::from("received")
                    );
                    assert!(path.path().ends_with("music/shared.wav"));
                }
                crate::content::StageMusic::Bundled(2) if !custom => {}
                song => panic!("incorrect lobby soundtrack: {song:?}"),
            }
        }
        assert_eq!(a.definition.humans().get(), 2);
        assert_eq!(a.definition.bot_count(), 2);
        assert_mixed_ai(
            &a.definition
                .ai_profiles()
                .iter()
                .map(|p| (**p).clone())
                .collect::<Vec<_>>(),
        );
        assert_eq!(a.definition.ai_profiles(), b.definition.ai_profiles());
        assert_eq!(
            a.definition.track().name,
            if custom {
                "Custom lobby course".into()
            } else {
                nfm_content::Catalog::embedded().stage("2").unwrap().name
            }
        );
        assert_ne!(a.mode.player(), b.mode.player());
        let slot = b.mode.player().unwrap();
        assert_eq!(
            b.definition.cars()[slot].spec(),
            if custom {
                custom_spec
            } else {
                nfm_sim::car::BUILTIN_SPECS[1]
            }
        );
        assert_eq!(
            b.definition
                .paint(nfm_sim::race::PlayerId(u8::try_from(slot).unwrap()))
                .primary,
            Some([220, 55, 45])
        );
        return_group_and_race_again(&mut host, &mut guest);
        return_to_menu(&mut host);
        return_to_menu(&mut guest);
        if custom {
            assert_eq!(guest.world().resource::<Selection>().car, 16);
        }
        for app in [&host, &guest] {
            assert_eq!(*app.world().resource::<Page>(), Page::Home);
            assert!(!app.world().contains_resource::<Race>());
            assert_eq!(app.world().resource::<Messages<AppExit>>().len(), 0);
        }
        // Leaving releases the P2P socket.
        let rebound = std::net::UdpSocket::bind(address.socket().unwrap())
            .expect("leaving releases the game socket");
        drop(rebound);
    }
}

#[test]
fn address_entry_uses_keyboard_text_and_backspace() {
    use bevy::input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    };
    let mut app = home_app();
    app.world_mut()
        .spawn((Window::default(), bevy::window::PrimaryWindow));
    app.world_mut()
        .resource_mut::<network::NetworkMenu>()
        .choice = network::Choice::Server;
    open_mode(&mut app);
    let send = |app: &mut App, key_code, text: Option<&str>, repeat| {
        app.world_mut().write_message(KeyboardInput {
            key_code,
            logical_key: if key_code == KeyCode::Backspace {
                Key::Backspace
            } else {
                Key::Character(text.unwrap_or("").into())
            },
            state: ButtonState::Pressed,
            text: text.map(Into::into),
            repeat,
            window: Entity::PLACEHOLDER,
        });
        app.update();
    };
    send(&mut app, KeyCode::Digit1, Some("127.0.0.19"), false);
    assert_eq!(
        app.world().resource::<network::NetworkMenu>().address,
        "127.0.0.19"
    );
    send(&mut app, KeyCode::Backspace, None, true);
    assert_eq!(
        app.world().resource::<network::NetworkMenu>().address,
        "127.0.0.1"
    );
    assert_eq!(*app.world().resource::<Page>(), Page::Address);
}

#[test]
fn settings_identity_editor_applies_to_single_player() {
    let mut app = home_app();
    wait(&mut app, ready);
    activate(&mut app, navigation::Intent::Settings);
    activate(&mut app, navigation::Intent::Menu(Action::Nickname));
    app.world_mut()
        .resource_mut::<network::NetworkMenu>()
        .nickname = "Shark".into();
    action(&mut app, Action::Confirm);
    assert_eq!(*app.world().resource::<Page>(), Page::Home);
    activate(&mut app, navigation::Intent::CloseSettings);
    open_mode(&mut app);
    action(&mut app, Action::Confirm);
    change_paint(&mut app);
    wait(&mut app, ready);
    settings_key(&mut app, KeyCode::Enter);
    assert_eq!(*app.world().resource::<Page>(), Page::Starting);
    assert!(app.world().resource::<crate::audio::MenuMusic>().starting);
    wait(&mut app, World::contains_resource::<Race>);
    let race = app.world().resource::<Race>();
    assert_eq!(race.definition.name(nfm_sim::race::PlayerId(0)), "Shark");
    assert_eq!(
        race.definition.paint(nfm_sim::race::PlayerId(0)).primary,
        Some([220, 55, 45])
    );
}

#[test]
fn soundtrack_follows_screen_and_keeps_the_modal_parent_theme() {
    use crate::audio::MenuTheme;
    let mut app = App::new();
    app.init_resource::<Page>()
        .init_resource::<network::NetworkMenu>()
        .init_resource::<MenuTheme>()
        .add_systems(Update, music);
    for (page, parent, expected) in [
        (Page::Home, Page::Home, MenuTheme::Home),
        (Page::Singleplayer, Page::Home, MenuTheme::Home),
        (Page::Multiplayer, Page::Home, MenuTheme::Home),
        (Page::Connection, Page::Home, MenuTheme::Home),
        (Page::Address, Page::Home, MenuTheme::Home),
        (Page::Tracks, Page::Home, MenuTheme::Tracks),
        (Page::Lobby, Page::Home, MenuTheme::Tracks),
        (Page::Cars, Page::Home, MenuTheme::Cars),
        (Page::Nickname, Page::Cars, MenuTheme::Cars),
        (Page::Nickname, Page::Lobby, MenuTheme::Tracks),
        (Page::Starting, Page::Lobby, MenuTheme::Tracks),
    ] {
        *app.world_mut().resource_mut::<Page>() = page;
        app.world_mut()
            .resource_mut::<network::NetworkMenu>()
            .modal_parent = parent;
        app.update();
        assert_eq!(*app.world().resource::<MenuTheme>(), expected);
    }
}

#[test]
fn cycling_play_types_keeps_the_installed_preview_ready_and_visible() {
    let mut app = home_app();
    wait(&mut app, ready);
    let root = app.world().resource::<preview::Scene>().root;
    let car = app.world().resource::<preview::Scene>().car;
    let selection = *app.world().resource::<Selection>();
    for action_kind in [
        Action::Next,
        Action::Next,
        Action::Next,
        Action::Next,
        Action::Next,
        Action::Previous,
    ] {
        action(&mut app, action_kind);
        assert!(ready(app.world()));
        assert_eq!(*app.world().resource::<Selection>(), selection);
        assert_eq!(app.world().resource::<preview::Scene>().root, root);
        assert_eq!(app.world().resource::<preview::Scene>().car, car);
        assert_eq!(
            *app.world().get::<Visibility>(root).unwrap(),
            Visibility::Inherited
        );
        assert!(!app.world().contains_resource::<preview::Pending>());
        assert!(!app.world().contains_resource::<preview::Building>());
    }
}

#[test]
fn car_and_paint_changes_keep_the_stage_visible_and_preserve_camera_settings() {
    let mut app = app();
    wait(&mut app, ready);
    wait(&mut app, |world| {
        world.resource::<Assets<crate::content::CarAsset>>().len() >= CAR_NAMES.len()
    });
    action(&mut app, Action::Confirm);
    let root = app.world().resource::<preview::Scene>().root;
    let camera = app.world().resource::<preview::Scene>().camera;
    let Projection::Perspective(mut projection) =
        app.world().get::<Projection>(camera).unwrap().clone()
    else {
        panic!("preview uses a perspective camera");
    };
    projection.far = 12_345.0;
    app.world_mut()
        .entity_mut(camera)
        .insert(Projection::Perspective(projection));
    for change in [
        Action::Next,
        Action::Paint(paint::Channel::Primary),
        Action::Previous,
    ] {
        let old_car = app.world().resource::<preview::Scene>().car;
        if matches!(change, Action::Paint(_)) {
            change_paint(&mut app);
        } else {
            action(&mut app, change);
        }
        assert_eq!(
            *app.world().get::<Visibility>(root).unwrap(),
            Visibility::Inherited
        );
        assert!(
            ready(app.world()),
            "loaded cars swap in the navigation frame"
        );
        assert!(!app.world().contains_resource::<preview::Pending>());
        assert!(!app.world().contains_resource::<preview::Building>());
        wait(&mut app, |world| {
            assert_eq!(
                *world.get::<Visibility>(root).unwrap(),
                Visibility::Inherited
            );
            ready(world)
        });
        assert_eq!(app.world().resource::<preview::Scene>().root, root);
        assert_ne!(app.world().resource::<preview::Scene>().car, old_car);
        assert!(app.world().get_entity(old_car).is_err());
        let Projection::Perspective(projection) = app.world().get::<Projection>(camera).unwrap()
        else {
            panic!("preview uses a perspective camera");
        };
        assert_eq!(projection.far, 12_345.0);
    }
}

#[test]
fn returning_to_the_installed_selection_restores_it_and_cancels_pending_preview() {
    let mut app = app();
    wait(&mut app, ready);
    let selection = *app.world().resource::<Selection>();
    let root = app.world().resource::<preview::Scene>().root;
    let car = app.world().resource::<preview::Scene>().car;
    app.world_mut().resource_mut::<Selection>().stage = 3;
    app.world_mut().run_system_once(preview::request).unwrap();
    assert_eq!(
        *app.world().get::<Visibility>(root).unwrap(),
        Visibility::Hidden
    );
    *app.world_mut().resource_mut::<Selection>() = selection;
    app.world_mut().run_system_once(preview::request).unwrap();
    assert!(ready(app.world()));
    assert_eq!(
        *app.world().get::<Visibility>(root).unwrap(),
        Visibility::Inherited
    );
    assert!(!app.world().contains_resource::<preview::Pending>());
    assert!(!app.world().contains_resource::<preview::Building>());
    assert_eq!(app.world().resource::<preview::Scene>().car, car);
}

fn return_to_menu(app: &mut App) {
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Escape);
    // Exercise pause menu without depending on a physical keyboard.
    app.world_mut()
        .run_system_once(crate::race::handle_controls)
        .unwrap();
    if app.world().contains_resource::<Race>() {
        assert!(app.world().resource::<crate::race::RaceUi>().is_open());
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut()
            .write_message(crate::race::PauseAction::Choose(
                crate::race::PauseChoice::MainMenu,
            ));
        app.world_mut()
            .run_system_once(crate::race::handle_controls)
            .unwrap();
    }
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.update();
}

#[test]
fn race_details_return_to_a_reusable_menu_and_home_escape_quits() {
    let mut app = app();
    wait(&mut app, ready);
    let preview = app.world().resource::<preview::Scene>();
    let stage = preview.root;
    let static_children: Vec<_> = app
        .world()
        .get::<Children>(stage)
        .unwrap()
        .iter()
        .filter(|child| *child != preview.car)
        .collect();
    let hud = app
        .world_mut()
        .query_filtered::<Entity, With<crate::presentation::RaceHudLayer>>()
        .single(app.world())
        .unwrap();
    start_race(&mut app);
    wait(&mut app, World::contains_resource::<Race>);
    let camera = app
        .world_mut()
        .query_filtered::<Entity, With<crate::presentation::RaceCamera>>()
        .single(app.world())
        .unwrap();
    let persistent = app
        .world_mut()
        .spawn(crate::presentation::AuxiliaryHud)
        .id();
    let race_entities: Vec<_> = app
        .world_mut()
        .query_filtered::<Entity, With<crate::presentation::RacePresentation>>()
        .iter(app.world())
        .collect();
    assert_ne!(race_entities, Vec::new());
    app.world_mut()
        .resource_mut::<crate::input::RestartRequest>()
        .0 = Some(0);
    return_to_menu(&mut app);
    assert_eq!(*app.world().resource::<Page>(), Page::Home);
    assert_eq!(
        *app.world().resource::<State<RacePhase>>().get(),
        RacePhase::Menu
    );
    assert!(!app.world().contains_resource::<Race>());
    assert!(!app.world().contains_resource::<crate::race::RaceSettings>());
    assert_eq!(
        app.world().resource::<crate::input::RestartRequest>().0,
        None
    );
    assert!(
        race_entities
            .iter()
            .all(|&e| e == stage || app.world().get_entity(e).is_err())
    );
    assert!(app.world().get_entity(camera).is_ok());
    assert!(app.world().get_entity(persistent).is_ok());
    assert_eq!(
        app.world().get::<Visibility>(hud),
        Some(&Visibility::Hidden)
    );
    assert_eq!(app.world().resource::<Messages<AppExit>>().len(), 0);
    wait(&mut app, ready);
    assert_eq!(app.world().resource::<preview::Scene>().root, stage);
    assert!(static_children.iter().all(|&child| {
        app.world()
            .get::<ChildOf>(child)
            .is_some_and(|parent| parent.parent() == stage)
    }));
    open_mode(&mut app);
    start_race(&mut app);
    wait(&mut app, World::contains_resource::<Race>);
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<crate::presentation::RaceHudLayer>>()
            .single(app.world())
            .unwrap(),
        hud
    );
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<crate::presentation::RaceCamera>>()
            .iter(app.world())
            .count(),
        1
    );
    return_to_menu(&mut app);
    action(&mut app, Action::Back);
    let exits = app.world().resource::<Messages<AppExit>>();
    assert!(
        exits
            .iter_current_update_messages()
            .any(|exit| matches!(exit, AppExit::Success))
    );
}

#[test]
fn configured_races_also_return_to_the_menu_and_can_launch_again() {
    let mut app = launch_app(false);
    wait(&mut app, World::contains_resource::<Race>);
    assert!(!app.world().contains_resource::<Page>());
    return_to_menu(&mut app);
    assert_eq!(*app.world().resource::<Page>(), Page::Home);
    wait(&mut app, ready);
    open_mode(&mut app);
    start_race(&mut app);
    wait(&mut app, World::contains_resource::<Race>);
}

#[test]
#[ignore = "requires local networking; run just test-game-network"]
fn network_escape_cancels_configured_startup_before_a_race_exists() {
    let mut app = launch_app(false);
    let server = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    app.world_mut().resource_mut::<RacePlugin>().launch =
        nfm_config::LaunchMode::AuthoritativeJoin {
            server: server.local_addr().unwrap(),
        };
    app.update();
    app.update();
    assert_eq!(
        *app.world().resource::<State<RacePhase>>().get(),
        RacePhase::Connecting
    );
    assert!(!app.world().contains_resource::<Race>());
    return_to_menu(&mut app);
    assert_eq!(*app.world().resource::<Page>(), Page::Home);
    assert_eq!(
        *app.world().resource::<State<RacePhase>>().get(),
        RacePhase::Menu
    );
    assert!(!app.world().contains_resource::<Race>());
    assert_eq!(app.world().resource::<Messages<AppExit>>().len(), 0);
    wait(&mut app, ready);
}

#[test]
fn default_race_has_mixed_ai_and_pauses_offline_until_resumed() {
    let mut app = app();
    wait(&mut app, ready);
    start_race(&mut app);
    wait(&mut app, World::contains_resource::<Race>);
    let race = app.world().resource::<Race>();
    assert_mixed_ai(
        &race
            .definition
            .ai_profiles()
            .iter()
            .map(|p| (**p).clone())
            .collect::<Vec<_>>(),
    );
    let before = race.current.clone();
    let countdown = race.start_label();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Escape);
    app.world_mut()
        .run_system_once(crate::race::handle_controls)
        .unwrap();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    for _ in 0..100 {
        app.update();
    }
    assert_eq!(app.world().resource::<Race>().current, before);
    assert_eq!(app.world().resource::<Race>().start_label(), countdown);
    assert!(app.world().resource::<Time<Virtual>>().is_paused());
    assert_eq!(
        *app.world().resource::<State<RacePhase>>().get(),
        RacePhase::Racing
    );
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Escape);
    app.world_mut()
        .run_system_once(crate::race::handle_controls)
        .unwrap();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    wait(&mut app, |world| {
        world.resource::<Race>().current.frame > before.frame
    });
    assert!(!app.world().resource::<Time<Virtual>>().is_paused());
    return_to_menu(&mut app);
    assert!(!app.world().resource::<Time<Virtual>>().is_paused());
    assert!(app.world().resource::<Messages<AppExit>>().is_empty());
}

#[test]
fn menu_defaults_use_advanced_opponents_unless_profiles_are_explicit() {
    use nfm_sim::ai::config::Profile;
    for profile in [
        None,
        Some(Profile::default()),
        Some(Profile::advanced_aggressor()),
    ] {
        let mut config = nfm_config::Config::parse(
            r"
[race]
tick_hz = 21
",
        )
        .unwrap();
        let expected = profile.clone();
        if let Some(profile) = profile {
            config.race.bots = 6;
            config.race.ai = vec![profile];
        }
        let mut app = app_with_config(config, true);
        open_mode(&mut app);
        wait(&mut app, ready);
        start_race(&mut app);
        wait(&mut app, World::contains_resource::<Race>);
        let race = app.world().resource::<Race>();
        assert_eq!(race.definition.tick_hz(), 21);
        assert_eq!(race.definition.bot_count(), 6);
        if let Some(expected) = expected {
            assert!(
                race.definition
                    .ai_profiles()
                    .iter()
                    .all(|profile| **profile == expected)
            );
        } else {
            assert_mixed_ai(
                &race
                    .definition
                    .ai_profiles()
                    .iter()
                    .map(|p| (**p).clone())
                    .collect::<Vec<_>>(),
            );
        }
    }
}

#[test]
fn stage_advice_tracks_the_selection_immediately_and_hides_on_other_pages() {
    fn tip(app: &mut App) -> String {
        app.world_mut()
            .query_filtered::<&Text, With<ui::StageTip>>()
            .single(app.world())
            .unwrap()
            .0
            .clone()
    }
    let mut app = home_app();
    assert_eq!(tip(&mut app), "");
    open_mode(&mut app);
    assert!(tip(&mut app).contains("every checkpoint"));
    app.world_mut().write_message(Action::Next);
    app.world_mut().write_message(Action::Next);
    app.update();
    assert_eq!(app.world().resource::<Selection>().stage, 2);
    assert!(tip(&mut app).contains("wasting"));
    wait(&mut app, ready);
    action(&mut app, Action::Confirm);
    assert_eq!(tip(&mut app), "");
    action(&mut app, Action::Back);
    assert!(tip(&mut app).contains("wasting"));
}

#[test]
fn campaign_selection_enforces_unlocks_but_freeplay_can_launch_any_boss_preset() {
    use nfm_content::campaign::Edition;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("progress.toml");
    let mut app = home_app();
    app.insert_resource(campaign::Campaigns::at_path(path));
    app.world_mut()
        .resource_mut::<network::NetworkMenu>()
        .choice = network::Choice::Nfm1;
    open_mode(&mut app);
    let previous = button(&mut app, navigation::Intent::Menu(Action::Previous));
    assert!(
        app.world()
            .entity(previous)
            .contains::<bevy::ui::InteractionDisabled>()
    );
    action(&mut app, Action::Next);
    assert_eq!(app.world().resource::<Selection>().stage, 1);
    wait(&mut app, ready);
    let start = button(&mut app, navigation::Intent::Menu(Action::Confirm));
    assert!(
        app.world()
            .entity(start)
            .contains::<bevy::ui::InteractionDisabled>()
    );
    assert!(
        app.world_mut()
            .query::<&Text>()
            .iter(app.world())
            .any(|text| text.contains("win stage 1"))
    );
    action(&mut app, Action::Confirm);
    assert_eq!(*app.world().resource::<Page>(), Page::Tracks);
    assert!(!app.world().contains_resource::<LaunchPlan>());
    action(&mut app, Action::Previous);
    let start = button(&mut app, navigation::Intent::Menu(Action::Confirm));
    assert!(
        !app.world()
            .entity(start)
            .contains::<bevy::ui::InteractionDisabled>()
    );
    let last = Edition::Nfm1.stage(Edition::Nfm1.len() - 1).unwrap() - 1;
    app.world_mut().resource_mut::<Selection>().stage = last;
    app.update();
    let next = button(&mut app, navigation::Intent::Menu(Action::Next));
    assert!(
        app.world()
            .entity(next)
            .contains::<bevy::ui::InteractionDisabled>()
    );
    action(&mut app, Action::Next);
    assert_eq!(app.world().resource::<Selection>().stage, last);
    assert!(
        !app.world_mut()
            .query::<&navigation::Control>()
            .iter(app.world())
            .any(|control| control.intent == navigation::Intent::Settings)
    );
    action(&mut app, Action::ResetProgress);
    assert_eq!(
        app.world().resource::<campaign::Campaigns>().reset,
        Some(network::Choice::Nfm1)
    );
    action(&mut app, Action::Back);
    assert_eq!(app.world().resource::<campaign::Campaigns>().reset, None);
    action(&mut app, Action::Back);
    app.world_mut()
        .resource_mut::<network::NetworkMenu>()
        .choice = network::Choice::Freeplay;
    action(&mut app, Action::Confirm);
    action(&mut app, Action::Preset); // NFM1 preset without progression.
    app.world_mut().resource_mut::<Selection>().stage = 9;
    app.update();
    wait(&mut app, ready);
    start_race(&mut app);
    wait(&mut app, World::contains_resource::<Race>);
    let race = app.world().resource::<Race>();
    assert_eq!(race.definition.bot_count(), 4);
    assert_eq!(
        race.definition.cars()[4].spec(),
        nfm_sim::car::BUILTIN_SPECS[15]
    );
    assert!(!app.world().contains_resource::<campaign::Active>());
    assert_eq!(
        app.world()
            .resource::<campaign::Campaigns>()
            .progress
            .completed(Edition::Nfm1),
        0
    );
}

#[test]
fn custom_tracks_and_cars_are_browsable_and_launch_with_their_handling() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::create_dir(directory.path().join("tracks")).unwrap();
    std::fs::write(directory.path().join("tracks/test.toml"), "music = 8").unwrap();
    std::fs::create_dir(directory.path().join("cars")).unwrap();
    std::fs::write(
        directory.path().join("tracks/test.txt"),
        include_str!("../../../../assets/stages/1.txt"),
    )
    .unwrap();
    let row = include_str!("../../../nfm-sim/tests/fixtures/custom_car.csv")
        .lines()
        .next()
        .unwrap()
        .split(',')
        .collect::<Vec<_>>();
    let source = format!(
        "{}\nstat({})\nphysics({})",
        include_str!("../../../../assets/models/2000tornados.rad"),
        row[..5].join(","),
        row[5..21].join(",")
    );
    let expected = nfm_sim::car::CarDefinition::custom(&source).unwrap().spec();
    std::fs::write(directory.path().join("cars/test.rad"), source).unwrap();
    let mut config = crate::default_game_config();
    config.race.directory = Some(directory.path().to_owned());
    let mut app = app_with_config(config, true);
    open_mode(&mut app);
    assert_eq!(
        app.world().resource::<library::Library>().stage_label(32),
        "The Introductory Stage"
    );
    {
        let mut selected = app.world_mut().resource_mut::<Selection>();
        selected.stage = 32;
        selected.car = 16;
    }
    app.update();
    wait(&mut app, ready);
    assert_eq!(
        app.world().resource::<crate::audio::StageSong>().0,
        crate::content::StageMusic::Bundled(8)
    );
    action(&mut app, Action::Confirm);
    let mut bars = app.world_mut().query::<(&ui::Fill, &Node)>();
    let widths = bars
        .iter(app.world())
        .map(|(bar, node)| (bar.0, node.width))
        .collect::<Vec<_>>();
    assert_eq!(widths.len(), 6);
    let r = nfm_content::ratings::Ratings::from_spec(expected);
    for (index, value) in [
        r.speed,
        r.acceleration,
        r.handling,
        r.stunts,
        r.strength,
        r.endurance,
    ]
    .into_iter()
    .enumerate()
    {
        assert!(widths.contains(&(index, percent(value))));
    }
    start_race(&mut app);
    wait(&mut app, World::contains_resource::<Race>);
    assert_eq!(
        app.world().resource::<crate::audio::StageSong>().0,
        crate::content::StageMusic::Bundled(8)
    );
    assert_eq!(
        app.world().resource::<Race>().definition.cars()[0].spec(),
        expected
    );
}

#[test]
fn custom_tracks_without_valid_music_are_not_offered() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("tracks")).unwrap();
    std::fs::write(root.path().join("tracks/test.txt"), "name(Test)").unwrap();
    for text in [None, Some("music = 0"), Some("music = 33")] {
        if let Some(text) = text {
            std::fs::write(root.path().join("tracks/test.toml"), text).unwrap();
        }
        assert_eq!(library::Library::new(Some(root.path())).stages.len(), 32);
    }
    std::fs::write(root.path().join("tracks/test.toml"), "music = 8").unwrap();
    assert_eq!(library::Library::new(Some(root.path())).stages.len(), 33);
}

#[test]
fn bundled_stage_music_can_be_overridden_by_the_same_file_metadata() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("stages")).unwrap();
    std::fs::create_dir(root.path().join("music")).unwrap();
    std::fs::write(
        root.path().join("stages/1.toml"),
        "music = 'music/song.wav'",
    )
    .unwrap();
    std::fs::write(
        root.path().join("music/song.wav"),
        include_bytes!("../../../../assets/sounds/powerup.wav"),
    )
    .unwrap();
    let mut config = crate::default_game_config();
    config.race.directory = Some(root.path().to_owned());
    let mut app = app_with_config(config, true);
    wait(&mut app, ready);
    assert_eq!(
        app.world().resource::<crate::audio::StageSong>().0,
        crate::content::StageMusic::File("custom://music/song.wav".into())
    );
    open_mode(&mut app);
    start_race(&mut app);
    wait(&mut app, World::contains_resource::<Race>);
    assert_eq!(
        app.world().resource::<crate::audio::StageSong>().0,
        crate::content::StageMusic::File("custom://music/song.wav".into())
    );
}

#[test]
fn empty_categories_hide_the_previous_preview_and_cannot_start_a_race() {
    let mut app = app();
    wait(&mut app, ready);
    let category = button(&mut app, navigation::Intent::Menu(Action::CycleCategory));
    assert!(caption(&app, category).starts_with("Category: NFM 1"));
    activate(&mut app, navigation::Intent::Menu(Action::CycleCategory));
    wait(&mut app, ready);
    assert_eq!(app.world().resource::<Selection>().stage, 10);
    let category = button(&mut app, navigation::Intent::Menu(Action::CycleCategory));
    assert!(caption(&app, category).starts_with("Category: NFM 2"));
    action(&mut app, Action::CycleCategory);
    wait(&mut app, ready);
    assert_eq!(app.world().resource::<Selection>().stage, 27);
    let category = button(&mut app, navigation::Intent::Menu(Action::CycleCategory));
    assert!(caption(&app, category).starts_with("Category: Multiplayer"));
    action(&mut app, Action::CycleCategory);
    assert!(matches!(
        *app.world().resource::<PreviewStatus>(),
        PreviewStatus::Failed(_)
    ));
    let root = app.world().resource::<preview::Scene>().root;
    assert_eq!(
        app.world().get::<Visibility>(root),
        Some(&Visibility::Hidden)
    );
    action(&mut app, Action::Confirm);
    assert_eq!(*app.world().resource::<Page>(), Page::Tracks);
    action(&mut app, Action::Confirm);
    action(&mut app, Action::Confirm);
    assert!(!app.world().contains_resource::<LaunchPlan>());
    assert_eq!(*app.world().resource::<Page>(), Page::Tracks);
    action(&mut app, Action::CycleCategory);
    wait(&mut app, ready);
    action(&mut app, Action::Confirm);
    action(&mut app, Action::CycleCategory);
    action(&mut app, Action::Confirm);
    assert_eq!(*app.world().resource::<Page>(), Page::Cars);
    action(&mut app, Action::Back);
    wait(&mut app, ready);
}

fn continue_from_lobby_result(app: &mut App) {
    use crate::race::Mode;
    use nfm_sim::race::{Outcome, PlayerId, Victory};
    let world = app.world_mut();
    let (mode, outcome) = {
        let mut race = world.resource_mut::<Race>();
        // Inject a completed result while keeping the live lobby and race socket for the handoff.
        let mode = std::mem::replace(
            &mut race.mode,
            Mode::Spectating {
                received: Instant::now(),
                interval: 0.05,
            },
        );
        let outcome = std::mem::replace(
            &mut race.current.race.outcome,
            Outcome::Won {
                player: PlayerId(0),
                by: Victory::Race,
            },
        );
        (mode, outcome)
    };
    world
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Enter);
    world.run_system_once(crate::race::handle_controls).unwrap();
    assert!(!matches!(
        world.resource::<NextState<RacePhase>>(),
        NextState::Pending(RacePhase::Menu)
    ));
    world
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset(KeyCode::Enter);
    let mut race = world.resource_mut::<Race>();
    race.mode = mode;
    race.current.race.outcome = outcome;
}

// Exercise the actual game/menu lifecycle, including releasing and rebinding
// gameplay UDP sockets while the reliable lobby session remains connected.
fn return_group_and_race_again(host: &mut App, guest: &mut App) {
    let fingerprint = host.world().resource::<Race>().definition.fingerprint();
    continue_from_lobby_result(guest);
    continue_from_lobby_result(host);
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        host.update();
        guest.update();
        let returned = [&*host, &*guest].iter().all(|app| {
            app.world()
                .get_resource::<Page>()
                .is_some_and(|p| *p == Page::Lobby)
                && !app.world().contains_resource::<Race>()
                && ready(app.world())
        });
        if returned && lobby_view(host) == lobby_view(guest) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "group did not return to a ready lobby"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    for app in [&*host, &*guest] {
        let lobby = app
            .world()
            .resource::<network::NetworkMenu>()
            .lobby
            .as_ref()
            .unwrap();
        assert_eq!(lobby.view().unwrap().members.len(), 2);
        assert!(lobby.view().unwrap().members.iter().all(|m| !m.ready));
        assert!(!app.world().resource::<Time<Virtual>>().is_paused());
    }
    assert_lobby_rate_is_fixed(host, guest);
    action(host, Action::Laps);
    loop {
        host.update();
        guest.update();
        if lobby_view(host) == lobby_view(guest) {
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    let expected_rate = lobby_view(host).unwrap().settings.tick_hz;
    ready_player(host);
    ready_player(guest);
    loop {
        host.update();
        guest.update();
        if host
            .world()
            .resource::<network::NetworkMenu>()
            .lobby
            .as_ref()
            .unwrap()
            .view()
            .unwrap()
            .can_start()
        {
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    action(host, Action::Confirm);
    loop {
        host.update();
        guest.update();
        if [&*host, &*guest].iter().all(|app| {
            app.world()
                .get_resource::<Race>()
                .is_some_and(|r| r.mode.ready())
        }) {
            break;
        }
        assert!(Instant::now() < deadline, "second race did not start");
        std::thread::sleep(Duration::from_millis(1));
    }
    let a = host.world().resource::<Race>();
    let b = guest.world().resource::<Race>();
    assert_eq!(a.definition.fingerprint(), b.definition.fingerprint());
    assert_eq!(a.definition.tick_hz(), expected_rate);
    assert_ne!(
        a.definition.fingerprint(),
        fingerprint,
        "new lap rules must be committed"
    );
}

fn caption(app: &App, entity: Entity) -> String {
    app.world()
        .get::<Children>(entity)
        .unwrap()
        .iter()
        .find_map(|child| app.world().get::<Text>(child))
        .unwrap()
        .0
        .clone()
}
fn button(app: &mut App, intent: navigation::Intent) -> Entity {
    app.world_mut()
        .query::<(Entity, &navigation::Control)>()
        .iter(app.world())
        .find(|(_, control)| control.intent == intent)
        .unwrap_or_else(|| panic!("missing menu control for {intent:?}"))
        .0
}
fn focus(app: &mut App, intent: navigation::Intent) {
    let entity = button(app, intent);
    app.world_mut()
        .resource_mut::<bevy::input_focus::InputFocus>()
        .set(entity, bevy::input_focus::FocusCause::Navigated);
}
fn activate(app: &mut App, intent: navigation::Intent) {
    let entity = button(app, intent);
    app.world_mut()
        .trigger(bevy::ui_widgets::Activate { entity });
    app.update();
    if matches!(
        intent,
        navigation::Intent::Pause(_) | navigation::Intent::PauseBack
    ) {
        app.update();
    }
}

fn settings_key(app: &mut App, key_code: KeyCode) {
    use bevy::input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    };
    for state in [ButtonState::Pressed, ButtonState::Released] {
        app.world_mut().write_message(KeyboardInput {
            key_code,
            logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
            state,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
    }
}
#[test]
fn theme_changes_restyle_existing_menu_controls_and_settings_text() {
    use super::theme::{SystemTheme, Theme};
    use nfm_config::ThemePreference;
    let mut app = home_app();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("menu.toml");
    let (store, _) = settings::Store::open(path.clone());
    app.insert_resource(store);
    let settings_button = button(&mut app, navigation::Intent::Settings);
    let dark_button = app
        .world()
        .get::<BackgroundColor>(settings_button)
        .unwrap()
        .0;
    app.insert_resource(SystemTheme(Theme::Light));
    app.update();
    assert_eq!(
        button(&mut app, navigation::Intent::Settings),
        settings_button
    );
    assert_ne!(
        app.world()
            .get::<BackgroundColor>(settings_button)
            .unwrap()
            .0,
        dark_button
    );

    activate(&mut app, navigation::Intent::Settings);
    let title = app
        .world_mut()
        .query::<(Entity, &Text)>()
        .iter(app.world())
        .find_map(|(entity, text)| (text.0 == "SETTINGS").then_some(entity))
        .unwrap();
    assert_eq!(
        app.world().get::<TextColor>(title).unwrap().0,
        Theme::Light.palette().text
    );
    let theme_control = navigation::Intent::Setting(settings::Row::Theme, true);
    focus(&mut app, theme_control);
    app.update();
    assert!(
        app.world_mut()
            .query::<&Text>()
            .iter(app.world())
            .any(|text| { text.0 == "At default · Default value\nTheme: System" })
    );

    activate(&mut app, theme_control);
    let entity = button(&mut app, theme_control);
    assert!(caption(&app, entity).contains("Theme: Light · Modified"));
    app.insert_resource(SystemTheme(Theme::Dark));
    app.update();
    assert_eq!(
        app.world().get::<TextColor>(title).unwrap().0,
        Theme::Light.palette().text
    );
    assert!(
        app.world_mut()
            .query::<&Text>()
            .iter(app.world())
            .any(|text| { text.0 == "Modified · Default value\nTheme: System" })
    );

    activate(&mut app, theme_control);
    app.insert_resource(SystemTheme(Theme::Light));
    app.update();
    assert_eq!(
        app.world().get::<TextColor>(title).unwrap().0,
        Theme::Dark.palette().text
    );
    preferences_saved(&mut app);
    let (_, saved) = settings::Store::open(path);
    assert_eq!(saved.display.theme, ThemePreference::Dark);

    activate(&mut app, theme_control);
    let entity = button(&mut app, theme_control);
    assert!(!caption(&app, entity).contains("Modified"));
    assert_eq!(
        app.world().get::<TextColor>(title).unwrap().0,
        Theme::Light.palette().text
    );

    let fps_control = navigation::Intent::Setting(settings::Row::Fps, true);
    focus(&mut app, fps_control);
    activate(&mut app, fps_control);
    let entity = button(&mut app, fps_control);
    assert!(caption(&app, entity).contains("FPS counter: Off · Modified"));
    assert!(
        app.world_mut()
            .query::<&Text>()
            .iter(app.world())
            .any(|text| { text.0 == "Modified · Default value\nFPS counter: On" })
    );
}

#[test]
fn track_lighting_restores_ground_pixels_and_shadow_maps() {
    use crate::presentation::StageMaterial;
    use nfm_config::TrackLighting::{Flat, Full, Simplified};
    fn pixels(app: &mut App) -> Vec<u8> {
        let world = app.world_mut();
        let (_, handle) = world
            .query::<(&Name, &MeshMaterial3d<StageMaterial>)>()
            .iter(world)
            .find(|(name, _)| name.as_str() == "Ground field")
            .unwrap();
        let field = world
            .resource::<Assets<StageMaterial>>()
            .get(handle)
            .unwrap();
        let image = field.base.base_color_texture.as_ref().unwrap();
        world
            .resource::<Assets<Image>>()
            .get(image)
            .unwrap()
            .data
            .clone()
            .unwrap()
    }
    let mut app = home_app();
    wait(&mut app, ready);
    activate(&mut app, navigation::Intent::Settings);
    let original = pixels(&mut app);
    for mode in [Simplified, Flat, Full] {
        activate(
            &mut app,
            navigation::Intent::Setting(settings::Row::TrackLighting, true),
        );
        let world = app.world_mut();
        assert_eq!(
            world.resource::<settings::Values>().display.track_lighting,
            mode
        );
        let sun = world.query::<&DirectionalLight>().single(world).unwrap();
        assert_eq!(sun.shadow_maps_enabled, mode == Full);
        let current = pixels(&mut app);
        assert_eq!(current == original, mode != Simplified);
        assert!(
            current
                .iter()
                .skip(3)
                .step_by(4)
                .eq(original.iter().skip(3).step_by(4))
        );
    }
}

#[test]
fn stage_detail_controls_preserve_the_ground_and_sunlight() {
    fn check(app: &mut App, shadows: bool, sky: Visibility) {
        let world = app.world_mut();
        let sun = world.query::<&DirectionalLight>().single(world).unwrap();
        assert_eq!(sun.shadow_maps_enabled, shadows);
        assert!(sun.illuminance > 0.0);
        let mut surfaces = world.query::<(&Name, &Visibility)>();
        let mut backdrop = 0;
        let mut ground = 0;
        for (name, visibility) in surfaces.iter(world) {
            match name.as_str() {
                "Mountain backdrop" | "Cloud backdrop" => {
                    assert_eq!(*visibility, sky);
                    backdrop += 1;
                }
                "Ground field" => {
                    assert_ne!(*visibility, Visibility::Hidden);
                    ground += 1;
                }
                _ => {}
            }
        }
        assert!(backdrop > 0 && ground > 0);
    }
    let mut app = home_app();
    wait(&mut app, ready);
    activate(&mut app, navigation::Intent::Settings);
    let shadows = navigation::Intent::Setting(settings::Row::CarShadows, true);
    let sky = navigation::Intent::Setting(settings::Row::Backdrop, true);
    check(&mut app, true, Visibility::Inherited);
    activate(&mut app, shadows);
    check(&mut app, false, Visibility::Inherited);
    activate(&mut app, sky);
    check(&mut app, false, Visibility::Hidden);
    activate(&mut app, shadows);
    check(&mut app, true, Visibility::Hidden);
    activate(&mut app, sky);
    check(&mut app, true, Visibility::Inherited);
}

#[test]
fn fullscreen_settings_keep_button_window_and_save_in_sync() {
    use bevy::window::{PrimaryWindow, WindowMode};
    let mut app = home_app();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("menu.toml");
    let (store, _) = settings::Store::open(path.clone());
    app.insert_resource(store);
    let window = app
        .world_mut()
        .spawn((Window::default(), PrimaryWindow))
        .id();
    crate::display::install_fullscreen(&mut app);
    let check = |app: &mut App, fullscreen: bool| {
        assert_eq!(
            app.world()
                .resource::<settings::Values>()
                .display
                .fullscreen,
            fullscreen
        );
        assert_eq!(
            !matches!(
                app.world().get::<Window>(window).unwrap().mode,
                WindowMode::Windowed
            ),
            fullscreen,
        );
        preferences_saved(app);
        let (_, saved) = settings::Store::open(path.clone());
        assert_eq!(saved.display.fullscreen, fullscreen);
        if app.world().resource::<settings::Panel>().open {
            let label = if fullscreen {
                "Fullscreen: On"
            } else {
                "Fullscreen: Off"
            };
            assert!(
                app.world_mut()
                    .query::<&Text>()
                    .iter(app.world())
                    .any(|text| text.starts_with(label))
            );
        }
    };
    let toggle = |app: &mut App| {
        activate(
            app,
            navigation::Intent::Setting(settings::Row::Fullscreen, true),
        );
    };
    activate(&mut app, navigation::Intent::Settings);
    check(&mut app, true);
    toggle(&mut app);
    check(&mut app, false);
    settings_key(&mut app, KeyCode::F11);
    check(&mut app, false);
    toggle(&mut app);
    check(&mut app, true);
    let selected_mode = app.world().get::<Window>(window).unwrap().mode;
    // Unrelated preferences must not reset the selected monitor/video mode.
    activate(
        &mut app,
        navigation::Intent::Setting(settings::Row::Hdr, true),
    );
    assert_eq!(
        app.world().get::<Window>(window).unwrap().mode,
        selected_mode
    );
    check(&mut app, true);
    toggle(&mut app);
    check(&mut app, false);
    activate(&mut app, navigation::Intent::CloseSettings);
    open_mode(&mut app);
    wait(&mut app, ready);
    start_race(&mut app);
    wait(&mut app, World::contains_resource::<Race>);
    check(&mut app, false);
    return_to_menu(&mut app);
    check(&mut app, false);
    activate(&mut app, navigation::Intent::Settings);
    check(&mut app, false);
    toggle(&mut app);
    check(&mut app, true);
}

#[test]
fn settings_modal_preserves_preview_and_changes_only_local_preferences_and_future_rules() {
    use bevy::camera::Hdr;
    use bevy::light::ShadowFilteringMethod;
    let mut config = crate::default_game_config();
    config.race.tick_hz = 21;
    let mut app = app_with_config(config, true);
    wait(&mut app, ready);
    let selection = *app.world().resource::<Selection>();
    let root = app.world().resource::<preview::Scene>().root;
    activate(&mut app, navigation::Intent::Settings);
    assert!(app.world().resource::<settings::Panel>().open);
    activate(
        &mut app,
        navigation::Intent::Setting(settings::Row::Fullscreen, true),
    );
    let hdr = navigation::Intent::Setting(settings::Row::Hdr, true);
    let hdr_button = |app: &mut App| {
        app.world_mut()
            .query::<(Entity, &navigation::Control)>()
            .iter(app.world())
            .find_map(|(entity, control)| (control.intent == hdr).then_some(entity))
            .unwrap()
    };
    let button = hdr_button(&mut app);
    activate(&mut app, hdr);
    assert_eq!(hdr_button(&mut app), button);
    activate(
        &mut app,
        navigation::Intent::Setting(settings::Row::Msaa, true),
    );
    let fps = navigation::Intent::Setting(settings::Row::Fps, true);
    activate(&mut app, fps);
    assert!(!app.world().resource::<settings::Values>().display.show_fps);
    activate(&mut app, fps);
    assert!(app.world().resource::<settings::Values>().display.show_fps);
    let camera = app
        .world_mut()
        .query_filtered::<Entity, With<crate::presentation::RaceCamera>>()
        .single(app.world())
        .unwrap();
    assert!(app.world().entity(camera).contains::<Hdr>());
    assert!(!app.world().resource::<settings::Values>().display.hdr);
    for _ in 0..20 {
        activate(&mut app, hdr);
        assert!(app.world().entity(camera).contains::<Hdr>());
    }
    assert!(!app.world().resource::<settings::Values>().display.hdr);
    assert_eq!(*app.world().get::<Msaa>(camera).unwrap(), Msaa::Sample2);
    for expected in [Msaa::Off, Msaa::Sample2, Msaa::Sample4, Msaa::Off] {
        activate(
            &mut app,
            navigation::Intent::Setting(settings::Row::Msaa, true),
        );
        let samples = app.world().resource::<settings::Values>().display.msaa;
        assert_eq!(crate::presentation::multisampling(samples), expected);
        assert_eq!(*app.world().get::<Msaa>(camera).unwrap(), Msaa::Sample2);
    }
    assert_eq!(app.world().resource::<Defaults>().race.tick_hz, 21);
    assert_eq!(
        app.world()
            .resource::<RacePlugin>()
            .launch
            .selection()
            .unwrap()
            .tick_hz,
        21
    );
    settings_key(&mut app, KeyCode::Escape);
    wait(&mut app, |world| !world.resource::<settings::Panel>().open);
    assert!(!app.world().entity(camera).contains::<Hdr>());
    assert_eq!(*app.world().resource::<Page>(), Page::Home);
    assert_eq!(*app.world().resource::<Selection>(), selection);
    assert_eq!(app.world().resource::<preview::Scene>().root, root);
    assert_eq!(app.world().resource::<Messages<AppExit>>().len(), 0);
    open_mode(&mut app);
    wait(&mut app, ready);
    start_race(&mut app);
    wait(&mut app, World::contains_resource::<Race>);
    assert_eq!(app.world().resource::<Race>().definition.tick_hz(), 21);
    assert_eq!(*app.world().get::<Msaa>(camera).unwrap(), Msaa::Off);
    assert_eq!(
        app.world().get::<ShadowFilteringMethod>(camera),
        Some(&ShadowFilteringMethod::Hardware2x2)
    );
    return_to_menu(&mut app);
    assert_eq!(*app.world().resource::<Page>(), Page::Home);
    activate(&mut app, navigation::Intent::Settings);
    assert!(app.world().resource::<settings::Panel>().open);
    activate(&mut app, hdr);
    settings_key(&mut app, KeyCode::Escape);
    wait(&mut app, |world| !world.resource::<settings::Panel>().open);
    assert_eq!(
        app.world().get::<ShadowFilteringMethod>(camera),
        Some(&ShadowFilteringMethod::default())
    );
}

fn lobby_view(app: &App) -> Option<nfm_net::lobby::View> {
    app.world()
        .resource::<network::NetworkMenu>()
        .lobby
        .as_ref()
        .and_then(|l| l.view())
        .cloned()
}

fn assert_lobby_rate_is_fixed(host: &mut App, guest: &mut App) {
    let view = lobby_view(host).unwrap();
    let rate = view.settings.tick_hz;
    for app in [&mut *host, &mut *guest] {
        assert!(
            !app.world_mut()
                .query::<&navigation::Control>()
                .iter(app.world())
                .any(|control| control.intent
                    == navigation::Intent::Menu(Action::EditTiming(settings::Timing::Physics)))
        );
        assert_eq!(lobby_view(app).unwrap().settings.tick_hz, rate);
    }
    let mut rules = view.settings;
    rules.tick_hz += 1;
    if view.kind == nfm_net::lobby::Kind::Authoritative {
        assert!(
            host.world_mut()
                .resource_mut::<network::NetworkMenu>()
                .lobby
                .as_mut()
                .unwrap()
                .settings(rules)
                .is_err()
        );
    } else {
        assert!(
            guest
                .world_mut()
                .resource_mut::<network::NetworkMenu>()
                .lobby
                .as_mut()
                .unwrap()
                .settings(rules)
                .is_err()
        );
        assert_eq!(host.world().resource::<Defaults>().race.tick_hz, rate);
    }
}

#[track_caller]
// Network deadlines use real time. Advancing sixteen simulated milliseconds on
// every one-millisecond poll would manufacture an overloaded background client.
fn update_network_fixture(app: &mut App, elapsed: Duration) {
    let delta = if app.world().contains_resource::<Race>() {
        elapsed
    } else {
        Duration::from_millis(16)
    };
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(delta));
    app.update();
}

fn pump_apps(apps: &mut [&mut App], done: impl Fn(&[&mut App]) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut previous = Instant::now();
    loop {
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
            "room operation timed out: {:?}",
            apps.iter()
                .map(|a| (
                    a.world().get_resource::<Page>().copied(),
                    a.world()
                        .get_resource::<network::NetworkMenu>()
                        .and_then(|n| n.error.as_deref()),
                    a.world()
                        .get_resource::<Race>()
                        .map(|r| (r.current.frame, &r.error)),
                ))
                .collect::<Vec<_>>()
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
#[allow(clippy::too_many_lines)]
#[ignore = "requires local networking; run just test-game-network"]
fn network_private_room_keys_public_visibility_and_live_spectators() {
    let server = TestRoomServer::new();
    let mut host = home_app();
    let mut watcher = home_app();
    let mut late = home_app();
    server.browse(&mut host);
    server.browse(&mut watcher);
    server.browse(&mut late);
    action(&mut host, Action::HostRoom);
    assert_eq!(*host.world().resource::<Page>(), Page::HostRoom);
    assert!(!host.world().resource::<network::NetworkMenu>().listed);
    action(&mut host, Action::CreateRoom);
    pump_apps(&mut [&mut host, &mut watcher, &mut late], |a| {
        room_view(a[0]).is_some() && ready(a[0].world())
    });
    let key = room_view(&host).unwrap().room_key.clone().unwrap();
    assert_eq!(key.len(), 32);
    assert!(!room_view(&host).unwrap().listed);
    assert_eq!(
        watcher
            .world()
            .resource::<network::NetworkMenu>()
            .directory
            .as_ref()
            .unwrap()
            .rooms,
        []
    );
    action(&mut watcher, Action::EnterRoomKey);
    watcher
        .world_mut()
        .resource_mut::<network::NetworkMenu>()
        .room_key = "0".repeat(32);
    action(&mut watcher, Action::FindRoomKey);
    pump_apps(&mut [&mut host, &mut watcher], |a| {
        a[1].world()
            .resource::<network::NetworkMenu>()
            .error
            .is_some()
    });
    assert!(
        watcher
            .world()
            .resource::<network::NetworkMenu>()
            .lobby
            .is_none()
    );
    watcher
        .world_mut()
        .resource_mut::<network::NetworkMenu>()
        .room_key = key.to_ascii_uppercase();
    action(&mut watcher, Action::FindRoomKey);
    choose_room_role(&mut watcher, true);
    pump_apps(&mut [&mut host, &mut watcher], |a| {
        room_view(a[1]).is_some_and(|v| v.spectators.len() == 1) && ready(a[1].world())
    });
    assert_eq!(room_view(&host).unwrap().members.len(), 1);
    assert_eq!(
        room_view(&host).unwrap().owner,
        room_view(&watcher).unwrap().owner
    );
    assert!(
        watcher
            .world()
            .resource::<network::NetworkMenu>()
            .lobby
            .as_ref()
            .unwrap()
            .is_spectator()
    );
    action(&mut host, Action::Visibility);
    pump_apps(&mut [&mut host, &mut watcher, &mut late], |a| {
        !a[2]
            .world()
            .resource::<network::NetworkMenu>()
            .directory
            .as_ref()
            .unwrap()
            .rooms
            .is_empty()
    });
    let public = &late
        .world()
        .resource::<network::NetworkMenu>()
        .directory
        .as_ref()
        .unwrap()
        .rooms[0];
    assert_eq!(public.key, key);
    action(&mut host, Action::Visibility);
    pump_apps(&mut [&mut host, &mut watcher, &mut late], |a| {
        a[2].world()
            .resource::<network::NetworkMenu>()
            .directory
            .as_ref()
            .unwrap()
            .rooms
            .is_empty()
    });
    assert_eq!(room_view(&host).unwrap().room_key.as_ref(), Some(&key));
    ready_player(&mut host);
    pump_apps(&mut [&mut host, &mut watcher], |a| {
        room_view(a[0]).is_some_and(nfm_net::lobby::View::can_start)
    });
    pump_apps(&mut [&mut host, &mut watcher], |a| {
        a.iter().all(|a| {
            ready(a.world())
                && a.world()
                    .get_resource::<preview::Scene>()
                    .is_some_and(|s| s.selection == *a.world().resource::<Selection>())
        })
    });
    action(&mut host, Action::Confirm);
    pump_apps(&mut [&mut host, &mut watcher], |a| {
        a.iter().all(|a| {
            a.world()
                .get_resource::<Race>()
                .is_some_and(|r| r.current.frame > 5)
        })
    });
    let viewed = watcher.world().resource::<Race>();
    assert!(viewed.is_spectator());
    assert_eq!(viewed.mode.player(), None);
    assert_eq!(viewed.definition.humans().get(), 1);
    assert_eq!(
        viewed.definition.fingerprint(),
        host.world().resource::<Race>().definition.fingerprint()
    );
    // Read-only state comes from the authority, without a UDP participant.
    let frame = viewed.current.frame;
    action(&mut late, Action::EnterRoomKey);
    late.world_mut()
        .resource_mut::<network::NetworkMenu>()
        .room_key
        .clone_from(&key);
    action(&mut late, Action::FindRoomKey);
    choose_room_role(&mut late, true);
    pump_apps(&mut [&mut host, &mut watcher, &mut late], |a| {
        a[2].world()
            .get_resource::<Race>()
            .is_some_and(|r| r.is_spectator() && r.current.frame > frame)
    });
    assert_eq!(late.world().resource::<Race>().definition.humans().get(), 1);
    assert!(late.world().resource::<Race>().error.is_none());
    host.world_mut()
        .resource_mut::<network::Session>()
        .request_return();
    pump_apps(&mut [&mut host, &mut watcher, &mut late], |a| {
        a.iter().all(|a| {
            a.world().get_resource::<Page>() == Some(&Page::Lobby)
                && room_view(a).is_some_and(|v| v.spectators.len() == 2 && !v.members[0].ready)
        })
    });
    assert_eq!(room_view(&host).unwrap().room_key.as_ref(), Some(&key));
    assert!(
        watcher
            .world()
            .resource::<network::NetworkMenu>()
            .lobby
            .as_ref()
            .unwrap()
            .is_spectator()
    );
    // Leaving spectators never invalidate the driver's readiness.
    ready_player(&mut host);
    pump_apps(&mut [&mut host, &mut watcher, &mut late], |a| {
        room_view(a[0]).is_some_and(nfm_net::lobby::View::can_start)
    });
    action(&mut late, Action::Back);
    pump_apps(&mut [&mut host, &mut watcher, &mut late], |a| {
        room_view(a[0]).is_some_and(|v| v.spectators.len() == 1)
    });
    assert!(room_view(&host).unwrap().can_start());
    pump_apps(&mut [&mut host, &mut watcher], |a| {
        a.iter().all(|a| {
            ready(a.world())
                && a.world()
                    .get_resource::<preview::Scene>()
                    .is_some_and(|s| s.selection == *a.world().resource::<Selection>())
        })
    });
    action(&mut host, Action::Confirm);
    pump_apps(&mut [&mut host, &mut watcher], |a| {
        a.iter().all(|a| {
            a.world()
                .get_resource::<Race>()
                .is_some_and(|r| r.current.frame > 0)
        })
    });
    assert!(watcher.world().resource::<Race>().is_spectator());
}

#[test]
fn race_setup_is_sequential_and_back_zooms_out_without_starting() {
    let mut app = app();
    wait(&mut app, ready);
    let camera = app.world().resource::<preview::Scene>().camera;
    let wide = *app.world().get::<Transform>(camera).unwrap();
    let confirm = button(&mut app, navigation::Intent::Menu(Action::Confirm));
    assert!(caption(&app, confirm).starts_with("Choose car"));
    action(&mut app, Action::Confirm);
    assert_eq!(*app.world().resource::<Page>(), Page::Cars);
    assert!(!app.world().contains_resource::<LaunchPlan>());
    let confirm = button(&mut app, navigation::Intent::Menu(Action::Confirm));
    assert!(caption(&app, confirm).starts_with("Start race"));
    assert!(
        !app.world_mut()
            .query::<&navigation::Control>()
            .iter(app.world())
            .any(|c| c.intent == navigation::Intent::Settings)
    );
    for _ in 0..90 {
        app.update();
    }
    let close = *app.world().get::<Transform>(camera).unwrap();
    action(&mut app, Action::Back);
    assert_eq!(*app.world().resource::<Page>(), Page::Tracks);
    let returning = *app.world().get::<Transform>(camera).unwrap();
    assert!(
        returning.translation.distance(close.translation)
            < wide.translation.distance(close.translation) * 0.1
    );
    assert!(!app.world().contains_resource::<Race>());
    assert!(!app.world().contains_resource::<LaunchPlan>());
    for _ in 0..90 {
        app.update();
    }
    assert!(
        app.world()
            .get::<Transform>(camera)
            .unwrap()
            .translation
            .distance(close.translation)
            > wide.translation.distance(close.translation) * 0.9
    );
    start_race(&mut app);
    assert_eq!(*app.world().resource::<Page>(), Page::Starting);
}

fn casual_lobby() -> (App, App, std::net::SocketAddr) {
    let mut host = home_app();
    {
        let mut menu = host.world_mut().resource_mut::<network::NetworkMenu>();
        menu.choice = network::Choice::HostCasual;
        menu.address = "127.0.0.1:0".into();
    }
    open_mode(&mut host);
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
    pump_apps(&mut [&mut host, &mut guest], |a| {
        a.iter()
            .all(|a| room_view(a).is_some_and(|v| v.members.len() == 2) && ready(a.world()))
    });
    (host, guest, address)
}

#[test]
#[ignore = "requires local networking; run just test-game-network"]
fn network_casual_host_has_no_lobby_visibility_toggle() {
    let (mut host, _guest, _) = casual_lobby();
    assert!(!room_view(&host).unwrap().listed);
    button(&mut host, navigation::Intent::Menu(Action::Capacity));
    assert!(
        !host
            .world_mut()
            .query::<&navigation::Control>()
            .iter(host.world())
            .any(|control| control.intent == navigation::Intent::Menu(Action::Visibility))
    );
}

#[test]
#[ignore = "requires local networking; run just test-game-network"]
fn network_casual_lobby_capacity_wraps_at_seven() {
    let (mut host, _guest, _) = casual_lobby();
    for expected in [2, 3, 4, 5, 6, 7, 2] {
        action(&mut host, Action::Capacity);
        assert_eq!(room_view(&host).unwrap().settings.capacity.get(), expected);
    }
}

#[test]
#[ignore = "requires local networking; run just test-game-network"]
fn network_lobby_bot_fill_toggles_and_uses_the_racer_limit() {
    let (mut host, mut guest, _) = casual_lobby();
    let control = navigation::Intent::Menu(Action::Bots);
    let entity = button(&mut host, control);
    assert!(caption(&host, entity).contains("Fill with bots: On"));
    for (action_id, limit, fill, count) in [
        (Action::Capacity, 2, true, 0),
        (Action::Bots, 2, false, 0),
        (Action::Capacity, 3, false, 0),
        (Action::Capacity, 4, false, 0),
        (Action::Bots, 4, true, 2),
    ] {
        action(&mut host, action_id);
        pump_apps(&mut [&mut host, &mut guest], |apps| {
            apps.iter().all(|app| {
                room_view(app).is_some_and(|view| {
                    view.settings.capacity.get() == limit
                        && view.settings.fill_bots == fill
                        && view.bot_count() == count
                })
            })
        });
    }
    let entity = button(&mut host, control);
    assert!(caption(&host, entity).contains("Fill with bots: On"));
    let limit = button(&mut host, navigation::Intent::Menu(Action::Capacity));
    assert!(caption(&host, limit).contains("Racer limit: 4"));

    ready_player(&mut host);
    ready_player(&mut guest);
    pump_apps(&mut [&mut host, &mut guest], |apps| {
        room_view(apps[0]).is_some_and(nfm_net::lobby::View::can_start)
    });
    action(&mut host, Action::Confirm);
    pump_apps(&mut [&mut host, &mut guest], |apps| {
        apps.iter()
            .all(|app| app.world().contains_resource::<Race>())
    });
    for app in [&host, &guest] {
        let race = app.world().resource::<Race>();
        assert_eq!(race.definition.humans().get(), 2);
        assert_eq!(race.definition.bot_count(), 2);
    }
}

#[test]
#[ignore = "requires local networking; run just test-game-network"]
fn network_changing_lobby_tracks_restores_track_default_laps_for_everyone() {
    let (mut host, mut guest, _) = casual_lobby();
    let before = room_view(&host).unwrap().settings.clone();
    action(&mut host, Action::Laps);
    let override_laps = room_view(&host).unwrap().settings.laps;
    assert!(override_laps.is_some());
    let selection = *host.world().resource::<Selection>();
    let library = host.world().resource::<library::Library>().clone();
    host.world_mut()
        .resource_mut::<network::NetworkMenu>()
        .select_stage(selection.stage, &library)
        .unwrap();
    assert_eq!(room_view(&host).unwrap().settings.laps, override_laps);

    action(&mut host, Action::Next);
    pump_apps(&mut [&mut host, &mut guest], |apps| {
        apps.iter()
            .all(|app| room_view(app).is_some_and(|view| view.settings.stage != before.stage))
    });
    for app in [&host, &guest] {
        assert_eq!(room_view(app).unwrap().settings.laps, None);
    }
}

#[test]
#[ignore = "requires local networking; run just test-game-network"]
fn network_room_operation_discards_a_package_for_an_outdated_roster() {
    let (mut host, mut guest, _) = casual_lobby();
    let target = guest
        .world()
        .resource::<network::NetworkMenu>()
        .lobby
        .as_ref()
        .unwrap()
        .local_id();
    let old_view = room_view(&host).unwrap().clone();
    let defaults = host.world().resource::<Defaults>().race.clone();
    let release = host
        .world_mut()
        .resource_mut::<network::NetworkMenu>()
        .hold_transfer_for_test(target, defaults);
    ready_player(&mut guest);
    pump_apps(&mut [&mut host, &mut guest], |apps| {
        apps.iter()
            .all(|app| room_view(app).is_some_and(|view| view != &old_view))
    });
    assert_eq!(room_view(&host).unwrap().generation, old_view.generation);
    assert!(
        room_view(&host)
            .unwrap()
            .members
            .iter()
            .any(|member| member.id == target && member.ready)
    );
    // An invalid old package must never reach the lobby after the view changes.
    release.send(Ok(b"obsolete".to_vec().into())).ok().unwrap();
    pump_apps(&mut [&mut host, &mut guest], |apps| {
        apps.iter()
            .all(|app| room_view(app).is_some_and(|view| view.owner == target))
    });
    for _ in 0..30 {
        host.update();
        guest.update();
    }
    assert!(
        host.world()
            .resource::<network::NetworkMenu>()
            .error
            .is_none()
    );
    assert!(
        guest
            .world()
            .resource::<network::NetworkMenu>()
            .error
            .is_none()
    );
}

#[test]
#[ignore = "requires local networking; run just test-game-network"]
fn network_leaving_cancels_an_uncommitted_host_transfer() {
    let (mut host, mut guest, _) = casual_lobby();
    let target = guest
        .world()
        .resource::<network::NetworkMenu>()
        .lobby
        .as_ref()
        .unwrap()
        .local_id();
    let defaults = host.world().resource::<Defaults>().race.clone();
    let release = host
        .world_mut()
        .resource_mut::<network::NetworkMenu>()
        .hold_transfer_for_test(target, defaults);
    action(&mut host, Action::Back);
    pump_apps(&mut [&mut host, &mut guest], |apps| {
        *apps[0].world().resource::<Page>() == Page::Connection
    });
    let _ = release.send(Ok(b"cancelled transfer".to_vec().into()));
    assert!(!host.world().contains_resource::<Race>());
    assert!(
        host.world()
            .resource::<network::NetworkMenu>()
            .lobby
            .is_none()
    );
}

#[test]
#[ignore = "requires local networking; run just test-game-network"]
fn network_a_driver_loading_race_content_observes_a_return_to_the_lobby() {
    let (mut host, mut guest, _) = casual_lobby();
    ready_player(&mut host);
    ready_player(&mut guest);
    pump_apps(&mut [&mut host, &mut guest], |apps| {
        apps.iter().all(|app| ready(app.world()))
            && room_view(apps[0]).is_some_and(nfm_net::lobby::View::can_start)
    });
    action(&mut host, Action::Confirm);
    pump_apps(&mut [&mut host, &mut guest], |apps| {
        apps[1]
            .world()
            .resource::<network::NetworkMenu>()
            .launch
            .is_some()
    });
    let release = guest
        .world_mut()
        .resource_mut::<network::NetworkMenu>()
        .hold_received_for_test();
    pump_apps(&mut [&mut host, &mut guest], |apps| {
        apps[0].world().contains_resource::<LobbySession>()
    });
    host.world_mut()
        .resource_mut::<LobbySession>()
        .request_return();
    pump_apps(&mut [&mut host, &mut guest], |apps| {
        *apps[1].world().resource::<Page>() == Page::Lobby
            && apps[1]
                .world()
                .resource::<network::NetworkMenu>()
                .launch
                .is_none()
    });
    assert!(!guest.world().contains_resource::<Race>());
    drop(release);
}
fn enter_casual(app: &mut App, address: std::net::SocketAddr, choice: network::Choice) {
    activate(app, navigation::Intent::Choose(network::Choice::JoinCasual));
    activate(app, navigation::Intent::Choose(network::Choice::JoinCasual));
    activate(app, navigation::Intent::Choose(choice));
    assert_eq!(*app.world().resource::<Page>(), Page::Address);
    app.world_mut()
        .resource_mut::<network::NetworkMenu>()
        .address = address.to_string();
    app.update();
    activate(app, navigation::Intent::Menu(Action::Confirm));
}

#[test]
#[ignore = "requires local networking; run just test-game-network"]
fn network_menu_rejoin_restores_the_player_using_a_session_ticket() {
    let (mut host, mut guest, _) = casual_lobby();
    action(&mut guest, Action::Confirm);
    action(&mut guest, Action::Next);
    guest.world_mut().resource_mut::<LocalPlayer>().0.nickname = Some("Back again".into());
    change_paint(&mut guest);
    pump_apps(&mut [&mut host, &mut guest], |a| {
        room_view(a[0]) == room_view(a[1])
            && room_view(a[0]).unwrap().members[1]
                .selection
                .nickname
                .as_deref()
                == Some("Back again")
    });
    let expected = room_view(&host).unwrap().members[1].clone();
    let saved = guest
        .world_mut()
        .remove_resource::<rejoin::LastLobby>()
        .unwrap();
    drop(guest);
    pump_apps(&mut [&mut host], |a| {
        room_view(a[0]).unwrap().members.len() == 1
    });
    let mut returning = home_app();
    returning.insert_resource(saved);
    returning.update();
    assert!(
        !returning
            .world_mut()
            .query::<&navigation::Control>()
            .iter(returning.world())
            .any(|control| control.intent == navigation::Intent::Menu(Action::Rejoin))
    );
    returning.insert_resource(Page::Lobby);
    returning.update();
    activate(&mut returning, navigation::Intent::Menu(Action::Rejoin));
    pump_apps(&mut [&mut host, &mut returning], |a| {
        room_view(a[0]) == room_view(a[1])
            && room_view(a[0]).unwrap().members.len() == 2
            && ready(a[1].world())
    });
    let member = &room_view(&returning).unwrap().members[1];
    assert_eq!(member.id, expected.id);
    assert_eq!(member.selection, expected.selection);
    assert!(!member.ready);
    assert_eq!(
        returning.world().resource::<LocalPlayer>().0,
        expected.selection
    );
    ready_player(&mut host);
    ready_player(&mut returning);
    pump_apps(&mut [&mut host, &mut returning], |a| {
        room_view(a[0]).unwrap().can_start()
    });
    action(&mut host, Action::Confirm);
    pump_apps(&mut [&mut host, &mut returning], |a| {
        a.iter().all(|a| {
            a.world()
                .get_resource::<Race>()
                .is_some_and(|r| r.mode.ready())
        })
    });
    assert_eq!(
        host.world().resource::<Race>().definition.fingerprint(),
        returning
            .world()
            .resource::<Race>()
            .definition
            .fingerprint()
    );
}

#[test]
#[ignore = "requires local networking; run just test-game-network"]
fn network_creator_can_rejoin_an_empty_private_server_room() {
    let server = TestRoomServer::new();
    let mut creator = home_app();
    server.browse(&mut creator);
    action(&mut creator, Action::HostRoom);
    action(&mut creator, Action::CreateRoom);
    wait(&mut creator, |w| {
        w.resource::<network::NetworkMenu>()
            .lobby
            .as_ref()
            .and_then(|l| l.view())
            .is_some()
    });
    let expected = room_view(&creator).unwrap().clone();
    let saved = creator
        .world_mut()
        .remove_resource::<rejoin::LastLobby>()
        .unwrap();
    drop(creator);
    let mut returning = home_app();
    returning.insert_resource(saved);
    returning.insert_resource(Page::Lobby);
    returning.update();
    activate(&mut returning, navigation::Intent::Menu(Action::Rejoin));
    wait(&mut returning, |w| {
        w.resource::<network::NetworkMenu>()
            .lobby
            .as_ref()
            .and_then(|l| l.view())
            .is_some()
    });
    let view = room_view(&returning).unwrap();
    assert_eq!(view.owner, expected.owner);
    assert_eq!(view.room_key, expected.room_key);
    assert_eq!(view.members[0].id, expected.members[0].id);
    assert!(!view.members[0].ready);
    assert!(
        returning
            .world()
            .resource::<network::NetworkMenu>()
            .lobby
            .as_ref()
            .unwrap()
            .is_host()
    );
}

#[test]
#[allow(clippy::too_many_lines)]
#[ignore = "requires local networking; run just test-game-network"]
fn network_p2p_menu_spectators_join_before_and_during_racing_and_return() {
    use crate::race::{PauseChoice, PausePage, RaceUi};

    let (mut host, mut driver, address) = casual_lobby();
    let mut watcher = home_app();
    enter_casual(&mut watcher, address, network::Choice::SpectateCasual);
    pump_apps(&mut [&mut host, &mut driver, &mut watcher], |a| {
        room_view(a[2]).is_some_and(|v| v.spectators.len() == 1) && ready(a[2].world())
    });
    assert_eq!(room_view(&watcher).unwrap().members.len(), 2);
    assert!(
        watcher
            .world()
            .resource::<network::NetworkMenu>()
            .lobby
            .as_ref()
            .unwrap()
            .is_spectator()
    );
    assert!(
        !watcher
            .world_mut()
            .query::<&navigation::Control>()
            .iter(watcher.world())
            .any(|c| matches!(
                c.intent,
                navigation::Intent::Menu(Action::Confirm | Action::Ready)
            ))
    );
    ready_player(&mut host);
    ready_player(&mut driver);
    pump_apps(&mut [&mut host, &mut driver, &mut watcher], |a| {
        room_view(a[0]).unwrap().can_start()
    });
    action(&mut host, Action::Confirm);
    pump_apps(&mut [&mut host, &mut driver, &mut watcher], |a| {
        a.iter().all(|a| {
            a.world()
                .get_resource::<Race>()
                .is_some_and(|r| r.current.frame > 12)
        })
    });
    let race = watcher.world().resource::<Race>();
    assert!(race.is_spectator());
    assert_eq!(race.mode.player(), None);
    assert_eq!(race.definition.humans().get(), 2);
    let frame = race.current.frame;
    settings_key(&mut watcher, KeyCode::Escape);
    assert_eq!(watcher.world().resource::<RaceUi>().page, PausePage::Menu);
    activate(
        &mut watcher,
        navigation::Intent::Pause(PauseChoice::Controls),
    );
    assert_eq!(
        watcher.world().resource::<RaceUi>().page,
        PausePage::Controls
    );
    pump_apps(&mut [&mut host, &mut driver, &mut watcher], |apps| {
        apps[2].world().resource::<Race>().current.frame > frame + 12
    });
    assert!(!watcher.world().resource::<Time<Virtual>>().is_paused());
    activate(&mut watcher, navigation::Intent::PauseBack);
    activate(&mut watcher, navigation::Intent::Pause(PauseChoice::Resume));
    assert_eq!(watcher.world().resource::<RaceUi>().page, PausePage::Closed);
    let frame = watcher.world().resource::<Race>().current.frame;
    let mut late = home_app();
    enter_casual(&mut late, address, network::Choice::SpectateCasual);
    pump_apps(
        &mut [&mut host, &mut driver, &mut watcher, &mut late],
        |a| {
            a[3].world()
                .get_resource::<Race>()
                .is_some_and(|r| r.is_spectator() && r.current.frame > frame)
        },
    );
    // A restarted spectator can rejoin an ongoing P2P race with the same identity.
    let saved = watcher
        .world_mut()
        .remove_resource::<rejoin::LastLobby>()
        .unwrap();
    let spectator_id = saved.target.as_ref().unwrap().ticket.local;
    watcher
        .world_mut()
        .resource_mut::<network::Session>()
        .crash_control();
    drop(watcher);
    pump_apps(&mut [&mut host, &mut driver, &mut late], |a| {
        a[0].world()
            .resource::<network::Session>()
            .rejoin_context()
            .unwrap()
            .0
            .view()
            .unwrap()
            .spectators
            .len()
            == 1
    });
    let mut watcher = home_app();
    watcher.insert_resource(saved);
    watcher.insert_resource(Page::Lobby);
    watcher.update();
    activate(&mut watcher, navigation::Intent::Menu(Action::Rejoin));
    pump_apps(
        &mut [&mut host, &mut driver, &mut watcher, &mut late],
        |a| {
            a[2].world()
                .get_resource::<Race>()
                .is_some_and(|r| r.is_spectator() && r.current.frame > frame)
        },
    );
    assert!(
        host.world()
            .resource::<network::Session>()
            .rejoin_context()
            .unwrap()
            .0
            .view()
            .unwrap()
            .spectators
            .contains(&spectator_id)
    );
    let mut camera = late
        .world_mut()
        .resource_mut::<crate::presentation::CameraSettings>();
    camera.spectated_player = Some(nfm_sim::race::PlayerId(1));
    assert_eq!(
        late.world()
            .resource::<Race>()
            .viewed_player(Some(nfm_sim::race::PlayerId(1))),
        1
    );
    assert_eq!(host.world().resource::<Race>().definition.humans().get(), 2);
    host.world_mut()
        .resource_mut::<network::Session>()
        .request_return();
    pump_apps(
        &mut [&mut host, &mut driver, &mut watcher, &mut late],
        |a| {
            a.iter().all(|a| {
                a.world().get_resource::<Page>() == Some(&Page::Lobby)
                    && room_view(a).is_some_and(|v| v.spectators.len() == 2)
            })
        },
    );
    assert!(
        late.world()
            .resource::<network::NetworkMenu>()
            .lobby
            .as_ref()
            .unwrap()
            .is_spectator()
    );
    // Readying and a second commit retain both spectator roles.
    ready_player(&mut host);
    ready_player(&mut driver);
    pump_apps(
        &mut [&mut host, &mut driver, &mut watcher, &mut late],
        |a| room_view(a[0]).unwrap().can_start() && a.iter().all(|a| ready(a.world())),
    );
    action(&mut host, Action::Confirm);
    pump_apps(
        &mut [&mut host, &mut driver, &mut watcher, &mut late],
        |a| {
            a.iter().all(|a| {
                a.world()
                    .get_resource::<Race>()
                    .is_some_and(|r| r.current.frame > 0)
            })
        },
    );
    assert!(watcher.world().resource::<Race>().is_spectator());
    assert!(late.world().resource::<Race>().error.is_none());
}

#[test]
#[ignore = "requires local networking; run just test-game-network"]
fn network_player_row_transfers_host_controls_and_the_new_host_can_run_races() {
    for dedicated in [false, true] {
        let server = dedicated.then(TestRoomServer::new);
        let (mut host, mut guest) = if let Some(server) = &server {
            let mut host = home_app();
            let mut guest = home_app();
            server.browse(&mut host);
            action(&mut host, Action::HostRoom);
            action(&mut host, Action::CreateRoom);
            wait(&mut host, |w| {
                w.resource::<network::NetworkMenu>()
                    .lobby
                    .as_ref()
                    .and_then(|l| l.view())
                    .is_some()
            });
            server.browse(&mut guest);
            action(&mut guest, Action::EnterRoomKey);
            guest
                .world_mut()
                .resource_mut::<network::NetworkMenu>()
                .room_key = room_view(&host).unwrap().room_key.clone().unwrap();
            action(&mut guest, Action::FindRoomKey);
            choose_room_role(&mut guest, false);
            pump_apps(&mut [&mut host, &mut guest], |a| {
                a.iter()
                    .all(|a| room_view(a).is_some_and(|v| v.members.len() == 2) && ready(a.world()))
            });
            (host, guest)
        } else {
            let (host, guest, _) = casual_lobby();
            (host, guest)
        };
        let before = room_view(&host).unwrap().clone();
        let target = guest
            .world()
            .resource::<network::NetworkMenu>()
            .lobby
            .as_ref()
            .unwrap()
            .local_id();
        let intent = navigation::Intent::Menu(Action::TransferHost(target));
        let button = button(&mut host, intent);
        assert!(caption(&host, button).starts_with("Make host"));
        let row = host.world().get::<ChildOf>(button).unwrap().parent();
        let list = host.world().get::<ChildOf>(row).unwrap().parent();
        assert!(host.world().get::<ui::PlayerList>(list).is_some());
        assert!(host.world().get::<Children>(row).unwrap().iter().any(|e| {
            host.world()
                .get::<Text>(e)
                .is_some_and(|t| t.0.contains("not ready"))
        }));
        activate(&mut host, intent);
        pump_apps(&mut [&mut host, &mut guest], |a| {
            a.iter()
                .all(|a| room_view(a).is_some_and(|v| v.owner == target))
        });
        let after = room_view(&host).unwrap();
        assert_eq!(after.members, before.members);
        assert_eq!(after.generation, before.generation);
        assert_eq!(after.room_key, before.room_key);
        assert_eq!(after.listed, before.listed);
        assert!(
            !host
                .world()
                .resource::<network::NetworkMenu>()
                .lobby
                .as_ref()
                .unwrap()
                .is_host()
        );
        action(&mut guest, Action::Bots);
        pump_apps(&mut [&mut host, &mut guest], |a| {
            room_view(a[0]) == room_view(a[1])
        });
        ready_player(&mut host);
        ready_player(&mut guest);
        pump_apps(&mut [&mut host, &mut guest], |a| {
            a.iter()
                .all(|a| room_view(a).is_some_and(nfm_net::lobby::View::can_start))
        });
        activate(&mut guest, navigation::Intent::Menu(Action::Confirm));
        pump_apps(&mut [&mut host, &mut guest], |a| {
            a.iter().all(|a| {
                a.world()
                    .get_resource::<Race>()
                    .is_some_and(|r| r.mode.ready())
            })
        });
        assert!(!host.world().resource::<network::Session>().is_host());
        assert!(guest.world().resource::<network::Session>().is_host());
        return_group_and_race_again(&mut guest, &mut host);
    }
}

fn transfer_controls_round_trip(host: &mut App, guest: &mut App) {
    let original = room_view(host).unwrap().owner;
    let target = guest
        .world()
        .resource::<network::NetworkMenu>()
        .lobby
        .as_ref()
        .unwrap()
        .local_id();
    let settings = room_view(host).unwrap().settings.clone();
    activate(host, navigation::Intent::Menu(Action::TransferHost(target)));
    pump_apps(&mut [host, guest], |a| {
        a.iter()
            .all(|a| room_view(a).is_some_and(|v| v.owner == target))
    });
    assert_eq!(room_view(guest).unwrap().settings, settings);
    // Packing a second transfer requires the recipient to have received the custom
    // stage, metadata, song and uploaded car, rather than just the ownership badge.
    activate(
        guest,
        navigation::Intent::Menu(Action::TransferHost(original)),
    );
    pump_apps(&mut [host, guest], |a| {
        a.iter()
            .all(|a| room_view(a).is_some_and(|v| v.owner == original))
    });
    assert_eq!(room_view(host).unwrap().settings, settings);
}

fn three_player_room(dedicated: bool) -> (App, App, App, Option<TestRoomServer>) {
    if !dedicated {
        let (mut host, mut a, address) = casual_lobby();
        let mut b = home_app();
        enter_casual(&mut b, address, network::Choice::JoinCasual);
        pump_apps(&mut [&mut host, &mut a, &mut b], |apps| {
            apps.iter()
                .all(|a| room_view(a).is_some_and(|v| v.members.len() == 3) && ready(a.world()))
        });
        return (host, a, b, None);
    }
    let server = TestRoomServer::new();
    let mut host = home_app();
    let mut a = home_app();
    let mut b = home_app();
    server.browse(&mut host);
    action(&mut host, Action::HostRoom);
    action(&mut host, Action::CreateRoom);
    wait(&mut host, |w| {
        w.resource::<network::NetworkMenu>()
            .lobby
            .as_ref()
            .and_then(|l| l.view())
            .is_some()
    });
    let key = room_view(&host).unwrap().room_key.clone().unwrap();
    server.browse(&mut a);
    action(&mut a, Action::EnterRoomKey);
    a.world_mut()
        .resource_mut::<network::NetworkMenu>()
        .room_key = key.clone();
    action(&mut a, Action::FindRoomKey);
    choose_room_role(&mut a, false);
    pump_apps(&mut [&mut host, &mut a], |apps| {
        apps.iter()
            .all(|a| room_view(a).is_some_and(|v| v.members.len() == 2))
    });
    server.browse(&mut b);
    action(&mut b, Action::EnterRoomKey);
    b.world_mut()
        .resource_mut::<network::NetworkMenu>()
        .room_key = key;
    action(&mut b, Action::FindRoomKey);
    choose_room_role(&mut b, false);
    pump_apps(&mut [&mut host, &mut a, &mut b], |apps| {
        apps.iter()
            .all(|a| room_view(a).is_some_and(|v| v.members.len() == 3) && ready(a.world()))
    });
    (host, a, b, Some(server))
}

#[test]
#[ignore = "requires local networking; run just test-game-network"]
fn network_owner_can_watch_a_race_rejoin_and_leave_without_closing_the_room() {
    for dedicated in [false, true] {
        let (mut host, mut a, mut b, _server) = three_player_room(dedicated);
        let new_owner = room_view(&host).unwrap().members[1].id;
        let old_host_address = host
            .world()
            .resource::<network::NetworkMenu>()
            .lobby
            .as_ref()
            .unwrap()
            .host_addr()
            .socket()
            .unwrap();
        activate(
            &mut host,
            navigation::Intent::Menu(Action::ToggleSpectating),
        );
        pump_apps(&mut [&mut host, &mut a, &mut b], |apps| {
            apps.iter().all(|a| {
                room_view(a).is_some_and(|v| {
                    v.owner == new_owner && v.members.len() == 2 && v.spectators.len() == 1
                })
            })
        });
        let toggle = button(
            &mut host,
            navigation::Intent::Menu(Action::ToggleSpectating),
        );
        assert!(caption(&host, toggle).starts_with("Join race"));
        ready_player(&mut a);
        ready_player(&mut b);
        pump_apps(&mut [&mut host, &mut a, &mut b], |apps| {
            apps.iter()
                .all(|a| room_view(a).is_some_and(nfm_net::lobby::View::can_start))
        });
        activate(&mut a, navigation::Intent::Menu(Action::Confirm));
        pump_apps(&mut [&mut host, &mut a, &mut b], |apps| {
            apps.iter().all(|a| {
                a.world()
                    .get_resource::<Race>()
                    .is_some_and(|r| r.mode.ready() && r.current.frame > 3)
            })
        });
        assert!(host.world().resource::<Race>().is_spectator());
        a.world_mut()
            .resource_mut::<network::Session>()
            .request_return();
        pump_apps(&mut [&mut host, &mut a, &mut b], |apps| {
            apps.iter().all(|a| {
                a.world()
                    .get_resource::<Page>()
                    .is_some_and(|p| *p == Page::Lobby)
                    && ready(a.world())
            })
        });
        activate(
            &mut host,
            navigation::Intent::Menu(Action::ToggleSpectating),
        );
        pump_apps(&mut [&mut host, &mut a, &mut b], |apps| {
            apps.iter().all(|a| {
                room_view(a).is_some_and(|v| {
                    v.members.len() == 3 && v.spectators.is_empty() && v.owner == new_owner
                })
            })
        });
        activate(&mut host, navigation::Intent::Menu(Action::Back));
        pump_apps(&mut [&mut host, &mut a, &mut b], |apps| {
            room_view(apps[1]).is_some_and(|v| v.members.len() == 2 && v.owner == new_owner)
                && room_view(apps[1]) == room_view(apps[2])
        });
        if !dedicated {
            assert_ne!(
                a.world()
                    .resource::<network::NetworkMenu>()
                    .lobby
                    .as_ref()
                    .unwrap()
                    .host_addr()
                    .socket()
                    .unwrap(),
                old_host_address
            );
        }
        ready_player(&mut a);
        ready_player(&mut b);
        pump_apps(&mut [&mut a, &mut b], |apps| {
            apps.iter()
                .all(|a| room_view(a).is_some_and(nfm_net::lobby::View::can_start))
        });
        activate(&mut a, navigation::Intent::Menu(Action::Confirm));
        pump_apps(&mut [&mut a, &mut b], |apps| {
            apps.iter().all(|a| {
                a.world()
                    .get_resource::<Race>()
                    .is_some_and(|r| r.mode.ready() && r.current.frame > 3)
            })
        });
    }
}

#[test]
#[ignore = "requires local networking; run just test-game-network"]
fn network_an_all_spectator_server_room_stays_open_and_the_next_driver_becomes_owner() {
    let (mut host, mut a, mut b, _server) = three_player_room(true);
    for index in 0..3 {
        let mut apps = [&mut host, &mut a, &mut b];
        activate(
            apps[index],
            navigation::Intent::Menu(Action::ToggleSpectating),
        );
        pump_apps(&mut apps, |apps| {
            apps.iter()
                .all(|a| room_view(a).is_some_and(|v| v.spectators.len() == index + 1))
        });
    }
    assert_eq!(room_view(&host).unwrap().owner, 0);
    assert_eq!(room_view(&host).unwrap().members.len(), 0);
    let next = a
        .world()
        .resource::<network::NetworkMenu>()
        .lobby
        .as_ref()
        .unwrap()
        .local_id();
    activate(&mut a, navigation::Intent::Menu(Action::ToggleSpectating));
    pump_apps(&mut [&mut host, &mut a, &mut b], |apps| {
        apps.iter().all(|a| {
            room_view(a)
                .is_some_and(|v| v.owner == next && v.members.len() == 1 && v.spectators.len() == 2)
        })
    });
    ready_player(&mut a);
    pump_apps(&mut [&mut host, &mut a, &mut b], |apps| {
        apps.iter()
            .all(|a| room_view(a).is_some_and(nfm_net::lobby::View::can_start))
    });
    activate(&mut a, navigation::Intent::Menu(Action::Confirm));
    pump_apps(&mut [&mut host, &mut a, &mut b], |apps| {
        apps.iter().all(|a| {
            a.world()
                .get_resource::<Race>()
                .is_some_and(|r| r.mode.ready() && r.current.frame > 3)
        })
    });
    assert!(host.world().resource::<Race>().is_spectator());
    assert!(b.world().resource::<Race>().is_spectator());
}

#[test]
#[ignore = "requires local networking; run just test-game-network"]
fn network_a_running_p2p_race_survives_listener_loss_and_returns_to_its_room() {
    for crash in [false, true] {
        let (mut host, mut a, mut b, _) = three_player_room(false);
        let mut rules = room_view(&host).unwrap().settings.clone();
        rules.tick_hz = 21;
        rules.fill_bots = false;
        host.world_mut()
            .resource_mut::<network::NetworkMenu>()
            .lobby
            .as_mut()
            .unwrap()
            .settings(rules)
            .unwrap();
        pump_apps(&mut [&mut host, &mut a, &mut b], |apps| {
            apps.iter()
                .all(|app| room_view(app).is_some_and(|v| v.settings.tick_hz == 21))
        });
        let address = host
            .world()
            .resource::<network::NetworkMenu>()
            .lobby
            .as_ref()
            .unwrap()
            .host_addr()
            .socket()
            .unwrap();
        let mut watcher = home_app();
        enter_casual(&mut watcher, address, network::Choice::SpectateCasual);
        pump_apps(&mut [&mut host, &mut a, &mut b, &mut watcher], |apps| {
            apps.iter()
                .all(|a| room_view(a).is_some_and(|v| v.spectators.len() == 1))
        });
        ready_player(&mut host);
        ready_player(&mut a);
        ready_player(&mut b);
        pump_apps(&mut [&mut host, &mut a, &mut b, &mut watcher], |apps| {
            apps.iter()
                .all(|a| room_view(a).is_some_and(nfm_net::lobby::View::can_start))
        });
        activate(&mut host, navigation::Intent::Menu(Action::Confirm));
        pump_apps(&mut [&mut host, &mut a, &mut b, &mut watcher], |apps| {
            apps.iter().all(|a| {
                a.world()
                    .get_resource::<Race>()
                    .is_some_and(|r| r.mode.ready() && r.current.frame > 10)
            })
        });
        assert_eq!(a.world().resource::<Race>().definition.tick_hz(), 21);
        let frame = a.world().resource::<Race>().current.frame;
        let definition = a.world().resource::<Race>().definition.clone();
        if crash {
            host.world_mut()
                .resource_mut::<network::Session>()
                .crash_control();
        } else {
            return_to_menu(&mut host);
        }
        drop(host);
        pump_apps(&mut [&mut a, &mut b, &mut watcher], |apps| {
            apps.iter().all(|a| {
                let race = a.world().resource::<Race>();
                let session = a.world().resource::<network::Session>();
                assert!(race.error.is_none(), "{:?}", race.error);
                assert!(session.error().is_none(), "{:?}", session.error());
                !session.recovering() && race.current.frame > frame + 30
            })
        });
        for (app, slot) in [(&a, 1), (&b, 2)] {
            let race = app.world().resource::<Race>();
            assert_eq!(race.mode.player(), Some(slot));
            assert_eq!(race.definition.tick_hz(), 21);
            assert_eq!(race.current.cars.len(), 3);
            assert_eq!(race.definition.fingerprint(), definition.fingerprint());
        }
        // Election timing may select either surviving driver. Exactly one owns
        // the room; request the group return from that agreed owner.
        let owners = [&a, &b].map(|app| app.world().resource::<network::Session>().is_host());
        assert_eq!(owners.into_iter().filter(|owner| *owner).count(), 1);
        let owner = if owners[0] { &mut a } else { &mut b };
        owner
            .world_mut()
            .resource_mut::<network::Session>()
            .request_return();
        pump_apps(&mut [&mut a, &mut b, &mut watcher], |apps| {
            apps.iter().all(|a| {
                a.world().get_resource::<Page>() == Some(&Page::Lobby)
                    && room_view(a).is_some_and(|v| v.members.len() == 2)
                    && ready(a.world())
            })
        });
        assert_eq!(room_view(&a).unwrap().settings.tick_hz, 21);
    }
}

#[test]
#[ignore = "requires local networking; run just test-game-network"]
fn network_a_two_driver_race_can_handoff_with_the_leaving_hosts_vote() {
    let (mut host, mut guest, _) = casual_lobby();
    ready_player(&mut host);
    ready_player(&mut guest);
    pump_apps(&mut [&mut host, &mut guest], |apps| {
        apps.iter()
            .all(|a| room_view(a).is_some_and(nfm_net::lobby::View::can_start))
    });
    activate(&mut host, navigation::Intent::Menu(Action::Confirm));
    pump_apps(&mut [&mut host, &mut guest], |apps| {
        apps.iter().all(|a| {
            a.world()
                .get_resource::<Race>()
                .is_some_and(|r| r.mode.ready() && r.current.frame > 10)
        })
    });
    let frame = guest.world().resource::<Race>().current.frame;
    return_to_menu(&mut host);
    pump_apps(&mut [&mut guest], |apps| {
        let session = apps[0].world().resource::<network::Session>();
        assert!(session.error().is_none(), "{:?}", session.error());
        session.is_host()
            && !session.recovering()
            && apps[0].world().resource::<Race>().current.frame > frame + 30
    });
    assert_eq!(guest.world().resource::<Race>().mode.player(), Some(1));
}

mod address_tests;
mod campaign_tests;
mod region_tests;
mod settings_tests;

#[test]
fn independent_hex_paint_controls_preview_and_restore_originals() {
    use bevy::input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    };

    let mut app = app();
    app.world_mut()
        .spawn((Window::default(), bevy::window::PrimaryWindow));
    wait(&mut app, ready);
    action(&mut app, Action::Confirm);
    let root = app.world().resource::<preview::Scene>().root;
    let primary = navigation::Intent::Menu(Action::Paint(paint::Channel::Primary));
    let button = button(&mut app, primary);
    assert!(caption(&app, button).contains("Original"));
    activate(&mut app, primary);
    assert_eq!(*app.world().resource::<Page>(), Page::Paint);
    let field = self::button(&mut app, navigation::Intent::Entry);
    assert!(app.world().get::<bevy::text::EditableText>(field).is_some());
    // Clicking the entry focuses it without accidentally applying or closing.
    activate(&mut app, navigation::Intent::Entry);
    assert_eq!(*app.world().resource::<Page>(), Page::Paint);
    let type_hex = |app: &mut App, digits: &str| {
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::Digit1,
            logical_key: Key::Character(digits.into()),
            state: ButtonState::Pressed,
            text: Some(digits.into()),
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
    };
    type_hex(&mut app, "1a2");
    assert_eq!(app.world().resource::<Selection>().paint, None);
    type_hex(&mut app, "b3c");
    assert_eq!(app.world().resource::<paint::Editor>().hex, "1a2b3c");
    assert!(app.world().get::<bevy::text::EditableText>(field).is_some());
    assert_eq!(*app.world().resource::<Page>(), Page::Paint);
    assert_eq!(
        app.world().resource::<Selection>().paint.unwrap().primary,
        Some([26, 43, 60])
    );
    activate(&mut app, navigation::Intent::Menu(Action::Back));
    activate(
        &mut app,
        navigation::Intent::Menu(Action::Paint(paint::Channel::Secondary)),
    );
    type_hex(&mut app, "#C0FFEE");
    action(&mut app, Action::Confirm);
    assert_eq!(
        app.world().resource::<Selection>().paint,
        Some(nfm_sim::definition::CarPaint {
            primary: Some([26, 43, 60]),
            secondary: Some([192, 255, 238])
        })
    );
    wait(&mut app, ready);
    assert_eq!(app.world().resource::<preview::Scene>().root, root);
    activate(&mut app, navigation::Intent::Menu(Action::ResetPaint));
    wait(&mut app, ready);
    assert_eq!(app.world().resource::<Selection>().paint, None);
    assert_eq!(app.world().resource::<preview::Scene>().root, root);
}

#[test]
fn fresh_sessions_do_not_restore_menu_paint_or_rejoin_tickets() {
    let mut first = home_app();
    open_mode(&mut first);
    wait(&mut first, ready);
    action(&mut first, Action::Confirm);
    change_paint(&mut first);
    assert!(first.world().resource::<Selection>().paint.is_some());
    drop(first);
    let second = home_app();
    assert_eq!(second.world().resource::<Selection>().paint, None);
    assert!(
        second
            .world()
            .resource::<rejoin::LastLobby>()
            .target
            .is_none()
    );
}

#[test]
fn downloaded_models_are_scoped_to_the_room_unless_locally_installed() {
    let local = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let row = include_str!("../../../nfm-sim/tests/fixtures/custom_car.csv")
        .lines()
        .next()
        .unwrap()
        .split(',')
        .collect::<Vec<_>>();
    let source = format!(
        "{}\nstat({})\nphysics({})",
        include_str!("../../../../assets/models/2000tornados.rad"),
        row[..5].join(","),
        row[5..21].join(",")
    );
    for (root, name) in [(local.path(), "local"), (cache.path(), "shared")] {
        std::fs::create_dir_all(root.join("cars")).unwrap();
        std::fs::write(root.join(format!("cars/{name}.rad")), &source).unwrap();
    }
    let mut library = library::Library::new(Some(local.path()));
    assert_eq!(library.cars.len(), 17);
    let local_library = library.clone();
    let options = nfm_content::RaceOptions {
        cars: vec!["cars/shared.rad".into()],
        directory: Some(cache.path().to_owned()),
        ..Default::default()
    };
    library.install_received(&options).unwrap();
    assert_eq!(library.cars.len(), 18);
    let mut selection = Selection {
        car: 17,
        ..Default::default()
    };
    library.discard_received(&mut selection, &local_library);
    assert_eq!(library.cars.len(), 17);
    assert_eq!(selection.car, 0);
    assert!(cache.path().join("cars/shared.rad").exists());
    std::fs::copy(
        cache.path().join("cars/shared.rad"),
        local.path().join("cars/shared.rad"),
    )
    .unwrap();
    assert_eq!(library::Library::new(Some(local.path())).cars.len(), 18);
}

#[test]
fn indexed_custom_car_can_be_selected_and_shared_without_rereading_disk() {
    let root = tempfile::tempdir().unwrap();
    let row = include_str!("../../../nfm-sim/tests/fixtures/custom_car.csv")
        .lines()
        .next()
        .unwrap()
        .split(',')
        .collect::<Vec<_>>();
    let source = format!(
        "{}\nstat({})\nphysics({})",
        include_str!("../../../../assets/models/2000tornados.rad"),
        row[..5].join(","),
        row[5..21].join(",")
    );
    std::fs::create_dir_all(root.path().join("cars")).unwrap();
    let path = root.path().join("cars/test.rad");
    std::fs::write(&path, &source).unwrap();
    let mut library = library::Library::initial(Some(root.path()));
    assert_eq!(
        library.cars.len(),
        16,
        "initial menu index must not scan custom files"
    );
    library.finish_index(true);
    assert_eq!(library.cars.len(), 17);
    let shared = nfm_net::lobby::shared_car_key(&source).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(library.local_car_index(&shared), Some(16));
    let (player, content) = library
        .network_player(
            Selection {
                car: 16,
                ..default()
            },
            &nfm_sim::player::PlayerSelection::default(),
        )
        .unwrap();
    assert_eq!(player.car.as_deref(), Some(shared.as_str()));
    assert_eq!(content.as_deref(), Some(source.as_str()));
}

#[test]
fn nickname_belongs_in_settings_and_controls_remain_on_home_and_in_pause() {
    use navigation::{Control, Intent};
    let mut app = home_app();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("menu.toml");
    let (store, _) = settings::Store::open(path.clone());
    app.insert_resource(store);
    let has = |app: &mut App, action| {
        app.world_mut()
            .query::<&Control>()
            .iter(app.world())
            .any(|c| c.intent == Intent::Menu(action))
    };
    assert!(!has(&mut app, Action::Nickname));
    assert!(has(&mut app, Action::Controls));
    activate(&mut app, Intent::Settings);
    activate(&mut app, Intent::Menu(Action::Nickname));
    app.world_mut()
        .resource_mut::<network::NetworkMenu>()
        .nickname = "Driver".into();
    action(&mut app, Action::Confirm);
    assert_eq!(*app.world().resource::<Page>(), Page::Home);
    assert_eq!(
        app.world().resource::<LocalPlayer>().0.nickname.as_deref(),
        Some("Driver")
    );
    assert!(app.world().resource::<settings::Panel>().open);
    preferences_saved(&mut app);
    let (_, saved) = settings::Store::open(path);
    assert_eq!(saved.nickname.as_deref(), Some("Driver"));
    activate(&mut app, Intent::Menu(Action::Nickname));
    app.world_mut()
        .resource_mut::<network::NetworkMenu>()
        .nickname = "Unsaved".into();
    settings_key(&mut app, KeyCode::Escape);
    assert!(app.world().resource::<settings::Panel>().open);
    assert_eq!(
        app.world().resource::<LocalPlayer>().0.nickname.as_deref(),
        Some("Driver")
    );
    activate(&mut app, Intent::CloseSettings);
    open_mode(&mut app);
    wait(&mut app, ready);
    action(&mut app, Action::Confirm);
    assert_eq!(*app.world().resource::<Page>(), Page::Cars);
    assert!(!has(&mut app, Action::Nickname));
    assert!(!has(&mut app, Action::Controls));
    // The pause controls path has independent UI coverage in pause_navigation.
}

#[test]
fn clipboard_paste_uses_the_focused_entry_and_keeps_session_text() {
    use navigation::Intent;
    let mut app = home_app();
    app.world_mut()
        .spawn((Window::default(), bevy::window::PrimaryWindow));
    activate(&mut app, Intent::Settings);
    activate(&mut app, Intent::Menu(Action::Nickname));
    app.world_mut()
        .non_send_mut::<crate::clipboard::Clipboard>()
        .set_text("A racer\n".into())
        .unwrap();
    address_tests::command(&mut app, KeyCode::KeyV, "v");
    assert_eq!(
        app.world().resource::<network::NetworkMenu>().nickname,
        "A racer"
    );
    action(&mut app, Action::Confirm);
    assert_eq!(
        app.world().resource::<LocalPlayer>().0.nickname.as_deref(),
        Some("A racer")
    );
}

#[test]
fn session_paint_is_remembered_per_model_and_resets_in_a_new_app() {
    let mut app = app();
    wait(&mut app, ready);
    action(&mut app, Action::Confirm);
    change_paint(&mut app);
    let painted = *app.world().resource::<Selection>();
    action(&mut app, Action::Next);
    assert!(app.world().resource::<Selection>().paint.is_none());
    action(&mut app, Action::Previous);
    assert_eq!(*app.world().resource::<Selection>(), painted);
    assert!(home_app().world().resource::<Selection>().paint.is_none());
}

#[test]
#[ignore = "requires local networking; run just test-game-network"]
fn network_lobby_preview_shares_painted_grid_and_keeps_the_guest_position_at_launch() {
    let (mut host, mut guest, _) = casual_lobby();
    if room_view(&host).unwrap().settings.fill_bots {
        action(&mut host, Action::Bots);
    }
    action(&mut guest, Action::Confirm);
    action(&mut guest, Action::Next);
    change_paint(&mut guest);
    let local_position = |app: &App| {
        app.world()
            .get::<Transform>(app.world().resource::<preview::Scene>().car)
            .unwrap()
            .translation
    };
    let car_count = |app: &mut App| {
        app.world_mut()
            .query::<&crate::presentation::CarVisual>()
            .iter(app.world())
            .count()
    };
    pump_apps(&mut [&mut host, &mut guest], |apps| {
        room_view(apps[0]) == room_view(apps[1])
            && room_view(apps[0]).unwrap().members[1]
                .selection
                .paint
                .is_some_and(|paint| paint.primary == Some([220, 55, 45]))
            && ready(apps[0].world())
            && ready(apps[1].world())
            && (local_position(apps[1]).x + 3.5).abs() < 0.001
    });
    assert_eq!(car_count(&mut host), 2);
    assert_eq!(car_count(&mut guest), 2);
    let before = local_position(&guest);
    assert!(local_position(&host).x.abs() < 0.001);
    let members = &room_view(&host).unwrap().members;
    assert_eq!(
        members[1].selection.paint.unwrap().primary,
        Some([220, 55, 45])
    );
    ready_player(&mut host);
    ready_player(&mut guest);
    pump_apps(&mut [&mut host, &mut guest], |apps| {
        room_view(apps[0]).unwrap().can_start()
    });
    action(&mut host, Action::Confirm);
    pump_apps(&mut [&mut host, &mut guest], |apps| {
        apps.iter()
            .all(|app| *app.world().resource::<Page>() == Page::Starting)
    });
    assert!(
        before.distance(local_position(&guest)) < 0.001,
        "launch must preserve the guest's preview grid pose"
    );
    assert_eq!(car_count(&mut host), 2);
    assert_eq!(car_count(&mut guest), 2);
}

#[test]
fn main_settings_rate_is_persisted_for_new_races() {
    use navigation::Intent;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("menu.toml");
    let mut config = crate::default_game_config();
    config.race.tick_hz = 21;
    let (store, preferences) = settings::Store::open(path.clone());
    let mut app = app_with_preferences(config, true, browse::Browser::default(), preferences);
    app.insert_resource(store);
    wait(&mut app, ready);
    activate(&mut app, Intent::Settings);
    activate(&mut app, Intent::Setting(settings::Row::Hdr, true));
    activate(&mut app, Intent::Setting(settings::Row::Music, false));
    assert!(!app.world().resource::<settings::Values>().display.hdr);

    activate(
        &mut app,
        Intent::Menu(Action::EditTiming(settings::Timing::Physics)),
    );
    app.world_mut().resource_mut::<settings::Panel>().timing = "22".into();
    activate(&mut app, Intent::Menu(Action::Confirm));
    activate(&mut app, Intent::CloseSettings);
    assert_eq!(app.world().resource::<Defaults>().race.tick_hz, 22);
    open_mode(&mut app);
    start_race(&mut app);
    wait(&mut app, World::contains_resource::<Race>);
    assert_eq!(app.world().resource::<Race>().definition.tick_hz(), 22);
    preferences_saved(&mut app);
    let text = std::fs::read_to_string(&path).unwrap();
    let saved: toml::Table = toml::from_str(&text).unwrap();
    assert_eq!(saved["display"]["hdr"].as_bool(), Some(false));
    assert_eq!(saved["tick_hz"].as_integer(), Some(22));
    drop(app);

    let fresh = crate::default_game_config();
    let (store, preferences) = settings::Store::open(path);
    let mut app = app_with_preferences(fresh, true, browse::Browser::default(), preferences);
    app.insert_resource(store);
    assert!(!app.world().resource::<settings::Values>().display.hdr);
    assert_eq!(app.world().resource::<Defaults>().race.tick_hz, 22);
    assert_eq!(
        app.world().resource::<settings::Values>().music_volume(),
        0.95
    );
    open_mode(&mut app);
    wait(&mut app, ready);
    start_race(&mut app);
    wait(&mut app, World::contains_resource::<Race>);
    assert_eq!(app.world().resource::<Race>().definition.tick_hz(), 22);
}

#[test]
fn configured_races_use_shared_preferences_and_settings_edits_persist() {
    use navigation::Intent;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("menu.toml");
    std::fs::write(
        &path,
        "[display]\nhdr=false\n[music]\nvolume=0.25\nmain_menu='nfm1_cars'",
    )
    .unwrap();
    let (store, preferences) = settings::Store::open(path.clone());
    let mut config = crate::default_game_config();
    config.race.tick_hz = 21;
    config.race.ai_planning_interval_ticks = Some(3);
    let mut app = app_with_preferences(config, false, browse::Browser::default(), preferences);
    app.insert_resource(store);
    app.world_mut()
        .spawn((Window::default(), bevy::window::PrimaryWindow));
    wait(&mut app, World::contains_resource::<Race>);
    assert_eq!(app.world().resource::<Race>().definition.tick_hz(), 21);
    assert_eq!(
        app.world()
            .resource::<Race>()
            .definition
            .ai_planning_interval_ticks(),
        3
    );
    assert!(!app.world().resource::<settings::Values>().display.hdr);
    assert_eq!(
        app.world().resource::<settings::Values>().music_volume(),
        0.25
    );
    return_to_menu(&mut app);
    assert_eq!(app.world().resource::<Defaults>().race.tick_hz, 21);
    activate(&mut app, Intent::Settings);
    activate(&mut app, Intent::Setting(settings::Row::Hdr, true));
    activate(&mut app, Intent::Setting(settings::Row::Effects, false));
    activate(
        &mut app,
        Intent::Menu(Action::EditTiming(settings::Timing::Physics)),
    );
    settings_tests::type_value(&mut app, "144");
    activate(&mut app, Intent::Menu(Action::Confirm));
    assert_eq!(app.world().resource::<Defaults>().race.tick_hz, 21);
    activate(
        &mut app,
        Intent::Menu(Action::EditTiming(settings::Timing::Planning)),
    );
    focus(&mut app, Intent::Entry);
    settings_tests::type_value(&mut app, "12");
    activate(&mut app, Intent::Menu(Action::Confirm));
    assert_eq!(
        app.world()
            .resource::<Defaults>()
            .race
            .ai_planning_interval_ticks,
        Some(3)
    );
    preferences_saved(&mut app);
    let (_, saved) = settings::Store::open(path);
    assert_eq!(saved.ai_planning_interval_ticks, Some(12));
    assert!(saved.display.hdr);
    assert_eq!(saved.music.main_menu, nfm_config::MenuTrack::Nfm1Cars);
    assert_eq!(saved.music.volume, 0.25);
    assert_eq!(saved.effects.volume, 0.95);
    assert_eq!(
        saved.tick_hz, 144,
        "save the preference without overriding this configured session"
    );
    activate(&mut app, Intent::CloseSettings);
    open_mode(&mut app);
    wait(&mut app, ready);
    start_race(&mut app);
    wait(&mut app, World::contains_resource::<Race>);
    assert_eq!(app.world().resource::<Race>().definition.tick_hz(), 21);
    assert_eq!(
        app.world()
            .resource::<Race>()
            .definition
            .ai_planning_interval_ticks(),
        3
    );
}

fn choose_room_role(app: &mut App, spectating: bool) {
    wait(app, |world| *world.resource::<Page>() == Page::RoomDetails);
    let id = app
        .world()
        .resource::<network::NetworkMenu>()
        .selected_room
        .unwrap();
    activate(
        app,
        navigation::Intent::Menu(if spectating {
            Action::SpectateRoom(id)
        } else {
            Action::JoinRoom(id)
        }),
    );
}

#[test]
fn singleplayer_startup_never_enters_connection_or_network_agreement_phases() {
    #[derive(Resource, Default)]
    struct InstalledReplacement(Option<bool>);

    for (from_menu, matching_grid) in [(false, false), (true, true), (true, false)] {
        let mut app = launch_app(from_menu);
        app.init_resource::<InstalledReplacement>().add_systems(
            Update,
            (|mut installed: ResMut<InstalledReplacement>,
              prepared: Option<Res<crate::presentation::PreparedRace>>| {
                installed.0 = Some(prepared.is_some());
            })
            .after(crate::race::RaceSystems::Load)
            .before(crate::presentation::setup)
            .run_if(resource_added::<Race>),
        );
        if from_menu && !matching_grid {
            app.add_systems(
                Update,
                (|grid: Option<ResMut<crate::presentation::GridHandoff>>| {
                    if let Some(mut grid) = grid {
                        grid.0[0] ^= 1;
                    }
                })
                .before(crate::race::RaceSystems::Load)
                .run_if(resource_added::<crate::presentation::GridHandoff>),
            );
        }
        let preview = if from_menu {
            open_mode(&mut app);
            wait(&mut app, ready);
            let root = app.world().resource::<preview::Scene>().root;
            start_race(&mut app);
            Some(root)
        } else {
            app.update();
            None
        };
        let overlay = app
            .world_mut()
            .query_filtered::<Entity, With<crate::presentation::StartupOverlay>>()
            .single(app.world())
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let phase = app.world().resource::<State<RacePhase>>().get();
            assert!(
                !matches!(
                    phase,
                    RacePhase::Connecting | RacePhase::ReceivingSettings | RacePhase::Synchronizing
                ),
                "offline startup entered {phase:?}"
            );
            if from_menu && *phase != RacePhase::Menu && !app.world().contains_resource::<Race>() {
                assert_eq!(
                    app.world().get::<Visibility>(overlay),
                    Some(&Visibility::Hidden),
                    "the completed grid covers loading during {phase:?}"
                );
            }
            if app.world().contains_resource::<Race>() {
                break;
            }
            if let Some(root) = preview {
                assert!(
                    app.world().get_entity(root).is_ok(),
                    "keep the preview until its race replacement is ready"
                );
                if *phase != RacePhase::Menu {
                    assert_eq!(
                        app.world().get::<Visibility>(root),
                        Some(&Visibility::Inherited)
                    );
                }
            }
            app.update();
            assert!(Instant::now() < deadline);
        }
        app.update();
        assert_eq!(
            *app.world().resource::<State<RacePhase>>().get(),
            RacePhase::Racing
        );
        assert!(matches!(
            app.world().resource::<Race>().mode,
            crate::race::Mode::Offline(_)
        ));
        assert_eq!(
            app.world().resource::<InstalledReplacement>().0,
            Some(!matching_grid),
            "only a matching menu grid can skip preparing replacements"
        );
        if let Some(root) = preview {
            assert_eq!(app.world().get_entity(root).is_ok(), matching_grid);
            assert_eq!(
                app.world()
                    .contains_resource::<crate::presentation::GridHandoff>(),
                matching_grid
            );
            assert_offline_menu_return(&mut app, root, matching_grid);
        }
    }
}

fn assert_offline_menu_return(app: &mut App, root: Entity, matching_grid: bool) {
    let raced_cars = app
        .world_mut()
        .query_filtered::<Entity, With<crate::presentation::CarVisual>>()
        .iter(app.world())
        .collect::<Vec<_>>();
    return_to_menu(app);
    wait(app, ready);
    if matching_grid {
        assert_eq!(app.world().resource::<preview::Scene>().root, root);
        assert_eq!(
            app.world().get::<Visibility>(root),
            Some(&Visibility::Inherited)
        );
    } else {
        assert!(app.world().get_entity(root).is_err());
    }
    for car in raced_cars {
        assert!(app.world().get_entity(car).is_err());
    }
    assert!(!app.world().contains_resource::<RetainedStage>());
}

#[test]
fn retained_stage_switches_ground_coverage_for_the_race_and_menu() {
    fn ground(world: &World, stage: Entity) -> (Handle<Mesh>, Visibility) {
        let children = world.get::<Children>(stage).unwrap();
        let child_named = |name| {
            children
                .iter()
                .find(|&entity| {
                    world
                        .get::<Name>(entity)
                        .is_some_and(|child| child.as_str() == name)
                })
                .unwrap()
        };
        let field = world.get::<Mesh3d>(child_named("Ground field")).unwrap();
        let fade = world
            .get::<Visibility>(child_named("Preview ground fade"))
            .unwrap();
        (field.0.clone(), *fade)
    }

    let mut app = app();
    wait(&mut app, ready);
    let stage = app.world().resource::<preview::Scene>().root;
    let (preview, Visibility::Inherited) = ground(app.world(), stage) else {
        panic!("the preview fade must be visible in the menu");
    };
    start_race(&mut app);
    wait(&mut app, World::contains_resource::<RetainedStage>);
    assert_eq!(app.world().resource::<RetainedStage>().root, stage);
    let (race, Visibility::Hidden) = ground(app.world(), stage) else {
        panic!("the fade must be hidden for the race");
    };
    let meshes = app.world().resource::<Assets<Mesh>>();
    assert_eq!(meshes.get(&preview).unwrap().count_vertices(), 6);
    assert_eq!(meshes.get(&race).unwrap().count_vertices(), 30);

    return_to_menu(&mut app);
    wait(&mut app, ready);
    assert_eq!(app.world().resource::<preview::Scene>().root, stage);
    assert_eq!(ground(app.world(), stage), (preview, Visibility::Inherited));
}

#[test]
fn returning_to_a_reloaded_stage_rebuilds_the_preview() {
    use crate::content::StageAsset;

    let mut app = app();
    wait(&mut app, ready);
    let root = app.world().resource::<preview::Scene>().root;
    let stage = app.world().resource::<Selection>().stage;
    let path = app.world().resource::<library::Library>().stage_path(stage);
    let asset = app
        .world()
        .resource::<AssetServer>()
        .get_handle::<StageAsset>(path)
        .unwrap();
    start_race(&mut app);
    wait(&mut app, World::contains_resource::<RetainedStage>);
    app.world_mut()
        .resource_mut::<Assets<StageAsset>>()
        .get_mut(&asset)
        .unwrap()
        .revision = std::sync::Arc::new(());

    return_to_menu(&mut app);
    wait(&mut app, ready);
    assert!(app.world().get_entity(root).is_err());
    assert_ne!(app.world().resource::<preview::Scene>().root, root);
    assert!(!app.world().contains_resource::<RetainedStage>());
}

#[test]
fn race_loading_holds_the_reveal_and_countdown_until_the_renderer_is_ready() {
    use crate::presentation::{PendingPresentation, WaitForRenderer};
    for (from_menu, failure) in [(true, false), (true, true), (false, false), (false, true)] {
        let mut app = launch_app(from_menu);
        app.insert_resource(WaitForRenderer);
        let preview = if from_menu {
            open_mode(&mut app);
            wait(&mut app, ready);
            let root = app.world().resource::<preview::Scene>().root;
            start_race(&mut app);
            Some(root)
        } else {
            None
        };
        wait(&mut app, World::contains_resource::<Race>);
        for _ in 0..4 {
            app.update();
        }
        let overlay = app
            .world_mut()
            .query_filtered::<Entity, With<crate::presentation::StartupOverlay>>()
            .single(app.world())
            .unwrap();
        assert_eq!(
            app.world().get::<Visibility>(overlay),
            Some(&if from_menu {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            })
        );
        if let Some(root) = preview {
            assert_eq!(
                app.world().get::<Visibility>(root),
                Some(&Visibility::Inherited)
            );
        }
        let hud = app
            .world_mut()
            .query_filtered::<Entity, With<crate::presentation::RaceHudLayer>>()
            .single(app.world())
            .unwrap();
        if from_menu {
            assert_eq!(
                app.world().get::<Visibility>(hud),
                Some(&Visibility::Hidden)
            );
        }
        assert_eq!(
            *app.world().resource::<State<RacePhase>>().get(),
            RacePhase::Loading
        );
        assert_eq!(app.world().resource::<Race>().start_label(), None);
        assert_eq!(app.world().resource::<Race>().current.frame, 0);

        app.world()
            .resource::<PendingPresentation>()
            .complete_for_test(if failure {
                Err("Graphics could not initialize".into())
            } else {
                Ok(())
            });
        let expected = if failure {
            RacePhase::Failed
        } else {
            RacePhase::Racing
        };
        wait(&mut app, |world| {
            *world.resource::<State<RacePhase>>().get() == expected
        });
        assert_eq!(
            app.world().get::<Visibility>(overlay),
            Some(&if failure {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            })
        );
        if failure {
            assert_eq!(
                app.world().resource::<Race>().error.as_deref(),
                Some("Graphics could not initialize"),
            );
        } else {
            app.world_mut().run_schedule(FixedUpdate);
            assert_eq!(
                app.world().resource::<Race>().start_label().as_deref(),
                Some("3")
            );
            app.update();
            assert_eq!(
                app.world().get::<Visibility>(hud),
                Some(&Visibility::Inherited)
            );
            return_to_menu(&mut app);
            assert_eq!(
                app.world().get::<Visibility>(hud),
                Some(&Visibility::Hidden)
            );
        }
    }
}

#[test]
fn freeplay_opponent_pool_toggles_in_place_and_generates_the_selected_models() {
    let mut app = app();
    wait(&mut app, ready);
    let original = app.world().resource::<preview::Scene>().root;
    activate(&mut app, navigation::Intent::Menu(Action::OpponentPool));
    assert_eq!(*app.world().resource::<Page>(), Page::OpponentPool);
    activate(
        &mut app,
        navigation::Intent::Menu(Action::AllOpponents(false)),
    );
    let intent = navigation::Intent::Menu(Action::ToggleOpponent(3));
    let car_button = button(&mut app, intent);
    activate(&mut app, intent);
    assert_eq!(car_button, button(&mut app, intent));
    assert_eq!(app.world().resource::<preview::Scene>().root, original);
    assert!(
        app.world()
            .resource::<opponents::Pool>()
            .enabled(CAR_NAMES[3])
    );
    action(&mut app, Action::Back);
    assert_eq!(*app.world().resource::<Page>(), Page::Tracks);
    start_race(&mut app);
    wait(&mut app, World::contains_resource::<Race>);
    let options = &app.world().resource::<crate::race::RaceSettings>().options;
    assert_eq!(options.bots, 6);
    assert!(options.cars[1..].iter().all(|car| car == CAR_NAMES[3]));
    assert_eq!(options.ai.len(), 6);
    return_to_menu(&mut app);
    assert!(
        !app.world()
            .resource::<opponents::Pool>()
            .enabled(CAR_NAMES[1])
    );
}

#[test]
fn disabling_the_freeplay_pool_launches_a_solo_race_and_back_restores_car_selection() {
    let mut app = app();
    wait(&mut app, ready);
    action(&mut app, Action::Confirm);
    assert_eq!(*app.world().resource::<Page>(), Page::Cars);
    activate(&mut app, navigation::Intent::Menu(Action::OpponentPool));
    activate(
        &mut app,
        navigation::Intent::Menu(Action::AllOpponents(false)),
    );
    action(&mut app, Action::Back);
    assert_eq!(*app.world().resource::<Page>(), Page::Cars);
    start_race(&mut app);
    wait(&mut app, World::contains_resource::<Race>);
    let options = &app.world().resource::<crate::race::RaceSettings>().options;
    assert_eq!(options.bots, 0);
    assert_eq!(options.cars.len(), 1);
    assert_eq!(options.ai, []);
}

#[test]
fn freeplay_pool_can_spawn_custom_bot_models_with_original_player_paint() {
    let directory = tempfile::tempdir().unwrap();
    std::fs::create_dir(directory.path().join("cars")).unwrap();
    let row = include_str!("../../../nfm-sim/tests/fixtures/custom_car.csv")
        .lines()
        .next()
        .unwrap()
        .split(',')
        .collect::<Vec<_>>();
    let source = format!(
        "{}\nstat({})\nphysics({})",
        include_str!("../../../../assets/models/2000tornados.rad"),
        row[..5].join(","),
        row[5..21].join(",")
    );
    let expected = nfm_sim::car::CarDefinition::custom(&source).unwrap().spec();
    std::fs::write(directory.path().join("cars/test.rad"), source).unwrap();
    let mut config = crate::default_game_config();
    config.race.directory = Some(directory.path().to_owned());
    let mut app = app_with_config(config, true);
    open_mode(&mut app);
    wait(&mut app, ready);
    activate(&mut app, navigation::Intent::Menu(Action::OpponentPool));
    activate(
        &mut app,
        navigation::Intent::Menu(Action::AllOpponents(false)),
    );
    activate(
        &mut app,
        navigation::Intent::Menu(Action::ToggleOpponent(16)),
    );
    action(&mut app, Action::Back);
    start_race(&mut app);
    wait(&mut app, World::contains_resource::<Race>);
    let options = &app.world().resource::<crate::race::RaceSettings>().options;
    assert!(options.cars[1..].iter().all(|key| key == "cars/test.rad"));
    assert_eq!(
        app.world().resource::<Race>().definition.cars()[1].spec(),
        expected
    );
    assert!(
        options
            .paint
            .iter()
            .all(|paint| *paint == nfm_sim::definition::CarPaint::default())
    );
}

mod nearby_tests;
