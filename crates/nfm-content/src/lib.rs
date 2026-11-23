//! Application-side content I/O. Simulations only receive validated immutable definitions.
use nfm_sim::{
    car::{BUILTIN_SPECS, CarDefinition},
    catalog::{CAR_NAMES, OBJECT_NAMES},
    definition::RaceDefinition,
    model::{Model, ModelError},
    race::Track,
    roster::PlayerCount,
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};
pub type Result<T> = std::result::Result<T, ContentError>;
#[derive(Debug, thiserror::Error)]
pub enum ContentError {
    #[error("could not read {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("unknown built-in content {0}")]
    UnknownEmbedded(String),
    #[error("invalid car metadata: {0}")]
    CarMetadata(String),
    #[error("invalid stage metadata: {0}")]
    StageMetadata(String),
    #[error(transparent)]
    Model(#[from] ModelError),
    #[error(transparent)]
    Players(#[from] nfm_sim::roster::InvalidPlayerCount),
    #[error("laps must be 1..15, got {0}")]
    InvalidLaps(u8),
    #[error("supply one car or one per player (got {actual} cars for {expected} players)")]
    CarCount { expected: usize, actual: usize },
    #[error("starting grid needs one position per car (got {actual} for {expected} cars)")]
    GridCount { expected: usize, actual: usize },
}
fn read_source(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).map_err(|source| ContentError::Read {
        path: path.to_owned(),
        source,
    })
}
/// Original content for application asset-source adapters; parsers remain renderer-independent.
pub fn bundled_sources() -> impl Iterator<Item = (&'static str, &'static str)> {
    embedded::CONTENT.iter().copied()
}
pub mod ai;
pub mod ai_assignment;
pub mod audio_metadata;
pub mod campaign;
pub mod car_metadata;
mod embedded;
pub mod manifest;
pub mod ratings;
pub mod stage_metadata;
pub mod user_data;
pub struct Catalog {
    directory: Option<PathBuf>,
    models: BTreeMap<String, Arc<Model>>,
}
impl Catalog {
    #[must_use]
    pub fn embedded() -> Self {
        Self {
            directory: None,
            models: BTreeMap::new(),
        }
    }
    #[must_use]
    pub fn directory(path: impl Into<PathBuf>) -> Self {
        Self {
            directory: Some(path.into()),
            models: BTreeMap::new(),
        }
    }
    fn source(&self, path: &str) -> Result<String> {
        if let Some(directory) = &self.directory {
            match read_source(&directory.join(path)) {
                Err(ContentError::Read { source, .. })
                    if source.kind() == std::io::ErrorKind::NotFound =>
                {
                    embedded::source(path)
                        .map(str::to_owned)
                        .ok_or_else(|| ContentError::UnknownEmbedded(path.into()))
                }
                result => result,
            }
        } else {
            embedded::source(path)
                .map(str::to_owned)
                .ok_or_else(|| ContentError::UnknownEmbedded(path.into()))
        }
    }
    /// Load a built-in car name, or a custom RAD path.
    /// # Errors
    /// Reports missing files and invalid model/handling data.
    pub fn car(&self, name: &str) -> Result<Arc<CarDefinition>> {
        if let Some(index) = CAR_NAMES.iter().position(|&value| value == name) {
            let source = self.source(&format!("models/{name}.rad"))?;
            Ok(Arc::new(CarDefinition::from_rad(
                &source,
                BUILTIN_SPECS[index],
            )?))
        } else {
            let path = self
                .directory
                .as_ref()
                .map_or_else(|| PathBuf::from(name), |root| root.join(name));
            Ok(Arc::new(CarDefinition::custom(&read_source(&path)?)?))
        }
    }
    /// Read an optional TOML sidecar beside a built-in or custom RAD.
    /// # Errors
    /// Reports malformed or unreadable metadata, including the selected car key.
    pub fn car_metadata(&self, name: &str) -> Result<car_metadata::CarMetadata> {
        let key = if CAR_NAMES.contains(&name) {
            format!("models/{name}.toml")
        } else {
            Path::new(name)
                .with_extension("toml")
                .to_string_lossy()
                .into_owned()
        };
        let source = if let Some(root) = &self.directory {
            car_metadata::read(&root.join(&key)).map_err(|source| ContentError::Read {
                path: root.join(&key),
                source,
            })?
        } else if CAR_NAMES.contains(&name) {
            None
        } else {
            car_metadata::read(Path::new(&key)).map_err(|source| ContentError::Read {
                path: key.clone().into(),
                source,
            })?
        };
        let source = source.as_deref().or_else(|| {
            CAR_NAMES
                .contains(&name)
                .then(|| embedded::source(&key))
                .flatten()
        });
        source.map_or_else(
            || Ok(car_metadata::CarMetadata::default()),
            |text| {
                car_metadata::CarMetadata::parse(text)
                    .map_err(|e| ContentError::CarMetadata(format!("{name}: {e}")))
            },
        )
    }
    /// Read only a stage's title; models, music and geometry are not loaded.
    /// # Errors
    /// Reports missing or unreadable stage source files.
    pub fn stage_title(&self, name: &str) -> Result<Option<String>> {
        if name == "practice" {
            return Ok(Some(Track::default().name));
        }
        Ok(nfm_sim::stage::title(&self.stage_source(name)?))
    }
    fn stage_source(&self, name: &str) -> Result<String> {
        if name.parse::<u8>().is_ok() {
            self.source(&format!("stages/{name}.txt"))
        } else {
            let path = self
                .directory
                .as_ref()
                .map_or_else(|| PathBuf::from(name), |root| root.join(name));
            read_source(&path)
        }
    }
    /// Load an original stage number or a stage text path.
    /// # Errors
    /// Reports invalid stage commands and referenced object models.
    pub fn stage(&mut self, name: &str) -> Result<Track> {
        if name == "practice" {
            return Ok(Track::default());
        }
        let source = self.stage_source(name)?;
        let metadata = self.stage_metadata(name)?;
        if let stage_metadata::Music::File(key) = metadata.music {
            let root = self.directory.clone().unwrap_or_else(|| {
                Path::new(name)
                    .parent()
                    .unwrap_or(Path::new("."))
                    .to_owned()
            });
            let sidecar = root.join(audio_metadata::key(&key));
            audio_metadata::read(&sidecar).map_err(|source| ContentError::Read {
                path: sidecar,
                source,
            })?;
            stage_metadata::read_audio(&root.join(&key)).map_err(|source| ContentError::Read {
                path: root.join(key),
                source,
            })?;
        }
        let mut track = Track::parse_stage(&source, |id| self.object(id))?;
        metadata.ai.apply_locations(&mut track);
        apply_stage_effects(&mut track, name);
        Ok(track)
    }
    /// Read only the sidecar; no geometry, model or soundtrack loading.
    /// # Errors
    /// Reports missing or invalid stage metadata.
    pub fn stage_metadata(&self, name: &str) -> Result<stage_metadata::StageMetadata> {
        if name == "practice" {
            return Ok(stage_metadata::StageMetadata {
                music: stage_metadata::Music::Bundled(1),
                ai: ai::TrackAi::default(),
            });
        }
        let source = if name.parse::<u8>().is_ok() {
            self.source(&format!("stages/{name}.toml"))?
        } else {
            let path = self
                .directory
                .as_ref()
                .map_or_else(|| PathBuf::from(name), |root| root.join(name));
            read_source(&path.with_extension("toml"))?
        };
        stage_metadata::StageMetadata::parse(&source).map_err(ContentError::StageMetadata)
    }
    fn object(&mut self, id: usize) -> std::result::Result<Arc<Model>, ModelError> {
        let name = *id
            .checked_sub(10)
            .and_then(|id| OBJECT_NAMES.get(id))
            .ok_or(ModelError {
                line: 0,
                message: "stage object ID outside 10..77",
            })?;
        if let Some(model) = self.models.get(name) {
            return Ok(model.clone());
        }
        let source = self
            .source(&format!("models/{name}.rad"))
            .map_err(|_| ModelError {
                line: 0,
                message: "stage object source unavailable",
            })?;
        let model = Arc::new(Model::parse_object(&source)?);
        self.models.insert(name.into(), model.clone());
        Ok(model)
    }
}

fn apply_stage_effects(track: &mut Track, stage: &str) {
    // Shared by catalog and Bevy asset assembly. GameSparker enables Medium.lightn
    // for original stage 26 independently of its text; custom stages can use lightning().
    // https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/GameSparker.java#L2704
    track.atmosphere.sky_flash |= stage.parse::<u8>() == Ok(26);
}
/// Selection before joining. One car name repeats across the roster; a list specifies every slot.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(default, deny_unknown_fields)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Independent synchronized physics options, not mutually exclusive states"
)]
pub struct RaceOptions {
    /// Optional roster-ordered starting positions; empty uses the stage grid.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub grid: Vec<nfm_sim::stage::GridPosition>,
    /// Original stage number, custom stage path, or practice.
    pub stage: String,
    /// One car for the entire roster, or one per player.
    pub cars: Vec<String>,
    /// Finalized display names; empty uses distinct human and bot defaults.
    pub names: Vec<String>,
    /// One paint scheme for the roster, or one per car; omitted channels keep authored colors.
    pub paint: Vec<nfm_sim::definition::CarPaint>,
    /// Deterministic race seed.
    pub seed: u64,
    /// Deterministic AI cars, appended after the human slots.
    pub bots: u16,
    /// Ordered goal/control profiles: one shared profile or one per bot.
    pub ai: Vec<nfm_sim::ai::config::Profile>,
    /// Replace track ambush locations with encounter-specific sites.
    pub ambush_spots: Option<Vec<[i32; 3]>>,
    /// Override checkpoint-triggered ambushes from the track sidecar.
    pub ambush_traps: Option<Vec<nfm_sim::race::AmbushTrap>>,
    /// Simulation frequency in Hz (20–240).
    pub tick_hz: u32,
    /// Shared slow-loop period; omitted targets approximately 20 Hz.
    pub ai_planning_interval_ticks: Option<u16>,
    /// Shared timestep adaptations; enabled by default, independently of Java bug fixes.
    pub experimental_scaling: bool,
    /// Bounded collision-trajectory history; enabled by default, independent of Java repairs.
    pub contact_history: bool,
    /// Whole roughness bursts at the authored cadence; enabled by default.
    pub scheduled_roughness: bool,
    /// Source behavior repairs, including candidates; see docs/physics-options.md.
    pub java_bug_fixes: bool,
    /// Override the stage lap count (1–15).
    pub laps: Option<u8>,
    /// Per-car repair allowance.
    #[serde(rename = "repairs")]
    pub repair_limit: RepairLimit,
    /// Load original content from this directory instead of embedded assets.
    #[serde(rename = "assets")]
    pub directory: Option<PathBuf>,
}
impl Default for RaceOptions {
    fn default() -> Self {
        Self {
            grid: Vec::new(),
            stage: "1".into(),
            cars: vec!["2000tornados".into()],
            names: Vec::new(),
            paint: Vec::new(),
            seed: 0,
            bots: 0,
            ai: Vec::new(),
            ambush_spots: None,
            ambush_traps: None,
            tick_hz: nfm_sim::race::TICK_HZ,
            ai_planning_interval_ticks: None,
            experimental_scaling: true,
            contact_history: true,
            scheduled_roughness: true,
            java_bug_fixes: true,
            laps: None,
            repair_limit: RepairLimit::Unlimited,
            directory: None,
        }
    }
}
impl RaceOptions {
    /// Finalize human choices in assigned slot order while preserving the host's bot setup.
    /// # Errors
    /// Rejects invalid choices, unsupported rosters or inconsistent host defaults.
    pub fn with_players(&self, players: &[nfm_sim::player::PlayerSelection]) -> Result<Self> {
        let total = PlayerCount::new(players.len() + usize::from(self.bots))?.get();
        if players.is_empty()
            || (self.cars.len() != 1 && self.cars.len() != total)
            || (self.paint.len() > 1 && self.paint.len() != total)
        {
            return Err(ContentError::Model(ModelError {
                line: 0,
                message: "invalid player selection roster",
            }));
        }
        let mut options = self.clone();
        options.cars = (0..total)
            .map(|slot| self.cars[if self.cars.len() == 1 { 0 } else { slot }].clone())
            .collect();
        options.paint = (0..total)
            .map(|slot| {
                self.paint
                    .get(if self.paint.len() == 1 { 0 } else { slot })
                    .copied()
                    .unwrap_or_default()
            })
            .collect();
        options.names = (0..total)
            .map(|slot| {
                self.names.get(slot).cloned().unwrap_or_else(|| {
                    if slot < players.len() {
                        format!("Player {}", slot + 1)
                    } else {
                        format!("Bot {}", slot - players.len() + 1)
                    }
                })
            })
            .collect();
        for (slot, player) in players.iter().enumerate() {
            player.validate()?;
            if let Some(name) = &player.nickname {
                options.names[slot].clone_from(name);
            }
            if let Some(car) = &player.car {
                options.cars[slot].clone_from(car);
            }
            if let Some(paint) = player.paint {
                options.paint[slot] = paint;
            }
        }
        Ok(options)
    }
    /// Human slots represented by this pre-join selection.
    /// # Errors
    /// Rejects car/paint lists that cannot contain the configured bots and a human.
    pub fn selection_humans(&self) -> Result<PlayerCount> {
        let slots = self.cars.len().max(self.paint.len());
        PlayerCount::new(if slots == 1 {
            1
        } else {
            slots.saturating_sub(usize::from(self.bots))
        })
        .map_err(Into::into)
    }
    /// Load once before joining; a single selected car expands to the negotiated roster.
    /// # Errors
    /// Reports invalid content, car selections, and race settings.
    pub fn selection(&self) -> Result<Arc<RaceDefinition>> {
        self.load(self.selection_humans()?)
    }
    /// Load and validate a full match, before clients begin ticking.
    /// # Errors
    /// Reports file/format errors, car count mismatches, and invalid race settings.
    pub fn load(&self, players: PlayerCount) -> Result<Arc<RaceDefinition>> {
        let mut catalog = self
            .directory
            .as_ref()
            .map_or_else(Catalog::embedded, Catalog::directory);
        let track = catalog.stage(&self.stage)?;
        let cars = self
            .cars
            .iter()
            .map(|name| catalog.car(name))
            .collect::<Result<Vec<_>>>()?;
        self.assemble(track, cars, players)
    }
    /// Assemble loaded content with the same rule validation for synchronous and asset-based callers.
    /// # Errors
    /// Rejects invalid laps, roster size, track data, or simulation frequency.
    pub fn assemble(
        &self,
        mut track: Track,
        cars: Vec<Arc<CarDefinition>>,
        players: PlayerCount,
    ) -> Result<Arc<RaceDefinition>> {
        apply_stage_effects(&mut track, &self.stage);
        if let Some(spots) = &self.ambush_spots {
            track.ambush_spots.clone_from(spots);
            track.ambush_traps.clear();
        }
        if let Some(traps) = &self.ambush_traps {
            track.ambush_traps.clone_from(traps);
        }
        if track.ambush_traps.len() + track.ambush_spots.len() > 64
            || track.ambush_traps.iter().any(|trap| !trap.valid())
        {
            return Err(ContentError::StageMetadata(
                "invalid ambush locations or checkpoint windows".into(),
            ));
        }
        let players = PlayerCount::new(players.get() + usize::from(self.bots))?;
        if !self.grid.is_empty() {
            if self.grid.len() != players.get() {
                return Err(ContentError::GridCount {
                    expected: players.get(),
                    actual: self.grid.len(),
                });
            }
            track.grid.clone_from(&self.grid);
        }
        if let Some(laps) = self.laps {
            if !(1..=15).contains(&laps) {
                return Err(ContentError::InvalidLaps(laps));
            }
            track.laps = laps;
        }
        track.repair_limit = self.repair_limit.count();
        if cars.len() != 1 && cars.len() != players.get() {
            return Err(ContentError::CarCount {
                expected: players.get(),
                actual: cars.len(),
            });
        }
        let definition = if cars.len() == 1 {
            RaceDefinition::new(track, vec![cars[0].clone(); players.get()], self.seed)?
        } else {
            RaceDefinition::new(track, cars, self.seed)?
        };
        Ok(Arc::new(
            definition
                .with_tick_hz(self.tick_hz)?
                .with_ai_planning_interval(self.ai_planning_interval_ticks)?
                .with_experimental_scaling(self.experimental_scaling)
                .with_contact_history(self.contact_history)
                .with_scheduled_roughness(self.scheduled_roughness)
                .with_java_bug_fixes(self.java_bug_fixes)
                .with_bots(usize::from(self.bots))?
                .with_ai_profiles(&self.ai)?
                .with_paint(&self.paint)?
                .with_names(&self.names)?,
        ))
    }
}

/// The repair allowance, with unlimited repairs represented explicitly.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RepairLimit {
    #[default]
    Unlimited,
    Limited(u8),
}
impl serde::Serialize for RepairLimit {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        match self {
            Self::Unlimited => serializer.serialize_str("unlimited"),
            Self::Limited(count) => serializer.serialize_u8(*count),
        }
    }
}
impl RepairLimit {
    #[must_use]
    pub fn count(self) -> Option<u8> {
        match self {
            Self::Unlimited => None,
            Self::Limited(count) => Some(count),
        }
    }
}
impl std::str::FromStr for RepairLimit {
    type Err = std::num::ParseIntError;
    fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
        if value == "unlimited" {
            Ok(Self::Unlimited)
        } else {
            value.parse().map(Self::Limited)
        }
    }
}
impl<'de> serde::Deserialize<'de> for RepairLimit {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "snake_case")]
        enum Keyword {
            Unlimited,
        }
        #[derive(serde::Deserialize)]
        #[serde(untagged)]
        enum Value {
            Count(u8),
            Keyword(Keyword),
        }
        Ok(match Value::deserialize(deserializer)? {
            Value::Count(count) => Self::Limited(count),
            Value::Keyword(Keyword::Unlimited) => Self::Unlimited,
        })
    }
}

pub(crate) fn safe_asset_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 512
        && !key.contains(['\\', ':', '\0'])
        && std::path::Path::new(key)
            .components()
            .all(|part| matches!(part, std::path::Component::Normal(_)))
}
