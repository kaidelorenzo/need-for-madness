//! Local campaign progress; freeplay uses the same race presets without awards.
mod storage;

use super::{Selection, network::Choice};
use crate::race::Race;
use bevy::prelude::*;
use nfm_content::{
    campaign::{Campaign, Edition, Progress},
    user_data,
};
use std::collections::BTreeMap;

#[derive(Resource, Clone)]
pub(super) struct Campaigns {
    pub progress: Progress,
    pub error: Option<String>,
    pub reset: Option<Choice>,
    pub custom: Vec<std::sync::Arc<Campaign>>,
    pub preset: Option<Edition>,
    path: Option<std::path::PathBuf>,
    writable: bool,
    dirty: bool,
    // Session-only return locations; disk progress supplies the first selection.
    resume: BTreeMap<String, usize>,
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
            dirty: false,
            resume: BTreeMap::new(),
            reset: None,
            custom: Vec::new(),
            preset: None,
            path: path.ok(),
        }
    }
}
/// Acknowledging results returns to singleplayer selection. Explicit menu exits
/// remember the campaign return stage without bypassing the home screen.
#[derive(Resource)]
pub(crate) struct ContinueSingleplayer;

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Continuation<'w> {
    requested: Option<Res<'w, ContinueSingleplayer>>,
    active: Option<Res<'w, Active>>,
    race: Option<Res<'w, Race>>,
}
impl Continuation<'_> {
    pub(super) fn select(
        &self,
        selection: &mut Selection,
        library: &super::library::Library,
        campaigns: &mut Campaigns,
    ) -> Option<Choice> {
        let race = self.race.as_ref()?;
        let Some(active) = self.active.as_ref() else {
            self.requested.as_ref()?;
            return matches!(race.mode, crate::race::Mode::Offline(_)).then_some(Choice::Freeplay);
        };
        let won = race.official_snapshot().is_some_and(|snapshot| {
            matches!(snapshot.race.outcome, nfm_sim::race::Outcome::Won {player,..} if player.0 == 0)
        });
        let next = active.index + usize::from(won);
        let index = next.min(active.campaign.stages.len() - 1);
        campaigns.resume.insert(active.campaign.id.clone(), index);
        self.requested.as_ref()?;
        // Completing a campaign returns home, keeping its final stage selected.
        let stage = active.campaign.stages.get(next)?;
        selection.stage = library.stages.iter().position(|e| e.key == stage.track)?;
        match active.campaign.id.as_str() {
            "nfm1" => Some(Choice::Nfm1),
            "nfm2" => Some(Choice::Nfm2),
            id => campaigns
                .custom
                .iter()
                .position(|c| c.id == id)
                .map(Choice::CustomCampaign),
        }
    }
}

#[derive(Resource)]
pub(crate) struct Active {
    pub campaign: std::sync::Arc<Campaign>,
    pub index: usize,
    recorded: bool,
}
impl Campaigns {
    /// Placeholder until progress and custom campaigns are loaded off-thread.
    pub(super) fn loading() -> Self {
        Self {
            progress: Progress::default(),
            error: None,
            reset: None,
            custom: Vec::new(),
            preset: None,
            path: None,
            writable: false,
            dirty: false,
            resume: BTreeMap::new(),
        }
    }
    pub fn selected(&self, choice: Choice) -> Option<&Campaign> {
        match choice {
            Choice::CustomCampaign(index) => {
                self.custom.get(index).map(std::convert::AsRef::as_ref)
            }
            _ => self.edition(choice).map(Edition::definition),
        }
    }
    pub fn discover(&mut self, library: &mut super::library::Library) {
        let root = library.root.clone();
        self.custom.clear();
        let Ok(files) = std::fs::read_dir(root.join("campaigns")) else {
            return;
        };
        let mut paths: Vec<_> = files
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.path())
            .collect();
        paths.sort();
        let mut ids = std::collections::BTreeSet::from(["nfm1".to_owned(), "nfm2".to_owned()]);
        for path in paths.into_iter().take(128) {
            let key = path
                .join("campaign.toml")
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            match Campaign::load(&root, &key) {
                Ok(campaign) if ids.insert(campaign.id.clone()) => {
                    match library.include_campaign(&campaign) {
                        Ok(()) => self.custom.push(campaign.into()),
                        Err(error) => warn!(%error,"campaign references unavailable content"),
                    }
                }
                Ok(campaign) => warn!(id=%campaign.id,"duplicate campaign id skipped"),
                Err(error) => warn!(%error,"custom campaign skipped"),
            }
        }
        if self
            .custom
            .iter()
            .any(|campaign| !self.progress.is_valid_for(campaign))
        {
            self.progress = Progress::default();
            let result = self
                .path
                .as_ref()
                .ok_or_else(|| "No save directory available".to_owned())
                .and_then(|path| user_data::atomic_write(path, b"").map_err(|e| e.to_string()));
            self.error = result.err();
            self.writable = self.error.is_none();
        }
    }
    pub fn stage_index(
        &self,
        choice: Choice,
        selection: Selection,
        library: &super::library::Library,
    ) -> Option<usize> {
        let key = &library.stages.get(selection.stage)?.key;
        self.selected(choice)?
            .stages
            .iter()
            .position(|s| &s.track == key)
    }
    pub fn intro(
        &self,
        choice: Choice,
        selection: Selection,
        library: &super::library::Library,
    ) -> Option<&str> {
        let campaign = self.selected(choice)?;
        let index = self.stage_index(choice, selection, library)?;
        let intro = campaign.stages[index].messages.intro.as_str();
        (!intro.is_empty()).then_some(intro)
    }
    pub fn lock_reason(
        &self,
        choice: Choice,
        selection: Selection,
        library: &super::library::Library,
    ) -> Option<String> {
        if !choice.is_campaign() {
            return None;
        }
        let campaign = self.selected(choice)?;
        let index = self.stage_index(choice, selection, library)?;
        let completed = self.progress.completed_campaign(campaign);
        if index > completed {
            Some(format!("Locked — win stage {index} to unlock this track"))
        } else if !campaign.car_available(&library.cars[selection.car].key, completed) {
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
            custom: Vec::new(),
            preset: None,
            writable: true,
            dirty: false,
            resume: BTreeMap::new(),
        }
    }
    pub fn edition(&self, choice: Choice) -> Option<Edition> {
        choice.edition().or_else(|| {
            (choice == Choice::Freeplay)
                .then_some(self.preset)
                .flatten()
        })
    }
    pub fn begin(
        &self,
        choice: Choice,
        selection: &mut Selection,
        library: &super::library::Library,
    ) {
        let Some(campaign) = self.selected(choice) else {
            return;
        };
        let completed = self.progress.completed_campaign(campaign);
        let index = if choice.is_campaign() {
            self.resume
                .get(&campaign.id)
                .copied()
                .unwrap_or(completed)
                .min(completed)
                .min(campaign.stages.len() - 1)
        } else {
            self.stage_index(choice, *selection, library).unwrap_or(0)
        };
        if let Some(stage) = library
            .stages
            .iter()
            .position(|e| e.key == campaign.stages[index].track)
        {
            selection.stage = stage;
        }
        if choice.is_campaign()
            && !campaign.car_available(&library.cars[selection.car].key, completed)
            && let Some(car) = library
                .cars
                .iter()
                .position(|e| campaign.car_available(&e.key, completed))
        {
            selection.car = car;
        }
    }
    pub fn options(
        &self,
        choice: Choice,
        selection: &Selection,
        defaults: &nfm_content::RaceOptions,
        library: &super::library::Library,
    ) -> Result<nfm_content::RaceOptions, Box<dyn std::error::Error>> {
        let Some(campaign) = self.selected(choice) else {
            return library.options(*selection, defaults).map_err(Into::into);
        };
        let index = self
            .stage_index(choice, *selection, library)
            .ok_or("stage is not part of this campaign")?;
        if let Some(reason) = self.lock_reason(choice, *selection, library) {
            return Err(reason.into());
        }
        let mut defaults = defaults.clone();
        defaults.directory = Some(library.root.clone());
        let player = &library.cars[selection.car].key;
        let options = if choice.is_campaign() {
            campaign.race(index, player, &defaults)?
        } else {
            campaign.practice_race(index, player, &defaults)?
        };
        Ok(options)
    }
    fn queue_save(&mut self) {
        if self.writable {
            if self.path.is_some() {
                self.dirty = true;
            } else {
                self.error = Some("No save directory available".into());
            }
        }
    }
    pub fn reset_confirmed(&mut self) {
        if let Some(choice) = self.reset.take() {
            if let Some(id) = self.selected(choice).map(|c| c.id.clone()) {
                self.progress.reset_campaign(&id);
                self.resume.remove(&id);
            }
            self.writable = true;
            self.queue_save();
        }
    }
}
impl Active {
    pub(crate) fn music(&self) -> Option<crate::content::StageMusic> {
        self.campaign.stages[self.index]
            .music
            .as_ref()
            .map(|music| match music {
                nfm_content::stage_metadata::Music::Bundled(n) => {
                    crate::content::StageMusic::Bundled(*n)
                }
                nfm_content::stage_metadata::Music::File(key) => crate::content::StageMusic::File(
                    bevy::asset::AssetPath::from(key.clone()).with_source("custom"),
                ),
            })
    }
    pub(crate) fn messages(&self) -> &nfm_content::campaign::Messages {
        &self.campaign.stages[self.index].messages
    }
}
impl Campaigns {
    pub fn active(
        &self,
        choice: Choice,
        selection: Selection,
        library: &super::library::Library,
    ) -> Option<Active> {
        if !choice.is_campaign() {
            return None;
        }
        Some(Active {
            campaign: self.selected(choice)?.clone().into(),
            index: self.stage_index(choice, selection, library)?,
            recorded: false,
        })
    }
}
#[cfg(test)]
pub(super) fn active(edition: Edition, stage: usize) -> Active {
    Active {
        campaign: edition.definition().clone().into(),
        index: edition.index(stage).unwrap(),
        recorded: false,
    }
}
pub(super) fn install(app: &mut App) {
    app.add_systems(Update, record.run_if(resource_exists::<Race>));
    storage::install(app);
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
        if campaigns
            .progress
            .win_campaign(&active.campaign, active.index)
        {
            campaigns.queue_save();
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
            mode: crate::race::Mode::offline(simulation),
            previous: snapshot.clone(),
            current: snapshot,
            definition: definition.into(),
            error: None,
            start: crate::race::StartSequence::Running,
        });
        world.run_system_once(record).unwrap();
        world.run_system_once(record).unwrap();
        assert!(world.resource::<Campaigns>().dirty);
        assert!(!path.exists(), "the win handler only queues the save");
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
        campaigns.begin(
            Choice::Freeplay,
            &mut selection,
            &super::super::library::Library::default(),
        );
        assert_eq!(selection.stage, 0);
        campaigns.progress.win(Edition::Nfm2, 0);
        campaigns.reset = Some(Choice::Nfm1);
        campaigns.reset_confirmed();
        assert!(campaigns.dirty);
        assert_eq!(campaigns.progress.completed(Edition::Nfm1), 0);
        assert_eq!(campaigns.progress.completed(Edition::Nfm2), 1);
    }
}

#[cfg(test)]
mod custom_progress_tests {
    use super::*;
    #[test]
    fn invalid_custom_progress_is_replaced_with_a_blank_save() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("progress.toml");
        std::fs::write(&path, "weekend=3\n").unwrap();
        let mut campaigns = Campaigns::at_path(path.clone());
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/content");
        campaigns.discover(&mut super::super::library::Library::new(Some(&root)));
        assert_eq!(campaigns.progress, Progress::default());
        assert_eq!(std::fs::read(path).unwrap(), b"");
    }
}
