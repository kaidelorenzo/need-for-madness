//! Stable menu entries for bundled content and a user-owned custom-content root.
use super::Selection;
use bevy::{asset::AssetPath, prelude::*};
use nfm_sim::{catalog::CAR_NAMES, legacy_physics::CarSpec, player::PlayerSelection};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};
#[derive(Clone)]
pub(super) struct Entry {
    pub key: String,
    pub label: String,
    pub spec: Option<CarSpec>,
    pub path: Option<AssetPath<'static>>,
}
#[derive(Resource, Clone)]
pub(super) struct Library {
    pub stages: Vec<Entry>,
    pub cars: Vec<Entry>,
    pub root: PathBuf,
    car_sources: BTreeMap<String, Arc<str>>,
    car_shared_keys: BTreeMap<String, String>,
}
impl Default for Library {
    fn default() -> Self {
        Self::new(None)
    }
}
impl Library {
    pub fn new(root: Option<&Path>) -> Self {
        let catalog = root.map_or_else(
            nfm_content::Catalog::embedded,
            nfm_content::Catalog::directory,
        );
        let mut result = Self::from_catalog(root, &catalog);
        result.discover_custom();
        result
    }
    /// An immediately available built-in index; no user files are accessed.
    pub(super) fn initial(root: Option<&Path>) -> Self {
        Self::from_catalog(root, &nfm_content::Catalog::embedded())
    }
    /// Complete the in-memory index on a worker, reading user-owned content.
    pub(super) fn finish_index(&mut self, explicit_root: bool) {
        if explicit_root {
            let catalog = nfm_content::Catalog::directory(&self.root);
            for entry in self.stages.iter_mut().take(32) {
                entry.label = catalog
                    .stage_title(&entry.key)
                    .ok()
                    .flatten()
                    .unwrap_or_else(|| format!("Track {}", entry.key));
            }
        }
        self.discover_custom();
    }
    fn from_catalog(root: Option<&Path>, catalog: &nfm_content::Catalog) -> Self {
        let root = root.map_or_else(
            || {
                nfm_content::user_data::data_dir()
                    .unwrap_or_else(|_| std::env::temp_dir().join("need-for-madness"))
                    .join("content")
            },
            Path::to_owned,
        );
        Self {
            stages: (1..=32)
                .map(|stage| Entry {
                    key: stage.to_string(),
                    label: catalog
                        .stage_title(&stage.to_string())
                        .ok()
                        .flatten()
                        .unwrap_or_else(|| format!("Track {stage}")),
                    spec: None,
                    path: None,
                })
                .collect(),
            cars: CAR_NAMES
                .iter()
                .enumerate()
                .map(|(slot, &key)| Entry {
                    key: key.into(),
                    label: crate::content::CAR_LABELS[slot].into(),
                    spec: Some(nfm_sim::car::BUILTIN_SPECS[slot]),
                    path: None,
                })
                .collect(),
            root,
            car_sources: BTreeMap::new(),
            car_shared_keys: BTreeMap::new(),
        }
    }
    fn discover_custom(&mut self) {
        for (folder, extension) in [("tracks", "txt"), ("cars", "rad")] {
            let Ok(files) = std::fs::read_dir(self.root.join(folder)) else {
                continue;
            };
            let mut paths: Vec<_> = files
                .filter_map(Result::ok)
                .filter(|file| file.file_type().is_ok_and(|kind| kind.is_file()))
                .map(|file| file.path())
                .filter(|path| path.extension().is_some_and(|ext| ext == extension))
                .collect();
            paths.sort();
            for path in paths.into_iter().take(128) {
                let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                    continue;
                };
                let key = format!("{folder}/{name}");
                let mut label = path.file_stem().unwrap().to_string_lossy().into_owned();
                let spec = if extension == "rad" {
                    match std::fs::read_to_string(&path)
                        .map_err(|e| e.to_string())
                        .and_then(|text| {
                            let car = nfm_sim::car::CarDefinition::custom(&text)
                                .map_err(|e| e.to_string())?;
                            Ok((text, car))
                        }) {
                        Ok((source, car)) => {
                            if let Ok(shared) = nfm_net::lobby::shared_car_key(&source) {
                                self.car_shared_keys.insert(key.clone(), shared);
                            }
                            self.car_sources.insert(key.clone(), Arc::from(source));
                            Some(car.spec())
                        }
                        Err(error) => {
                            warn!(%error, file=%path.display(), "custom car skipped");
                            continue;
                        }
                    }
                } else {
                    if let Err(error) = std::fs::read_to_string(path.with_extension("toml"))
                        .map_err(|error| error.to_string())
                        .and_then(|text| nfm_content::stage_metadata::StageMetadata::parse(&text))
                        .and_then(|metadata| {
                            if let nfm_content::stage_metadata::Music::File(key) = metadata.music {
                                nfm_content::stage_metadata::check_audio_file(&self.root.join(key))
                                    .map_err(|error| error.to_string())?;
                            }
                            Ok(())
                        })
                    {
                        warn!(%error, file=%path.display(), "custom track skipped: music metadata required");
                        continue;
                    }
                    if let Ok(source) = std::fs::read_to_string(&path)
                        && let Some(title) = nfm_sim::stage::title(&source)
                    {
                        label = title;
                    }
                    None
                };
                let entry = Entry {
                    key,
                    label,
                    spec,
                    path: None,
                };
                if extension == "rad" {
                    self.cars.push(entry);
                } else {
                    self.stages.push(entry);
                }
            }
        }
    }
    /// Index campaign-referenced assets without loading their scene geometry.
    pub fn include_campaign(
        &mut self,
        campaign: &nfm_content::campaign::Campaign,
    ) -> Result<(), String> {
        let catalog = nfm_content::Catalog::directory(&self.root);
        let mut stages = Vec::new();
        let mut cars = Vec::new();
        let mut sources = Vec::new();
        for stage in &campaign.stages {
            if let Some(nfm_content::stage_metadata::Music::File(key)) = &stage.music {
                nfm_content::stage_metadata::check_audio_file(&self.root.join(key))
                    .map_err(|e| format!("{key}: {e}"))?;
            }
            if !self
                .stages
                .iter()
                .chain(&stages)
                .any(|e| e.key == stage.track)
            {
                catalog
                    .stage_metadata(&stage.track)
                    .map_err(|e| e.to_string())?;
                let label = catalog
                    .stage_title(&stage.track)
                    .map_err(|e| e.to_string())?
                    .unwrap_or_else(|| stage.track.clone());
                stages.push(Entry {
                    key: stage.track.clone(),
                    label,
                    spec: None,
                    path: None,
                });
            }
        }
        let keys = campaign
            .starting_cars
            .iter()
            .chain(campaign.stages.iter().flat_map(|s| {
                s.unlock_cars
                    .iter()
                    .chain(&s.rivals)
                    .chain(s.boss.iter())
                    .chain(s.opponent_pool.iter().flatten())
            }));
        for key in keys {
            if !self.cars.iter().chain(&cars).any(|e| &e.key == key) {
                let car = catalog.car(key).map_err(|e| e.to_string())?;
                if !CAR_NAMES.contains(&key.as_str()) {
                    let source =
                        std::fs::read_to_string(self.root.join(key)).map_err(|e| e.to_string())?;
                    sources.push((key.clone(), source));
                }
                cars.push(Entry {
                    key: key.clone(),
                    label: crate::content::car_label(key).into(),
                    spec: Some(car.spec()),
                    path: None,
                });
            }
        }
        self.stages.extend(stages);
        self.cars.extend(cars);
        for (key, source) in sources {
            if let Ok(shared) = nfm_net::lobby::shared_car_key(&source) {
                self.car_shared_keys.insert(key.clone(), shared);
            }
            self.car_sources.insert(key, Arc::from(source));
        }
        Ok(())
    }
    pub fn stage_label(&self, index: usize) -> &str {
        self.stages
            .get(index)
            .map_or("Unknown track", |entry| entry.label.as_str())
    }
    pub fn car_label(&self, index: usize) -> &str {
        self.cars
            .get(index)
            .map_or("Unknown car", |entry| entry.label.as_str())
    }
    pub fn local_car_index(&self, key: &str) -> Option<usize> {
        self.cars
            .iter()
            .position(|entry| entry.key == key)
            .or_else(|| {
                // Multiplayer uses a content-addressed key; restore the owner's
                // original menu entry when returning to their local library.
                self.cars
                    .iter()
                    .enumerate()
                    .skip(16)
                    .find_map(|(slot, entry)| {
                        (self.car_shared_keys.get(&entry.key)?.as_str() == key).then_some(slot)
                    })
            })
    }
    pub fn stage_path(&self, index: usize) -> AssetPath<'static> {
        if let Some(path) = &self.stages[index].path {
            return path.clone();
        }
        let key = &self.stages[index].key;
        if index < 32 {
            format!("nfm://stages/{key}.txt").into()
        } else {
            AssetPath::from_path_buf(PathBuf::from(key)).with_source("custom")
        }
    }
    pub fn car_path(&self, index: usize) -> AssetPath<'static> {
        if let Some(path) = &self.cars[index].path {
            return path.clone();
        }
        let key = &self.cars[index].key;
        if index < 16 {
            format!("nfm://models/{key}.rad").into()
        } else {
            AssetPath::from_path_buf(PathBuf::from(key)).with_source("custom")
        }
    }
    pub fn player(&self, selection: Selection, defaults: &PlayerSelection) -> PlayerSelection {
        PlayerSelection {
            car: Some(self.cars[selection.car].key.clone()),
            paint: selection.paint,
            ..defaults.clone()
        }
    }
    pub fn network_player(
        &self,
        selection: Selection,
        defaults: &PlayerSelection,
    ) -> Result<(PlayerSelection, Option<String>), Box<dyn std::error::Error>> {
        let mut player = self.player(selection, defaults);
        let source = if selection.car >= 16 {
            let key = &self.cars[selection.car].key;
            let source = self
                .car_sources
                .get(key)
                .ok_or("custom car content is not loaded")?;
            player.car = Some(
                self.car_shared_keys
                    .get(key)
                    .ok_or("custom car exceeds the multiplayer content limit")?
                    .clone(),
            );
            Some(source.to_string())
        } else {
            None
        };
        Ok((player, source))
    }
    /// Return to the user's own catalog when leaving a room. Downloaded assets
    /// remain cached on disk, but do not become local browsing choices.
    pub fn discard_received(&mut self, selection: &mut Selection, local: &Self) {
        let stage = self
            .stages
            .get(selection.stage)
            .map(|entry| entry.key.clone());
        let car = self.cars.get(selection.car).map(|entry| entry.key.clone());
        selection.stage = local
            .stages
            .iter()
            .position(|entry| Some(&entry.key) == stage.as_ref())
            .unwrap_or(0);
        selection.car = local
            .cars
            .iter()
            .position(|entry| Some(&entry.key) == car.as_ref())
            .unwrap_or(0);
        self.clone_from(local);
    }
    pub fn install_received(
        &mut self,
        options: &nfm_content::RaceOptions,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let paths = crate::content::SelectionPaths::from_manifest(options);
        let catalog = options.directory.as_ref().map_or_else(
            nfm_content::Catalog::embedded,
            nfm_content::Catalog::directory,
        );
        let title = catalog
            .stage_title(&options.stage)?
            .unwrap_or_else(|| "Shared track".into());
        if options.stage.parse::<u8>().is_err() && options.stage != "practice" {
            let path = paths.stage.clone();
            if let Some(entry) = self
                .stages
                .iter_mut()
                .find(|entry| entry.key == options.stage)
            {
                entry.path = path;
                entry.label = title;
            } else {
                self.stages.push(Entry {
                    key: options.stage.clone(),
                    label: title,
                    spec: None,
                    path,
                });
            }
        }
        for (slot, key) in options.cars.iter().enumerate() {
            if !CAR_NAMES.contains(&key.as_str())
                && !self.cars.iter().any(|entry| &entry.key == key)
            {
                let spec = catalog.car(key)?.spec();
                let root = options
                    .directory
                    .as_ref()
                    .ok_or("missing shared content directory")?;
                let source = std::fs::read_to_string(root.join(key))?;
                self.cars.push(Entry {
                    key: key.clone(),
                    label: "Shared car".into(),
                    spec: Some(spec),
                    path: paths.cars.get(slot).cloned(),
                });
                if let Ok(shared) = nfm_net::lobby::shared_car_key(&source) {
                    self.car_shared_keys.insert(key.clone(), shared);
                }
                self.car_sources.insert(key.clone(), Arc::from(source));
            }
        }
        Ok(())
    }
    pub fn options(
        &self,
        selection: Selection,
        defaults: &nfm_content::RaceOptions,
    ) -> nfm_content::Result<nfm_content::RaceOptions> {
        let mut options = Selection {
            car: selection.car.min(15),
            stage: 0,
            ..selection
        }
        .options(defaults);
        options.stage.clone_from(&self.stages[selection.stage].key);
        options.cars[0].clone_from(&self.cars[selection.car].key);
        if selection.car >= 16 || selection.stage >= 32 {
            options.directory = Some(self.root.clone());
        }
        super::opponents::finalize(&mut options)?;
        Ok(options)
    }
}
