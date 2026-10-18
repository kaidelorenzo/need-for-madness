//! Shared application configuration; no simulation or transport side effects.
use nfm_content::RaceOptions;
use nfm_net::config::Routing;
use nfm_sim::{catalog::CAR_NAMES, roster::PlayerCount};
use serde::Deserialize;
use std::{net::SocketAddr, path::Path};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not read configuration: {0}")]
    Read(#[from] std::io::Error),
    #[error("invalid TOML configuration: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("invalid configuration: {0}")]
    Invalid(&'static str),
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub race: RaceOptions,
    pub client: Client,
    pub server: Server,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Client {
    pub connect: Option<SocketAddr>,
    pub casual: Option<nfm_net::config::Casual>,
    pub players: Option<PlayerCount>,
    pub music: Music,
    pub effects: Effects,
    pub display: Display,
}

impl Client {
    fn receives_race_settings(&self) -> bool {
        self.connect.is_some()
            || self
                .casual
                .as_ref()
                .is_some_and(nfm_net::config::Casual::receives_settings)
    }
}

/// Initial window size in logical pixels; scaling follows the operating system.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Display {
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
    /// Optical zoom independent of OS pixel density, 0.5..2.
    pub camera_zoom: f32,
}
impl Default for Display {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
            fullscreen: false,
            camera_zoom: 1.0,
        }
    }
}

/// Local sound effects gain, independent of soundtrack and simulation settings.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Effects {
    pub enabled: bool,
    /// Linear gain, 0..1.
    pub volume: f32,
}
impl Default for Effects {
    fn default() -> Self {
        Self {
            enabled: true,
            volume: 0.7,
        }
    }
}

/// Local presentation options; never included in multiplayer content agreement.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Music {
    pub enabled: bool,
    /// Linear gain, 0..1.
    pub volume: f32,
    /// Override the soundtrack stage for practice/custom courses, 1..32.
    pub stage: Option<u8>,
}
impl Default for Music {
    fn default() -> Self {
        Self {
            enabled: true,
            volume: 0.6,
            stage: None,
        }
    }
}
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Server {
    pub bind: SocketAddr,
    pub players: PlayerCount,
    pub route: Routing,
    pub input_window_ms: nfm_net::config::InputWindow,
}
impl Default for Server {
    fn default() -> Self {
        Self {
            bind: SocketAddr::from(([127, 0, 0, 1], 3456)),
            players: PlayerCount::default(),
            route: Routing::default(),
            input_window_ms: nfm_net::config::InputWindow::default(),
        }
    }
}

impl Config {
    /// Read and validate before initializing graphics or sockets. Content paths are
    /// relative to the configuration file; built-in names remain unchanged.
    /// # Errors
    /// Reports unreadable files, malformed TOML, and invalid settings.
    pub fn load(path: &Path) -> Result<Self, Error> {
        Self::load_for(path, false)
    }
    /// Load local presentation settings. Connected clients receive race selections from the host.
    /// # Errors
    /// Reports unreadable files, malformed TOML or invalid local preferences.
    pub fn load_client(path: &Path) -> Result<Self, Error> {
        Self::load_for(path, true)
    }
    fn load_for(path: &Path, client: bool) -> Result<Self, Error> {
        let path = path.canonicalize()?;
        let mut config = Self::parse_for(&std::fs::read_to_string(&path)?, client)?;
        let directory = path
            .parent()
            .ok_or(Error::Invalid("configuration must be a file"))?;
        if let Some(assets) = &mut config.race.directory {
            *assets = directory.join(&*assets);
        }
        if config.race.stage != "practice" && config.race.stage.parse::<u8>().is_err() {
            config.race.stage = directory
                .join(&config.race.stage)
                .to_string_lossy()
                .into_owned();
        }
        for car in &mut config.race.cars {
            if !CAR_NAMES.contains(&car.as_str()) {
                *car = directory.join(&*car).to_string_lossy().into_owned();
            }
        }
        Ok(config)
    }

    /// Parse and validate settings without loading content.
    /// # Errors
    /// Reports malformed TOML, unknown fields, and invalid settings.
    pub fn parse(source: &str) -> Result<Self, Error> {
        Self::parse_for(source, false)
    }
    /// Parse local preferences; a connected client ignores local race selections.
    /// # Errors
    /// Reports malformed TOML and invalid local preferences.
    pub fn parse_client(source: &str) -> Result<Self, Error> {
        Self::parse_for(source, true)
    }
    fn parse_for(source: &str, client: bool) -> Result<Self, Error> {
        let mut config: Self = toml::from_str(source)?;
        if client && config.client.receives_race_settings() {
            config.race = RaceOptions {
                directory: config.race.directory,
                ..RaceOptions::default()
            };
        }
        if !(20..=240).contains(&config.race.tick_hz) {
            return Err(Error::Invalid("race.tick_hz must be 20..240"));
        }
        if config
            .race
            .laps
            .is_some_and(|laps| !(1..=15).contains(&laps))
        {
            return Err(Error::Invalid("race.laps must be 1..15"));
        }
        if config.race.stage.trim().is_empty()
            || config.race.cars.is_empty()
            || config.race.cars.len() > 256
            || config.race.cars.iter().any(|car| car.trim().is_empty())
        {
            return Err(Error::Invalid(
                "select a stage and 1..256 nonempty car names",
            ));
        }
        if config.race.paint.len() > 256
            || (config.race.paint.len() > 1
                && config.race.cars.len() > 1
                && config.race.paint.len() != config.race.cars.len())
        {
            return Err(Error::Invalid(
                "supply one paint scheme or one per car, up to 256",
            ));
        }
        if !config.client.music.volume.is_finite()
            || !(0.0..=1.0).contains(&config.client.music.volume)
            || config
                .client
                .music
                .stage
                .is_some_and(|stage| !(1..=32).contains(&stage))
        {
            return Err(Error::Invalid(
                "client.music requires volume 0..1 and stage 1..32",
            ));
        }
        if !config.client.effects.volume.is_finite()
            || !(0.0..=1.0).contains(&config.client.effects.volume)
        {
            return Err(Error::Invalid("client.effects requires volume 0..1"));
        }
        if config.client.display.width == 0 || config.client.display.height == 0 {
            return Err(Error::Invalid("client.display dimensions must be positive"));
        }
        if !config.client.display.camera_zoom.is_finite()
            || !(0.5..=2.0).contains(&config.client.display.camera_zoom)
        {
            return Err(Error::Invalid("client.display.camera_zoom must be 0.5..2"));
        }
        let bots = usize::from(config.race.bots);
        if (!config.race.ai.is_empty()
            && (bots == 0 || (config.race.ai.len() != 1 && config.race.ai.len() != bots)))
            || config
                .race
                .ai
                .iter()
                .any(|profile| profile.validate().is_err())
        {
            return Err(Error::Invalid("supply one valid AI profile or one per bot"));
        }
        if bots >= 256
            || config.server.players.get() + bots > 256
            || config
                .client
                .players
                .is_some_and(|players| players.get() + bots > 256)
            || (config.race.cars.len() > 1 && config.race.cars.len() <= bots)
        {
            return Err(Error::Invalid("humans plus bots must fit 1..256 car slots"));
        }
        config.validate_connection()?;
        Ok(config)
    }
    fn validate_connection(&self) -> Result<(), Error> {
        if self.client.connect.is_some() && self.client.players.is_some() {
            return Err(Error::Invalid(
                "client.players is offline only; online rosters are negotiated",
            ));
        }
        if let Some(casual) = &self.client.casual {
            if self.client.connect.is_some() || self.client.players.is_some() {
                return Err(Error::Invalid(
                    "client.casual cannot be combined with connect or players",
                ));
            }
            casual.validate().map_err(Error::Invalid)?;
            if casual
                .humans()
                .is_some_and(|humans| humans.get() + usize::from(self.race.bots) > 256)
            {
                return Err(Error::Invalid("humans plus bots must fit 1..256 car slots"));
            }
        }
        Ok(())
    }
}
