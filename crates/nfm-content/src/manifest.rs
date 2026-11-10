//! Portable host-published settings, including finalized player choices. Bounded text asset bundles use portable keys and verified content hashes.
use crate::{RaceOptions, safe_asset_key as safe_key};
use base64::Engine as _;
use nfm_sim::{catalog::CAR_NAMES, roster::PlayerCount};
use std::path::{Component, Path, PathBuf};

pub const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid server race settings: {0}")]
    Invalid(&'static str),
    #[error("invalid car metadata: {0}")]
    CarMetadata(String),
    #[error("invalid stage metadata: {0}")]
    StageMetadata(String),
    #[error("content I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("could not encode race settings: {0}")]
    Encode(#[from] toml::ser::Error),
    #[error("could not decode race settings: {0}")]
    Decode(#[from] toml::de::Error),
}

/// Uses the same typed settings as TOML config, with portable asset keys only.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Manifest {
    race: RaceOptions,
    sources: std::collections::BTreeMap<String, Source>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    audio: std::collections::BTreeMap<String, AudioSource>,
}
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    text: String,
    hash: String,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct AudioSource {
    base64: String,
    hash: String,
}
impl AudioSource {
    fn bytes(&self, key: &str) -> Result<Vec<u8>, Error> {
        if self.base64.len() > crate::stage_metadata::MAX_AUDIO_BYTES.div_ceil(3) * 4 {
            return Err(Error::Invalid("music exceeds 16 MiB"));
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&self.base64)
            .map_err(|_| Error::Invalid("invalid music encoding"))?;
        crate::stage_metadata::validate_audio(key, &bytes).map_err(Error::StageMetadata)?;
        if blake3::hash(&bytes).to_hex().as_str() != self.hash {
            return Err(Error::Invalid("music content hash mismatch"));
        }
        Ok(bytes)
    }
}

// Keep deserialization private: public constructors validate before a manifest
// can reach filesystem materialization.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Package {
    race: RaceOptions,
    sources: std::collections::BTreeMap<String, Source>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    audio: std::collections::BTreeMap<String, AudioSource>,
}

impl Manifest {
    /// Encode a selection whose local asset root is owned separately by the application.
    /// # Errors
    /// Rejects invalid settings or nonportable asset paths.
    fn from_selection(
        options: &RaceOptions,
        humans: PlayerCount,
        assets: Option<&Path>,
    ) -> Result<Self, Error> {
        let mut portable = options.clone();
        if portable.stage != "practice" && portable.stage.parse::<u8>().is_err() {
            portable.stage = portable_key(&portable.stage, assets)?;
        }
        for car in &mut portable.cars {
            if !CAR_NAMES.contains(&car.as_str()) {
                *car = portable_key(car, assets)?;
            }
        }
        portable.directory = None;
        let manifest = Self {
            race: portable,
            sources: std::collections::BTreeMap::default(),
            audio: std::collections::BTreeMap::default(),
        };
        manifest.validate(humans)?;
        Ok(manifest)
    }
    /// # Errors
    /// Rejects settings larger than the bounded transfer budget or invalid TOML values.
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        let bytes = toml::to_string(self)?.into_bytes();
        if bytes.len() > MAX_BYTES {
            return Err(Error::Invalid("manifest exceeds 32 MiB"));
        }
        Ok(bytes)
    }
    /// # Errors
    /// Rejects malformed, oversized or invalid server settings before loading assets.
    pub fn decode(bytes: &[u8], humans: PlayerCount) -> Result<Self, Error> {
        if bytes.len() > MAX_BYTES {
            return Err(Error::Invalid("manifest exceeds 32 MiB"));
        }
        let text =
            std::str::from_utf8(bytes).map_err(|_| Error::Invalid("manifest must be UTF-8"))?;
        let package: Package = toml::from_str(text)?;
        let manifest = Self {
            race: package.race,
            sources: package.sources,
            audio: package.audio,
        };
        manifest.validate(humans)?;
        if manifest.custom() && manifest.sources.is_empty() {
            return Err(Error::Invalid("custom content must be bundled"));
        }
        Ok(manifest)
    }
    /// Resolve bundled selections in the application-owned content cache.
    /// # Errors
    /// Reports cache I/O failures. Custom content is always supplied by the host.
    pub fn local_options(&self) -> Result<RaceOptions, Error> {
        if !self.sources.is_empty() {
            return self.materialize_in(&crate::user_data::cache_dir()?);
        }
        Ok(self.race.clone())
    }
    fn custom(&self) -> bool {
        (self.race.stage != "practice" && self.race.stage.parse::<u8>().is_err())
            || self
                .race
                .cars
                .iter()
                .any(|car| !CAR_NAMES.contains(&car.as_str()))
    }
    /// Materialize a received package in an application-owned cache root.
    /// # Errors
    /// Reports atomic filesystem failures; no host path is used.
    pub fn materialize_in(&self, cache: &Path) -> Result<RaceOptions, Error> {
        let mut digest = blake3::Hasher::new();
        for (key, source) in &self.sources {
            digest.update(key.as_bytes());
            digest.update(&[0]);
            digest.update(source.hash.as_bytes());
        }
        for (key, source) in &self.audio {
            digest.update(key.as_bytes());
            digest.update(&[0]);
            digest.update(source.hash.as_bytes());
        }
        let root = cache.join(digest.finalize().to_hex().as_str());
        for (key, source) in &self.sources {
            let path = root.join(key);
            if std::fs::read(&path)
                .is_ok_and(|bytes| blake3::hash(&bytes).to_hex().as_str() == source.hash)
            {
                continue;
            }
            crate::user_data::atomic_write(&path, source.text.as_bytes())?;
        }
        for (key, source) in &self.audio {
            let path = root.join(key);
            if crate::stage_metadata::read_audio(&path)
                .is_ok_and(|bytes| blake3::hash(&bytes).to_hex().as_str() == source.hash)
            {
                continue;
            }
            crate::user_data::atomic_write(&path, &source.bytes(key)?)?;
        }
        let hashes: std::collections::BTreeMap<_, _> = self
            .sources
            .iter()
            .map(|(key, source)| (key.as_str(), source.hash.as_str()))
            .chain(
                self.audio
                    .iter()
                    .map(|(key, source)| (key.as_str(), source.hash.as_str())),
            )
            .collect();
        let index = toml::to_string(&hashes)?;
        let path = root.join("hashes.toml");
        if !std::fs::read_to_string(&path).is_ok_and(|text| text == index) {
            crate::user_data::atomic_write(&path, index.as_bytes())?;
        }
        let mut options = self.race.clone();
        options.directory = Some(root);
        Ok(options)
    }
    /// Package the selected content so receivers need no preinstalled asset root.
    /// # Errors
    /// Reports invalid settings, unreadable custom files or bundles over the transfer limit.
    pub fn pack(
        options: &RaceOptions,
        humans: PlayerCount,
        assets: Option<&Path>,
    ) -> Result<Self, Error> {
        Self::pack_with_cars(
            options,
            humans,
            assets,
            &std::collections::BTreeMap::default(),
        )
    }
    /// Include guest-uploaded models under their agreed portable keys.
    /// # Errors
    /// Reports invalid or oversized settings/assets and filesystem failures.
    pub fn pack_with_cars(
        options: &RaceOptions,
        humans: PlayerCount,
        assets: Option<&Path>,
        cars: &std::collections::BTreeMap<String, String>,
    ) -> Result<Self, Error> {
        let mut manifest = Self::from_selection(options, humans, assets)?;
        if assets.is_none() && !manifest.custom() {
            return Ok(manifest);
        }
        // Include the model library: custom stages may reference any original
        // object, and directory overrides must agree with the host's physics.
        for (key, embedded) in crate::bundled_sources() {
            let text = match assets.map(|root| std::fs::read_to_string(root.join(key))) {
                Some(Ok(text)) => text,
                Some(Err(error)) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(error.into());
                }
                _ => embedded.to_owned(),
            };
            manifest.insert_source(key, text);
        }
        if options.stage != "practice" && options.stage.parse::<u8>().is_err() {
            let path = assets.map_or_else(
                || PathBuf::from(&options.stage),
                |root| root.join(&options.stage),
            );
            let key = manifest.race.stage.clone();
            let metadata = std::fs::read_to_string(path.with_extension("toml"))?;
            crate::stage_metadata::StageMetadata::parse(&metadata).map_err(Error::StageMetadata)?;
            let metadata_key = Path::new(&key)
                .with_extension("toml")
                .to_string_lossy()
                .into_owned();
            manifest.insert_source(&metadata_key, metadata);
            manifest.insert_source(&key, std::fs::read_to_string(path)?);
        }
        for (name, key) in options.cars.iter().zip(manifest.race.cars.clone()) {
            if !CAR_NAMES.contains(&name.as_str()) {
                let path = assets.map_or_else(|| PathBuf::from(name), |root| root.join(name));
                if let Some(text) = crate::car_metadata::read(&path.with_extension("toml"))? {
                    let metadata_key = Path::new(&key)
                        .with_extension("toml")
                        .to_string_lossy()
                        .into_owned();
                    manifest.insert_source(&metadata_key, text);
                }
                manifest.insert_source(
                    &key,
                    match cars.get(&key) {
                        Some(source) => source.clone(),
                        None => std::fs::read_to_string(path)?,
                    },
                );
            }
        }
        if options.stage != "practice" {
            let metadata_key = manifest.stage_metadata_key();
            let source = manifest
                .sources
                .get(&metadata_key)
                .ok_or(Error::Invalid("missing track metadata"))?;
            let metadata = crate::stage_metadata::StageMetadata::parse(&source.text)
                .map_err(Error::StageMetadata)?;
            if let crate::stage_metadata::Music::File(key) = metadata.music {
                let root = assets.map_or_else(
                    || {
                        Path::new(&options.stage)
                            .parent()
                            .unwrap_or(Path::new("."))
                            .to_owned()
                    },
                    Path::to_owned,
                );
                let bytes = crate::stage_metadata::read_audio(&root.join(&key))?;
                let metadata_key = crate::audio_metadata::key(&key);
                if let Some(text) = crate::audio_metadata::read(&root.join(&metadata_key))? {
                    let hash = blake3::hash(text.as_bytes()).to_hex().to_string();
                    manifest.sources.insert(metadata_key, Source { text, hash });
                }
                manifest.audio.insert(
                    key,
                    AudioSource {
                        base64: base64::engine::general_purpose::STANDARD.encode(&bytes),
                        hash: blake3::hash(&bytes).to_hex().to_string(),
                    },
                );
            }
        }
        manifest.validate(humans)?;
        manifest.encode()?;
        Ok(manifest)
    }
    fn stage_metadata_key(&self) -> String {
        if self.race.stage.parse::<u8>().is_ok() {
            format!("stages/{}.toml", self.race.stage)
        } else {
            Path::new(&self.race.stage)
                .with_extension("toml")
                .to_string_lossy()
                .into_owned()
        }
    }
    fn insert_source(&mut self, key: &str, text: String) {
        let hash = blake3::hash(text.as_bytes()).to_hex().to_string();
        self.sources.insert(key.to_owned(), Source { text, hash });
    }
    fn validate_text_sources(&self) -> Result<(), Error> {
        if self.sources.len() > 256
            || self.sources.iter().any(|(key, source)| {
                !safe_key(key)
                    || !matches!(
                        Path::new(key)
                            .extension()
                            .and_then(|extension| extension.to_str()),
                        Some("rad" | "txt" | "toml")
                    )
                    || source.text.len() > MAX_TEXT_BYTES
                    || blake3::hash(source.text.as_bytes()).to_hex().as_str() != source.hash
            })
        {
            return Err(Error::Invalid(
                "invalid content bundle key, type, size or hash",
            ));
        }
        for (key, source) in &self.sources {
            if Path::new(key)
                .extension()
                .is_some_and(|extension| extension == "toml")
            {
                let rad = Path::new(key)
                    .with_extension("rad")
                    .to_string_lossy()
                    .into_owned();
                if self.sources.contains_key(&rad) {
                    crate::car_metadata::CarMetadata::parse(&source.text)
                        .map_err(Error::CarMetadata)?;
                } else if self
                    .audio
                    .keys()
                    .any(|audio| crate::audio_metadata::key(audio) == *key)
                {
                    crate::audio_metadata::AudioMetadata::parse(&source.text)
                        .map_err(Error::StageMetadata)?;
                } else {
                    crate::stage_metadata::StageMetadata::parse(&source.text)
                        .map_err(Error::StageMetadata)?;
                }
            }
        }
        Ok(())
    }
    fn validate(&self, humans: PlayerCount) -> Result<(), Error> {
        self.validate_text_sources()?;
        if self.sources.is_empty() && !self.audio.is_empty() {
            return Err(Error::Invalid("music needs a track metadata bundle"));
        }
        let options = &self.race;
        if !self.sources.is_empty() && options.stage != "practice" {
            let key = self.stage_metadata_key();
            let source = self.sources.get(&key).ok_or(Error::Invalid(
                "track is missing its music metadata sidecar",
            ))?;
            let metadata = crate::stage_metadata::StageMetadata::parse(&source.text)
                .map_err(Error::StageMetadata)?;
            match metadata.music {
                crate::stage_metadata::Music::File(key) if !self.audio.contains_key(&key) => {
                    return Err(Error::Invalid(
                        "track music file is missing from the bundle",
                    ));
                }
                crate::stage_metadata::Music::Bundled(_) if !self.audio.is_empty() => {
                    return Err(Error::Invalid("unreferenced music in bundle"));
                }
                _ => {}
            }
        }
        if self.audio.len() > 1 || (options.stage == "practice" && !self.audio.is_empty()) {
            return Err(Error::Invalid(
                "only the selected track's music may be bundled",
            ));
        }
        for (key, source) in &self.audio {
            if !safe_key(key) || self.sources.contains_key(key) {
                return Err(Error::Invalid("invalid music key"));
            }
            source.bytes(key)?;
        }
        let total = humans.get() + usize::from(options.bots);
        if total > 256
            || (!options.grid.is_empty() && options.grid.len() != total)
            || options.directory.is_some()
            || options
                .ai_planning_interval_ticks
                .is_some_and(|n| !(1..=240).contains(&n))
            || !(20..=240).contains(&options.tick_hz)
            || options.laps.is_some_and(|laps| !(1..=15).contains(&laps))
        {
            return Err(Error::Invalid(
                "invalid roster, grid, rate, laps or asset root",
            ));
        }
        if options.stage != "practice"
            && (if options.stage.bytes().all(|c| c.is_ascii_digit()) {
                !options
                    .stage
                    .parse::<u8>()
                    .is_ok_and(|stage| (1..=32).contains(&stage))
            } else {
                !safe_key(&options.stage)
            })
        {
            return Err(Error::Invalid("invalid stage key"));
        }
        if (!options.names.is_empty() && options.names.len() != total)
            || options
                .names
                .iter()
                .any(|name| !nfm_sim::player::valid_nickname(name))
            || (options.cars.len() != 1 && options.cars.len() != total)
            || options.cars.iter().any(|name| !safe_key(name))
            || (!options.paint.is_empty()
                && options.paint.len() != 1
                && options.paint.len() != total)
            || (options.ai.len() > 1 && options.ai.len() != usize::from(options.bots))
            || (!options.ai.is_empty() && options.bots == 0)
            || options.ai.iter().any(|profile| profile.validate().is_err())
        {
            return Err(Error::Invalid("invalid names, cars, paint or AI profiles"));
        }
        Ok(())
    }
}

fn portable_key(name: &str, root: Option<&Path>) -> Result<String, Error> {
    let path = Path::new(name);
    let path = if path.is_absolute() {
        root.and_then(|root| path.strip_prefix(root).ok())
            .or_else(|| path.file_name().map(Path::new))
    } else {
        Some(path)
    }
    .ok_or(Error::Invalid("asset key must be portable UTF-8"))?;
    let parts = path
        .components()
        .map(|part| {
            if let Component::Normal(name) = part {
                name.to_str()
            } else {
                None
            }
            .ok_or(Error::Invalid(
                "asset keys cannot contain absolute paths or traversal",
            ))
        })
        .collect::<Result<Vec<_>, _>>()?;
    // Normalize Windows separators at the host boundary, never in received keys.
    let key = parts.join("/");
    if !safe_key(&key) {
        return Err(Error::Invalid("asset keys must be portable UTF-8 paths"));
    }
    Ok(key)
}
