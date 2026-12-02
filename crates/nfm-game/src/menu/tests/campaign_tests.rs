//! Exercise result acknowledgement through the real menu transition and preview loader.
use super::*;
use nfm_content::campaign::Edition;
use nfm_sim::race::{Outcome, PlayerId, Victory};

fn campaign_race(edition: Edition, index: usize, path: &std::path::Path) -> App {
    campaign_race_at(edition, index, index, path)
}

fn campaign_race_at(
    edition: Edition,
    unlocked: usize,
    index: usize,
    path: &std::path::Path,
) -> App {
    let mut app = home_app();
    let mut campaigns = campaign::Campaigns::at_path(path.into());
    for completed in 0..unlocked {
        assert!(campaigns.progress.win(edition, completed));
    }
    nfm_content::user_data::save_progress(path, &campaigns.progress).unwrap();
    app.insert_resource(campaigns);
    app.world_mut()
        .resource_mut::<network::NetworkMenu>()
        .choice = match edition {
        Edition::Nfm1 => network::Choice::Nfm1,
        Edition::Nfm2 => network::Choice::Nfm2,
    };
    open_mode(&mut app);
    {
        let mut selection = app.world_mut().resource_mut::<Selection>();
        selection.stage = edition.stage(index).unwrap() - 1;
        selection.car = 1;
        selection.paint = Some(nfm_sim::definition::CarPaint {
            primary: Some([20, 140, 230]),
            secondary: Some([230, 110, 20]),
        });
    }
    wait(&mut app, ready);
    start_race(&mut app);
    wait(&mut app, World::contains_resource::<Race>);
    app
}

fn finish(app: &mut App, winner: u8) {
    {
        let mut race = app.world_mut().resource_mut::<Race>();
        race.current.race.outcome = Outcome::Won {
            player: PlayerId(winner),
            by: Victory::Race,
        };
        race.previous = race.current.clone();
    }
    // Freeze the driving fixture while the real progress/result systems run.
    app.world_mut().resource_mut::<crate::race::RaceUi>().page = crate::race::PausePage::Menu;
    app.update();
    app.world_mut().resource_mut::<crate::race::RaceUi>().page = crate::race::PausePage::Closed;
}

fn acknowledge(app: &mut App) {
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Enter);
    app.world_mut()
        .run_system_once(crate::race::handle_controls)
        .unwrap();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.update();
}

#[test]
fn campaign_results_continue_at_the_next_stages_car_picker() {
    for (edition, index) in [(Edition::Nfm1, 0), (Edition::Nfm2, 0), (Edition::Nfm1, 9)] {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("progress.toml");
        let mut app = campaign_race(edition, index, &path);
        let player = app.world().resource::<LocalPlayer>().0.clone();
        finish(&mut app, 0);
        acknowledge(&mut app);
        assert_eq!(*app.world().resource::<Page>(), Page::Cars);
        assert_eq!(
            app.world()
                .resource::<network::NetworkMenu>()
                .choice
                .edition(),
            Some(edition)
        );
        assert_eq!(
            app.world().resource::<Selection>().stage + 1,
            edition.stage(index + 1).unwrap()
        );
        assert_eq!(app.world().resource::<LocalPlayer>().0, player);
        assert_eq!(app.world().resource::<Selection>().car, 1);
        assert_eq!(app.world().resource::<Selection>().paint, player.paint);
        wait(&mut app, |_| {
            nfm_content::user_data::load_progress(&path)
                .unwrap()
                .completed(edition)
                == index + 1
        });
        assert!(!app.world().contains_resource::<ContinueSingleplayer>());
        wait(&mut app, ready);
        start_race(&mut app);
        wait(&mut app, World::contains_resource::<Race>);
        let active = app.world().resource::<campaign::Active>();
        assert_eq!(active.campaign.id, edition.id());
        assert_eq!(active.index, index + 1);
    }
}

#[test]
fn campaign_end_loss_and_explicit_exit_return_home() {
    for (edition, index, winner, explicit_exit) in [
        (Edition::Nfm1, 10, 0, false),
        (Edition::Nfm2, 16, 0, false),
        (Edition::Nfm1, 0, 0, true),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let mut app = campaign_race(edition, index, &directory.path().join("progress.toml"));
        finish(&mut app, winner);
        if explicit_exit {
            return_to_menu(&mut app);
        } else {
            acknowledge(&mut app);
        }
        assert_eq!(*app.world().resource::<Page>(), Page::Home);
        assert!(!app.world().contains_resource::<ContinueSingleplayer>());
        assert!(!app.world().contains_resource::<campaign::Active>());
    }
}

#[test]
fn custom_campaign_is_discovered_launched_and_continued_through_the_menu() {
    let directory = tempfile::tempdir().unwrap();
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/content");
    let mut config = crate::default_game_config();
    config.race.directory = Some(source.clone());
    let mut app = app_with_config(config, true);
    let custom = app.world().resource::<campaign::Campaigns>().custom.clone();
    assert_eq!(custom.len(), 1);
    let mut progress = campaign::Campaigns::at_path(directory.path().join("progress.toml"));
    progress.custom = custom;
    app.insert_resource(progress);
    action(&mut app, Action::Confirm);
    let choice = network::Choice::CustomCampaign(0);
    activate(&mut app, navigation::Intent::Choose(choice));
    assert_eq!(*app.world().resource::<Page>(), Page::Tracks);
    assert_eq!(app.world().resource::<Selection>().stage, 0);
    wait(&mut app, ready);
    action(&mut app, Action::Next);
    assert!(
        app.world()
            .resource::<campaign::Campaigns>()
            .lock_reason(
                choice,
                *app.world().resource::<Selection>(),
                app.world().resource::<library::Library>()
            )
            .is_some()
    );
    action(&mut app, Action::Previous);
    wait(&mut app, ready);
    start_race(&mut app);
    // Song override is installed at button activation, before camera travel.
    assert_eq!(
        app.world().resource::<crate::audio::StageSong>().0,
        crate::content::StageMusic::Bundled(8)
    );
    wait(&mut app, World::contains_resource::<Race>);
    assert_eq!(
        app.world()
            .resource::<crate::race::RaceSettings>()
            .options
            .cars
            .last()
            .unwrap(),
        "masheen"
    );
    assert_eq!(
        app.world()
            .resource::<Race>()
            .definition
            .track()
            .ambush_spots,
        [[0, 0, 4000]]
    );
    finish(&mut app, 0);
    acknowledge(&mut app);
    assert_eq!(*app.world().resource::<Page>(), Page::Cars);
    assert_eq!(app.world().resource::<Selection>().stage, 2);
    assert_eq!(
        app.world().resource::<network::NetworkMenu>().choice,
        choice
    );
    let campaigns = app.world().resource::<campaign::Campaigns>();
    assert_eq!(
        campaigns.progress.completed_campaign(&campaigns.custom[0]),
        1
    );
    assert!(campaigns.custom[0].car_available("masheen", 1));
    action(&mut app, Action::ResetProgress);
    action(&mut app, Action::Confirm);
    let campaigns = app.world().resource::<campaign::Campaigns>();
    assert_eq!(
        campaigns.progress.completed_campaign(&campaigns.custom[0]),
        0
    );
}

#[test]
fn replaying_an_earlier_campaign_stage_resumes_from_that_race_not_saved_progress() {
    for (winner, explicit_exit, expected) in
        [(1, false, 1), (0, false, 2), (1, true, 1), (0, true, 2)]
    {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("progress.toml");
        let mut app = campaign_race_at(Edition::Nfm1, 5, 1, &path);
        finish(&mut app, winner);
        if explicit_exit {
            return_to_menu(&mut app);
            assert_eq!(*app.world().resource::<Page>(), Page::Home);
            action(&mut app, Action::Confirm);
            activate(&mut app, navigation::Intent::Choose(network::Choice::Nfm1));
        } else {
            acknowledge(&mut app);
            assert_eq!(*app.world().resource::<Page>(), Page::Cars);
        }
        assert_eq!(app.world().resource::<Selection>().stage, expected);
        let fresh = campaign::Campaigns::at_path(path);
        let mut selection = Selection::default();
        fresh.begin(
            network::Choice::Nfm1,
            &mut selection,
            app.world().resource::<library::Library>(),
        );
        assert_eq!(selection.stage, 5, "fresh application uses saved unlocks");
    }
}

#[test]
fn freeplay_results_restore_the_track_picker_and_draw_again_from_the_same_pool() {
    for winner in [Some(0), Some(1), None] {
        let mut app = home_app();
        activate(&mut app, navigation::Intent::Settings);
        activate(
            &mut app,
            navigation::Intent::Menu(Action::EditTiming(settings::Timing::Physics)),
        );
        app.world_mut().resource_mut::<settings::Panel>().timing = "119".into();
        activate(&mut app, navigation::Intent::Menu(Action::Confirm));
        activate(&mut app, navigation::Intent::CloseSettings);
        open_mode(&mut app);
        wait(&mut app, ready);
        {
            let library = app.world().resource::<library::Library>().clone();
            let mut pool = app.world_mut().resource_mut::<opponents::Pool>();
            pool.select_all(&library, false);
            pool.toggle("nimi");
            pool.toggle("leadoxide");
        }
        {
            let mut selection = app.world_mut().resource_mut::<Selection>();
            selection.stage = 27;
            selection.car = 1;
            selection.paint = Some(nfm_sim::definition::CarPaint {
                primary: Some([200, 80, 30]),
                secondary: Some([30, 70, 200]),
            });
        }
        app.update(); // Start loading the directly edited selection.
        wait(&mut app, ready);
        let selected = *app.world().resource::<Selection>();
        start_race(&mut app);
        wait(&mut app, World::contains_resource::<Race>);
        let previous = app
            .world()
            .resource::<crate::race::RaceSettings>()
            .options
            .clone();
        if let Some(winner) = winner {
            finish(&mut app, winner);
        } else {
            let mut race = app.world_mut().resource_mut::<Race>();
            race.current.cars[0].physics.dest = true;
            race.previous = race.current.clone();
        }
        acknowledge(&mut app);
        assert_eq!(*app.world().resource::<Page>(), Page::Tracks);
        assert_eq!(
            app.world().resource::<network::NetworkMenu>().choice,
            network::Choice::Freeplay
        );
        assert_eq!(*app.world().resource::<Selection>(), selected);
        assert_eq!(
            *app.world().resource::<crate::audio::MenuTheme>(),
            crate::audio::MenuTheme::Tracks
        );
        assert_eq!(
            app.world().resource::<browse::Browser>().groups().0,
            browse::TrackGroup::Multiplayer
        );
        let pool = app.world().resource::<opponents::Pool>();
        assert!(pool.enabled("nimi") && pool.enabled("leadoxide") && !pool.enabled("masheen"));
        wait(&mut app, ready);
        start_race(&mut app);
        wait(&mut app, World::contains_resource::<Race>);
        let next = &app.world().resource::<crate::race::RaceSettings>().options;
        assert_eq!(next.stage, previous.stage);
        assert_eq!(next.cars[0], previous.cars[0]);
        assert_eq!(next.paint, previous.paint);
        assert_eq!(next.tick_hz, previous.tick_hz);
        assert_eq!(next.experimental_scaling, previous.experimental_scaling);
        assert_eq!(next.bots, previous.bots);
        assert!(
            next.cars[1..]
                .iter()
                .all(|car| ["nimi", "leadoxide"].contains(&car.as_str()))
        );
        assert_ne!(next.seed, previous.seed, "Start chooses a fresh race seed");
    }
}
