//! Validated campaign data; asset keys are relative to the shared content root.
use crate::{RaceOptions, ai::TrackAi, stage_metadata::Music};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::Path};

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    id: String,
    name: String,
    starting_cars: Vec<String>,
    bots: u16,
    stages: Vec<String>,
    #[serde(default)]
    grid: Vec<nfm_sim::stage::GridPosition>,
}
#[derive(Clone, Debug)]
pub struct Campaign {
    pub id: String,
    pub name: String,
    pub starting_cars: Vec<String>,
    pub bots: u16,
    pub grid: Vec<nfm_sim::stage::GridPosition>,
    pub stages: Vec<Stage>,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Messages {
    pub intro: String,
    pub win: String,
    pub loss: String,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stage {
    pub track: String,
    /// Omitted music/AI use the selected track's existing sidecar.
    pub music: Option<Music>,
    pub boss: Option<String>,
    #[serde(default)]
    pub rivals: Vec<String>,
    #[serde(default)]
    pub unlock_cars: Vec<String>,
    /// Omitted means the player car pool available after this stage's victory.
    pub opponent_pool: Option<Vec<String>>,
    pub ai: Option<TrackAi>,
    /// Full composable profiles in roster order; overrides encounter roles.
    #[serde(default)]
    pub profiles: Vec<nfm_sim::ai::config::Profile>,
    #[serde(default)]
    pub messages: Messages,
}
impl Campaign {
    /// Read manifest and per-stage TOML, with errors identifying the source file.
    /// # Errors
    /// Rejects unsafe paths, unknown fields, empty pools and inconsistent rosters.
    pub fn read(
        key: &str,
        mut read: impl FnMut(&str) -> Result<String, String>,
    ) -> Result<Self, String> {
        if !crate::safe_asset_key(key) {
            return Err("campaign path must be relative".into());
        }
        let manifest: Manifest = toml::from_str(&read(key)?).map_err(|e| format!("{key}: {e}"))?;
        if !valid_id(&manifest.id) || manifest.name.trim().is_empty() || manifest.name.len() > 128 {
            return Err(format!("{key}: invalid campaign id or name"));
        }
        if manifest.stages.is_empty()
            || manifest.stages.len() > 1024
            || manifest.bots == 0
            || manifest.bots > 15
            || (!manifest.grid.is_empty() && manifest.grid.len() != usize::from(manifest.bots) + 1)
        {
            return Err(format!(
                "{key}: campaign needs 1..1024 stages, 1..15 bots and one grid position per car"
            ));
        }
        check_keys(&manifest.starting_cars, true)?;
        let parent = Path::new(key)
            .parent()
            .ok_or("campaign path needs a filename")?;
        let mut stages = Vec::new();
        let mut seen = BTreeSet::new();
        for file in &manifest.stages {
            if !crate::safe_asset_key(file) || !seen.insert(file) {
                return Err(format!("{key}: invalid or repeated stage file {file}"));
            }
            let path = parent.join(file).to_string_lossy().into_owned();
            let stage: Stage = toml::from_str(&read(&path)?).map_err(|e| format!("{path}: {e}"))?;
            stage
                .validate(manifest.bots)
                .map_err(|e| format!("{path}: {e}"))?;
            stages.push(stage);
        }
        let tracks: BTreeSet<_> = stages.iter().map(|s| s.track.as_str()).collect();
        if tracks.len() != stages.len() {
            return Err(format!(
                "{key}: each campaign stage must reference a distinct track key"
            ));
        }
        Ok(Self {
            id: manifest.id,
            name: manifest.name,
            starting_cars: manifest.starting_cars,
            bots: manifest.bots,
            grid: manifest.grid,
            stages,
        })
    }
    /// # Errors
    /// Reports file and schema errors. Asset paths remain relative to `root`.
    pub fn load(root: &Path, key: &str) -> Result<Self, String> {
        Self::read(key, |file| {
            std::fs::read_to_string(root.join(file)).map_err(|e| format!("{file}: {e}"))
        })
    }
    #[must_use]
    pub fn car_available(&self, key: &str, completed: usize) -> bool {
        self.starting_cars
            .iter()
            .chain(
                self.stages
                    .iter()
                    .take(completed)
                    .flat_map(|s| &s.unlock_cars),
            )
            .any(|k| k == key)
    }
    /// Stable seeded opponent selection, shared by campaigns and practice presets.
    /// # Errors
    /// Rejects invalid stage indices or unavailable referenced track metadata.
    pub fn race(
        &self,
        index: usize,
        player: &str,
        defaults: &RaceOptions,
    ) -> Result<RaceOptions, String> {
        self.race_with_ambush_targets(
            index,
            player,
            defaults,
            nfm_sim::ai::config::TargetGroup::Humans,
        )
    }

    /// Reuse the campaign encounter in Freeplay, with open ambush targeting.
    /// # Errors
    /// Rejects invalid stage indices or unavailable referenced track metadata.
    pub fn practice_race(
        &self,
        index: usize,
        player: &str,
        defaults: &RaceOptions,
    ) -> Result<RaceOptions, String> {
        self.race_with_ambush_targets(
            index,
            player,
            defaults,
            nfm_sim::ai::config::TargetGroup::Any,
        )
    }

    fn race_with_ambush_targets(
        &self,
        index: usize,
        player: &str,
        defaults: &RaceOptions,
        targets: nfm_sim::ai::config::TargetGroup,
    ) -> Result<RaceOptions, String> {
        let stage = self.stages.get(index).ok_or("invalid campaign stage")?;
        let mut options = defaults.clone();
        options.stage.clone_from(&stage.track);
        options.bots = self.bots;
        options.grid.clone_from(&self.grid);
        options.ambush_spots = stage.ai.as_ref().map(|ai| ai.ambush_spots.clone());
        options.ambush_traps = stage.ai.as_ref().map(|ai| ai.ambush_traps.clone());
        if let Some(Music::File(key)) = &stage.music {
            let root = options
                .directory
                .as_ref()
                .ok_or("file music needs a content root")?;
            crate::audio_metadata::read(&root.join(crate::audio_metadata::key(key)))
                .map_err(|e| format!("{key}: {e}"))?;
            crate::stage_metadata::check_audio_file(&root.join(key))
                .map_err(|e| format!("{key}: {e}"))?;
        }
        options.paint.clear();
        options.names.clear();
        options.ai.clear();
        let boss = stage.boss.as_deref().filter(|&key| key != player);
        let mut pool: Vec<_> = stage.opponent_pool.clone().unwrap_or_else(|| {
            self.starting_cars
                .iter()
                .chain(
                    self.stages
                        .iter()
                        .take(index + 1)
                        .flat_map(|s| &s.unlock_cars),
                )
                .cloned()
                .collect()
        });
        pool.sort();
        pool.dedup();
        pool.retain(|k| k != player && Some(k.as_str()) != boss);
        pool.sort_by_key(|key| {
            let mut bytes = options.seed.to_le_bytes().to_vec();
            bytes.extend(index.to_string().as_bytes());
            bytes.push(0);
            bytes.extend(key.as_bytes());
            *blake3::hash(&bytes).as_bytes()
        });
        let mut slots: Vec<_> = stage
            .rivals
            .iter()
            .filter(|k| k.as_str() != player && Some(k.as_str()) != boss)
            .cloned()
            .collect();
        let ordinary = usize::from(self.bots) - usize::from(boss.is_some());
        pool.retain(|k| !slots.contains(k));
        if slots.len() < ordinary && pool.is_empty() {
            return Err("opponent pool is empty after excluding player and reserved rivals".into());
        }
        slots.extend(pool.iter().cycle().take(ordinary - slots.len()).cloned());
        if let Some(boss) = boss {
            slots.push(boss.into());
        }
        options.cars = std::iter::once(player.to_owned()).chain(slots).collect();
        let catalog = options
            .directory
            .as_ref()
            .map_or_else(crate::Catalog::embedded, crate::Catalog::directory);
        options.ai = if stage.profiles.is_empty() {
            let encounter = match &stage.ai {
                Some(ai) => ai.clone(),
                None => {
                    catalog
                        .stage_metadata(&stage.track)
                        .map_err(|e| e.to_string())?
                        .ai
                }
            };
            let mut roles = encounter.role_mix(usize::from(self.bots));
            // The reserved boss retains its authored encounter role. Ordinary
            // randomized opponents use car preferences, just like Freeplay.
            let boss_role = boss.and_then(|_| roles.pop());
            let mut profiles = crate::ai_assignment::profiles(
                &catalog,
                &roles,
                encounter.ambusher_car.as_deref(),
                options
                    .cars
                    .iter()
                    .skip(1)
                    .take(roles.len())
                    .map(String::as_str),
                options.seed,
            )
            .map_err(|error| error.to_string())?;
            profiles.extend(boss_role.map(crate::ai::Role::profile));
            for goal in profiles.iter_mut().flat_map(|profile| &mut profile.goals) {
                if let nfm_sim::ai::config::Goal::Ambush(ambush) = goal {
                    ambush.attack.target_group = targets;
                }
            }
            profiles
        } else {
            stage.profiles.clone()
        };
        Ok(options)
    }
}
impl Stage {
    fn validate(&self, bots: u16) -> Result<(), String> {
        if !crate::safe_asset_key(&self.track) {
            return Err("invalid track key".into());
        }
        check_keys(&self.rivals, false)?;
        check_keys(&self.unlock_cars, false)?;
        if let Some(boss) = &self.boss {
            check_keys(std::slice::from_ref(boss), true)?;
        }
        if let Some(pool) = &self.opponent_pool {
            check_keys(pool, true)?;
        }
        if self.rivals.len() + usize::from(self.boss.is_some()) > usize::from(bots)
            || self.boss.as_ref().is_some_and(|k| self.rivals.contains(k))
        {
            return Err("reserved rivals and boss exceed roster or repeat a car".into());
        }
        if let Some(music) = &self.music {
            music.validate()?;
        }
        if self.ai.as_ref().is_some_and(|ai| !ai.valid()) {
            return Err("invalid encounter AI".into());
        }
        if !self.profiles.is_empty()
            && self.profiles.len() != 1
            && self.profiles.len() != usize::from(bots)
        {
            return Err("profiles needs one shared profile or one per bot".into());
        }
        for profile in &self.profiles {
            profile.validate().map_err(|e| e.to_string())?;
        }
        if [
            &self.messages.intro,
            &self.messages.win,
            &self.messages.loss,
        ]
        .iter()
        .any(|s| s.len() > 2048)
        {
            return Err("campaign messages must be at most 2048 bytes".into());
        }
        Ok(())
    }
}
pub(super) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}
fn check_keys(keys: &[String], required: bool) -> Result<(), String> {
    let unique: BTreeSet<_> = keys.iter().collect();
    if (required && keys.is_empty())
        || keys.len() > 128
        || unique.len() != keys.len()
        || keys.iter().any(|k| !crate::safe_asset_key(k))
    {
        return Err("car pools must contain unique relative asset keys".into());
    }
    Ok(())
}
