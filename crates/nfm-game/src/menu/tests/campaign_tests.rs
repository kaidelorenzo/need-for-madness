//! Exercise result acknowledgement through the real menu transition and preview loader.
use super::*;
use nfm_content::campaign::Edition;
use nfm_sim::race::{Outcome, PlayerId, Victory};

fn campaign_race(edition: Edition, index: usize, path: &std::path::Path) -> App {
    let mut app = home_app();
    let mut campaigns = campaign::Campaigns::at_path(path.into());
    for completed in 0..index {
        assert!(campaigns.progress.win(edition, completed));
    }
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
        assert_eq!(
            nfm_content::user_data::load_progress(&path)
                .unwrap()
                .completed(edition),
            index + 1
        );
        assert!(!app.world().contains_resource::<ContinueCampaign>());
        wait(&mut app, ready);
        start_race(&mut app);
        wait(&mut app, World::contains_resource::<Race>);
        let active = app.world().resource::<campaign::Active>();
        assert_eq!(active.edition, edition);
        assert_eq!(active.index, index + 1);
    }
}

#[test]
fn campaign_end_loss_and_explicit_exit_return_home() {
    for (edition, index, winner, explicit_exit) in [
        (Edition::Nfm1, 10, 0, false),
        (Edition::Nfm2, 16, 0, false),
        (Edition::Nfm1, 0, 1, false),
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
        assert!(!app.world().contains_resource::<ContinueCampaign>());
        assert!(!app.world().contains_resource::<campaign::Active>());
    }
}
