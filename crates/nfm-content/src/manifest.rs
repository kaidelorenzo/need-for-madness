//! Portable host-published settings, including finalized player choices. Asset files and local filesystem roots are not sent.
use crate::RaceOptions;
use nfm_sim::{catalog::CAR_NAMES, roster::PlayerCount};
use std::path::{Component, Path, PathBuf};

pub const MAX_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid server race settings: {0}")]
    Invalid(&'static str),
    #[error("could not encode race settings: {0}")]
    Encode(#[from] toml::ser::Error),
    #[error("could not decode race settings: {0}")]
    Decode(#[from] toml::de::Error),
}

/// Uses the same typed settings as TOML config, with portable asset keys only.
#[derive(Clone, Debug)]
pub struct Manifest(RaceOptions);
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
        let manifest = Self(portable);
        manifest.validate(humans)?;
        Ok(manifest)
    }
    /// # Errors
    /// Rejects settings larger than the bounded transfer budget or invalid TOML values.
    pub fn encode(&self) -> Result<Vec<u8>, Error> {
        let bytes = toml::to_string(&self.0)?.into_bytes();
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
        let manifest = Self(toml::from_str(text)?);
        manifest.validate(humans)?;
        Ok(manifest)
    }
    /// Apply the client's own asset root; a server never chooses a local filesystem root.
    /// # Errors
    /// Custom asset keys require a locally configured asset directory.
    pub fn local_options(&self, assets: Option<PathBuf>) -> Result<RaceOptions, Error> {
        let custom = (self.0.stage != "practice" && self.0.stage.parse::<u8>().is_err())
            || self
                .0
                .cars
                .iter()
                .any(|car| !CAR_NAMES.contains(&car.as_str()));
        if custom && assets.is_none() {
            return Err(Error::Invalid(
                "custom content requires a local race.assets directory",
            ));
        }
        let mut options = self.0.clone();
        options.directory = assets;
        Ok(options)
    }
    fn validate(&self, humans: PlayerCount) -> Result<(), Error> {
        let options = &self.0;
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
