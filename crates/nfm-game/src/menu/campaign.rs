//! Local campaign progress; freeplay uses the same race presets without awards.
use super::{Selection, network::Choice};
use crate::race::Race;
use bevy::prelude::*;
use nfm_content::{
    campaign::{Edition, Progress},
    user_data,
};

#[derive(Resource)]
pub(super) struct Campaigns {
    pub progress: Progress,
    pub error: Option<String>,
    pub reset: Option<Edition>,
    pub preset: Option<Edition>,
    path: Option<std::path::PathBuf>,
    writable: bool,
}
impl Default for Campaigns {
    fn default() -> Self {
        let path = user_data::progress_path();
        let result = path
            .as_ref()
            .map_err(ToString::to_string)
            .and_then(|path| user_data::load_progress(path).map_err(|e| e.to_string()));
        let (progress, error) = match result {
            Ok(progress) => (progress, None),
            Err(error) => (Progress::default(), Some(error)),
        };
        let writable = error.is_none();
        Self {
            progress,
            error,
            writable,
            reset: None,
            preset: None,
            path: path.ok(),
        }
    }
}
/// Acknowledging race results may continue a campaign; an explicit menu exit does not.
#[derive(Resource)]
pub(crate) struct ContinueCampaign;

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Continuation<'w> {
    requested: Option<Res<'w, ContinueCampaign>>,
    active: Option<Res<'w, Active>>,
    race: Option<Res<'w, Race>>,
}
impl Continuation<'_> {
    pub(super) fn select(&self, selection: &mut Selection) -> Option<Choice> {
        self.requested.as_ref()?;
        self.active
            .as_ref()?
            .next_selection(self.race.as_ref()?, selection)
    }
}

#[derive(Resource)]
pub(super) struct Active {
    pub edition: Edition,
    pub index: usize,
    recorded: bool,
}
impl Campaigns {
    pub fn lock_reason(&self, choice: Choice, selection: Selection) -> Option<String> {
        let edition = choice.edition()?;
        let index = edition.index(selection.stage + 1)?;
        if !self.progress.stage_available(edition, index) {
            Some(format!("Locked — win stage {index} to unlock this track"))
        } else if !edition.car_available(selection.car, self.progress.completed(edition)) {
            Some("Locked — choose an unlocked car to race".into())
        } else {
            None
        }
    }
    #[cfg(test)]
    pub(super) fn at_path(path: std::path::PathBuf) -> Self {
        Self {
            progress: user_data::load_progress(&path).unwrap(),
            path: Some(path),
            error: None,
            reset: None,
            preset: None,
            writable: true,
        }
    }
    pub fn edition(&self, choice: Choice) -> Option<Edition> {
        choice.edition().or_else(|| {
            (choice == Choice::Freeplay)
                .then_some(self.preset)
                .flatten()
        })
    }
    pub fn begin(&self, choice: Choice, selection: &mut Selection) {
        if let Some(edition) = self.edition(choice) {
            if choice.edition().is_some() {
                let index = self.progress.completed(edition).min(edition.len() - 1);
                selection.stage = edition.stage(index).unwrap() - 1;
                if !edition.car_available(selection.car, self.progress.completed(edition)) {
                    selection.car = 0;
                }
            } else if edition.index(selection.stage + 1).is_none() {
                selection.stage = edition.stage(0).unwrap() - 1;
            }
        }
    }
    pub fn options(
        &self,
        choice: Choice,
        selection: &Selection,
        defaults: &nfm_content::RaceOptions,
        library: &super::library::Library,
    ) -> Result<nfm_content::RaceOptions, Box<dyn std::error::Error>> {
        let Some(edition) = self.edition(choice) else {
            return library.options(*selection, defaults).map_err(Into::into);
        };
        let index = edition
            .index(selection.stage + 1)
            .ok_or("stage is not part of this campaign")?;
        if let Some(reason) = self.lock_reason(choice, *selection) {
            return Err(reason.into());
        }
        let mut options = edition.race(index, &library.cars[selection.car].key, defaults)?;
        if selection.car >= 16 {
            options.directory = Some(library.root.clone());
        }
        Ok(options)
    }
    pub fn save(&mut self) {
        if !self.writable {
            return;
        }
        self.error = match &self.path {
            Some(path) => user_data::save_progress(path, &self.progress)
                .err()
                .map(|e| e.to_string()),
            None => Some("No save directory available".into()),
        };
    }
    pub fn reset_confirmed(&mut self) {
        if let Some(edition) = self.reset.take() {
            self.progress.reset(edition);
            self.writable = true;
            self.save();
        }
    }
}
impl Active {
    pub(super) fn next_selection(&self, race: &Race, selection: &mut Selection) -> Option<Choice> {
        let snapshot = race.official_snapshot()?;
        if !matches!(snapshot.race.outcome, nfm_sim::race::Outcome::Won { player, .. } if player.0 == 0)
        {
            return None;
        }
        selection.stage = self.edition.stage(self.index + 1)? - 1;
        Some(match self.edition {
            Edition::Nfm1 => Choice::Nfm1,
            Edition::Nfm2 => Choice::Nfm2,
        })
    }
}

pub(super) fn active(edition: Edition, stage: usize) -> Active {
    Active {
        edition,
        index: edition.index(stage).expect("validated campaign stage"),
        recorded: false,
    }
}
pub(super) fn install(app: &mut App) {
    app.init_resource::<Campaigns>()
        .add_systems(Update, record.run_if(resource_exists::<Race>));
}
fn record(race: Res<Race>, mut active: Option<ResMut<Active>>, mut campaigns: ResMut<Campaigns>) {
    let Some(active) = active.as_deref_mut().filter(|active| !active.recorded) else {
        return;
    };
    let Some(snapshot) = race.official_snapshot() else {
        return;
    };
    if matches!(snapshot.race.outcome, nfm_sim::race::Outcome::Won { player, .. } if player.0 == 0)
    {
        active.recorded = true;
        if campaigns.progress.win(active.edition, active.index) {
            campaigns.save();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use nfm_sim::{
        definition::RaceDefinition,
        race::{Outcome, PlayerId, Simulation, Victory},
        roster::PlayerCount,
    };
    #[test]
    fn campaign_wins_save_once_and_freeplay_does_not_award_progress() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("progress.toml");
        let definition = RaceDefinition::practice(PlayerCount::new(1).unwrap());
        let simulation = Simulation::from_definition(&definition);
        let mut snapshot = simulation.snapshot();
        snapshot.race.outcome = Outcome::Won {
            player: PlayerId(0),
            by: Victory::Race,
        };
        let mut world = World::new();
        world.insert_resource(Campaigns::at_path(path.clone()));
        world.insert_resource(active(Edition::Nfm1, 1));
        world.insert_resource(Race {
            mode: crate::race::Mode::Offline(Box::new(simulation)),
            previous: snapshot.clone(),
            current: snapshot,
            definition: definition.into(),
            error: None,
            start: crate::race::StartSequence::Running,
        });
        world.run_system_once(record).unwrap();
        world.run_system_once(record).unwrap();
        assert_eq!(
            user_data::load_progress(&path)
                .unwrap()
                .completed(Edition::Nfm1),
            1
        );
        world.remove_resource::<Active>();
        world.run_system_once(record).unwrap();
        assert_eq!(
            world
                .resource::<Campaigns>()
                .progress
                .completed(Edition::Nfm1),
            1
        );
        let mut campaigns = world.resource_mut::<Campaigns>();
        campaigns.preset = Some(Edition::Nfm1);
        let mut selection = Selection {
            stage: 10,
            ..Default::default()
        };
        campaigns.begin(Choice::Freeplay, &mut selection);
        assert_eq!(selection.stage, 0);
        campaigns.progress.win(Edition::Nfm2, 0);
        campaigns.reset = Some(Edition::Nfm1);
        campaigns.reset_confirmed();
        let saved = user_data::load_progress(&path).unwrap();
        assert_eq!(saved.completed(Edition::Nfm1), 0);
        assert_eq!(saved.completed(Edition::Nfm2), 1);
    }
}
