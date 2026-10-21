//! Portable host-published settings, including finalized player choices. Bounded text asset bundles use portable keys and verified content hashes.
use crate::RaceOptions;
use nfm_sim::{catalog::CAR_NAMES, roster::PlayerCount};
use std::path::{Component, Path, PathBuf};

pub const MAX_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid server race settings: {0}")]
    Invalid(&'static str),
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
}
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    text: String,
    hash: String,
}

// Keep deserialization private: public constructors validate before a manifest
// can reach filesystem materialization.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Package {
    race: RaceOptions,
    sources: std::collections::BTreeMap<String, Source>,
}

impl Manifest {
    /// # Errors
    /// Rejects nonportable selections and invalid settings for the human roster.
    pub fn from_options(options: &RaceOptions, humans: PlayerCount) -> Result<Self, Error> {
        Self::from_selection(options, humans, options.directory.as_deref())
    }
    /// Encode a selection whose local asset root is owned separately by the application.
    /// # Errors
    /// Rejects invalid settings or nonportable asset paths.
    pub fn from_selection(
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
        };
        manifest.validate(humans)?;
        Ok(manifest)
    }
    /// # Errors
    /// Rejects settings larger than the bounded transfer budget or invalid TOML values.
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        let bytes = if self.sources.is_empty() {
            toml::to_string(&self.race)?
        } else {
            toml::to_string(self)?
        }
        .into_bytes();
        if bytes.len() > MAX_BYTES {
            return Err(Error::Invalid("manifest exceeds 2 MiB"));
        }
        Ok(bytes)
    }
    /// # Errors
    /// Rejects malformed, oversized or invalid server settings before loading assets.
    pub fn decode(bytes: &[u8], humans: PlayerCount) -> Result<Self, Error> {
        if bytes.len() > MAX_BYTES {
            return Err(Error::Invalid("manifest exceeds 2 MiB"));
        }
        let text =
            std::str::from_utf8(bytes).map_err(|_| Error::Invalid("manifest must be UTF-8"))?;
        let manifest = match toml::from_str::<Package>(text) {
            Ok(package) => Self {
                race: package.race,
                sources: package.sources,
            },
            Err(_) => Self {
                race: toml::from_str(text)?,
                sources: std::collections::BTreeMap::default(),
            },
        };
        manifest.validate(humans)?;
        Ok(manifest)
    }
    /// Apply the client's own asset root; a server never chooses a local filesystem root.
    /// # Errors
    /// Reports cache I/O failures for bundles; metadata-only custom keys need an asset root.
    pub fn local_options(&self, assets: Option<PathBuf>) -> Result<RaceOptions, Error> {
        let custom = (self.race.stage != "practice" && self.race.stage.parse::<u8>().is_err())
            || self
                .race
                .cars
                .iter()
                .any(|car| !CAR_NAMES.contains(&car.as_str()));
        if !self.sources.is_empty() {
            return self.materialize_in(&crate::user_data::cache_dir()?);
        }
        if custom && assets.is_none() {
            return Err(Error::Invalid(
                "custom content requires a local race.assets directory",
            ));
        }
        let mut options = self.race.clone();
        options.directory = assets;
        Ok(options)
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
        let custom = options.stage != "practice" && options.stage.parse::<u8>().is_err()
            || options
                .cars
                .iter()
                .any(|name| !CAR_NAMES.contains(&name.as_str()));
        if assets.is_none() && !custom {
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
            manifest.insert_source(&key, std::fs::read_to_string(path)?);
        }
        for (name, key) in options.cars.iter().zip(manifest.race.cars.clone()) {
            if !CAR_NAMES.contains(&name.as_str()) {
                let path = assets.map_or_else(|| PathBuf::from(name), |root| root.join(name));
                manifest.insert_source(
                    &key,
                    match cars.get(&key) {
                        Some(source) => source.clone(),
                        None => std::fs::read_to_string(path)?,
                    },
                );
            }
        }
        manifest.validate(humans)?;
        manifest.encode()?;
        Ok(manifest)
    }
    fn insert_source(&mut self, key: &str, text: String) {
        let hash = blake3::hash(text.as_bytes()).to_hex().to_string();
        self.sources.insert(key.to_owned(), Source { text, hash });
    }
    fn validate(&self, humans: PlayerCount) -> Result<(), Error> {
        if self.sources.len() > 256
            || self.sources.iter().any(|(key, source)| {
                !safe_key(key)
                    || !matches!(
                        Path::new(key)
                            .extension()
                            .and_then(|extension| extension.to_str()),
                        Some("rad" | "txt")
                    )
                    || source.text.len() > MAX_BYTES
                    || blake3::hash(source.text.as_bytes()).to_hex().as_str() != source.hash
            })
        {
            return Err(Error::Invalid(
                "invalid content bundle key, type, size or hash",
            ));
        }
        let options = &self.race;
        let total = humans.get() + usize::from(options.bots);
        if total > 256
            || options.directory.is_some()
            || !(20..=240).contains(&options.tick_hz)
            || options.laps.is_some_and(|laps| !(1..=15).contains(&laps))
        {
            return Err(Error::Invalid("invalid roster, rate, laps or asset root"));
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
fn safe_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 512
        && !key.contains(['\\', ':', '\0'])
        && Path::new(key)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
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
