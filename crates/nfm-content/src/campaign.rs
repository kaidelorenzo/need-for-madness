//! Campaign data, progression and reproducible race presets.
mod bundled;
mod definition;
use crate::RaceOptions;
pub use definition::{Campaign, Messages, Stage};
use nfm_sim::catalog::CAR_NAMES;
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Edition {
    Nfm1,
    Nfm2,
}
impl Edition {
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Nfm1 => "nfm1",
            Self::Nfm2 => "nfm2",
        }
    }
    #[must_use]
    pub fn definition(self) -> &'static Campaign {
        &bundled::CAMPAIGNS[usize::from(self == Self::Nfm2)]
    }
    #[must_use]
    pub fn len(self) -> usize {
        self.definition().stages.len()
    }
    #[must_use]
    pub fn is_empty(self) -> bool {
        self.definition().stages.is_empty()
    }
    #[must_use]
    pub fn label(self) -> &'static str {
        &self.definition().name
    }
    #[must_use]
    pub fn stage(self, index: usize) -> Option<usize> {
        self.definition().stages.get(index)?.track.parse().ok()
    }
    #[must_use]
    pub fn index(self, stage: usize) -> Option<usize> {
        self.definition()
            .stages
            .iter()
            .position(|s| s.track == stage.to_string())
    }
    #[must_use]
    pub fn boss(self, index: usize) -> Option<usize> {
        let key = self.definition().stages.get(index)?.boss.as_deref()?;
        CAR_NAMES.iter().position(|&k| k == key)
    }
    #[must_use]
    pub fn car_available(self, car: usize, completed: usize) -> bool {
        CAR_NAMES
            .get(car)
            .is_some_and(|key| self.definition().car_available(key, completed))
    }
    /// # Errors
    /// Rejects invalid stages and unavailable referenced content.
    pub fn race(
        self,
        index: usize,
        player: &str,
        defaults: &RaceOptions,
    ) -> Result<RaceOptions, String> {
        self.definition().race(index, player, defaults)
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(transparent)]
pub struct Progress {
    completed: std::collections::BTreeMap<String, usize>,
}
impl Progress {
    pub(crate) fn parse(source: &str) -> Result<Self, toml::de::Error> {
        let progress: Self = toml::from_str(source)?;
        if progress
            .completed
            .iter()
            .any(|(id, count)| !definition::valid_id(id) || *count > 1024)
            || [Edition::Nfm1, Edition::Nfm2]
                .iter()
                .any(|e| progress.completed.get(e.id()).is_some_and(|n| *n > e.len()))
        {
            return Err(serde::de::Error::custom("invalid campaign progress"));
        }
        Ok(progress)
    }

    #[must_use]
    pub fn completed(&self, edition: Edition) -> usize {
        self.completed_campaign(edition.definition())
    }
    #[must_use]
    pub fn completed_campaign(&self, campaign: &Campaign) -> usize {
        self.completed
            .get(&campaign.id)
            .copied()
            .unwrap_or(0)
            .min(campaign.stages.len())
    }
    #[must_use]
    pub fn is_valid_for(&self, campaign: &Campaign) -> bool {
        self.completed
            .get(&campaign.id)
            .is_none_or(|count| *count <= campaign.stages.len())
    }
    pub fn win_campaign(&mut self, campaign: &Campaign, index: usize) -> bool {
        if index != self.completed_campaign(campaign) || index >= campaign.stages.len() {
            return false;
        }
        self.completed.insert(campaign.id.clone(), index + 1);
        true
    }
    pub fn reset_campaign(&mut self, id: &str) {
        self.completed.remove(id);
    }
    #[must_use]
    pub fn stage_available(&self, edition: Edition, index: usize) -> bool {
        index < edition.len() && index <= self.completed(edition)
    }
    pub fn reset(&mut self, edition: Edition) {
        self.reset_campaign(edition.id());
    }
    pub fn win(&mut self, edition: Edition, index: usize) -> bool {
        self.win_campaign(edition.definition(), index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[allow(clippy::float_cmp)] // Authored grid coordinates are exactly representable.
    fn nfm1_boss_uses_the_front_center_grid_in_campaign_and_freeplay_presets() {
        for index in 0..Edition::Nfm1.len() {
            let options = Edition::Nfm1
                .race(index, CAR_NAMES[0], &RaceOptions::default())
                .unwrap();
            let definition = options
                .load(nfm_sim::roster::PlayerCount::new(1).unwrap())
                .unwrap();
            let simulation = nfm_sim::race::Simulation::from_definition(&definition);
            let state = simulation.snapshot();
            assert_eq!((state.cars[4].body.x, state.cars[4].body.z), (0.0, 760.0));
            assert_eq!(
                definition.track().grid[0],
                nfm_sim::stage::GridPosition {
                    x: 0,
                    z: -760,
                    yaw: 0
                }
            );
            if let Some(boss) = Edition::Nfm1.boss(index) {
                assert_eq!(options.cars[4], CAR_NAMES[boss]);
            }
        }
    }
    #[test]
    fn campaigns_map_final_party_and_unlock_independently() {
        let mut progress = Progress::default();
        for edition in [Edition::Nfm1, Edition::Nfm2] {
            for index in 0..edition.len() {
                assert!(progress.stage_available(edition, index));
                assert!(!progress.win(edition, index + 1));
                assert!(progress.win(edition, index));
                assert!(!progress.win(edition, index));
            }
            assert_eq!(edition.stage(edition.len() - 1), Some(27));
            assert!(edition.car_available(15, progress.completed(edition)));
        }
        progress.reset(Edition::Nfm1);
        assert_eq!(progress.completed(Edition::Nfm1), 0);
        assert_eq!(progress.completed(Edition::Nfm2), 17);
    }
    #[test]
    fn every_preset_is_reproducible_valid_and_available_without_progress() {
        for edition in [Edition::Nfm1, Edition::Nfm2] {
            for index in 0..edition.len() {
                let preset = edition
                    .race(index, CAR_NAMES[0], &RaceOptions::default())
                    .unwrap();
                assert_eq!(
                    preset,
                    edition
                        .race(index, CAR_NAMES[0], &RaceOptions::default())
                        .unwrap()
                );
                assert_eq!(preset.cars.len(), 1 + usize::from(preset.bots));
                if let Some(boss) = edition.boss(index) {
                    assert_eq!(preset.cars.last().unwrap(), CAR_NAMES[boss]);
                }
                assert!(preset.ai.iter().all(|profile| profile.validate().is_ok()));
                assert!(
                    preset
                        .load(nfm_sim::roster::PlayerCount::new(1).unwrap())
                        .is_ok()
                );
            }
        }
    }
}
