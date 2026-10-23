//! Shared application configuration; no simulation or transport side effects.
use nfm_content::RaceOptions;
use nfm_net::config::Routing;
use nfm_sim::{catalog::CAR_NAMES, roster::PlayerCount};
use serde::Deserialize;
use std::{
    net::SocketAddr,
    path::{Path, PathBuf},
};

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
    pub player: nfm_sim::player::PlayerSelection,
    pub server: Server,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Client {
    /// Open the interactive menu even when a config file was provided.
    pub menu: bool,
    pub connect: Option<SocketAddr>,
    pub casual: Option<nfm_net::config::Casual>,
    pub players: Option<PlayerCount>,
    pub music: Music,
    pub effects: Effects,
    pub display: Display,
    pub navigation: Navigation,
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

/// Local navigation aid; never part of shared race settings.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Navigation {
    #[default]
    Checkpoint,
    Opponent,
    Off,
}

/// Local race camera; independent of simulation and multiplayer settings.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CameraView {
    #[default]
    Chase,
    Orbit,
    Trackside,
}

/// Initial window size in logical pixels; scaling follows the operating system.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Display {
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
    /// Use a floating-point scene target with a display tonemapping pass.
    pub hdr: bool,
    pub camera_view: CameraView,
}
impl Default for Display {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
            fullscreen: true,
            hdr: true,
            camera_view: CameraView::default(),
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
    pub main_menu: MenuTrack,
    pub stage_selection: MenuTrack,
    pub car_selection: MenuTrack,
}

/// Bundled menu modules; any screen can use any of these tracks.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MenuTrack {
    Interface,
    Nfm1Stages,
    Nfm1Cars,
    Nfm2Menu,
    Nfm2Stages,
    Nfm2Cars,
}
impl Default for Music {
    fn default() -> Self {
        Self {
            enabled: true,
            volume: 0.6,
            stage: None,
            main_menu: MenuTrack::Interface,
            stage_selection: MenuTrack::Nfm2Stages,
            car_selection: MenuTrack::Nfm2Cars,
        }
    }
}
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Server {
    /// Optional HTTP health/readiness listener; separate from game traffic.
    pub http_bind: Option<SocketAddr>,
    pub region: Option<nfm_net::region::Config>,
    pub bind: SocketAddr,
    pub capacity: PlayerCount,
    pub route: Routing,
    pub input_window_ms: nfm_net::config::InputWindow,
}
impl Default for Server {
    fn default() -> Self {
        Self {
            http_bind: None,
            region: None,
            bind: SocketAddr::from(([127, 0, 0, 1], 3456)),
            capacity: PlayerCount::new(7).expect("valid default room capacity"),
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
        if client && config.client.receives_race_settings() {
            return Ok(config);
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
        let config: Self = toml::from_str(source)?;
        if let Some(region) = &config.server.region {
            region
                .validate()
                .map_err(|_| Error::Invalid("invalid regional server configuration"))?;
        }
        config.validate_local()?;
        config.validate_connection()?;
        if !client || !config.client.receives_race_settings() {
            config.validate_race()?;
        }
        Ok(config)
    }
    fn validate_local(&self) -> Result<(), Error> {
        self.player
            .validate()
            .map_err(|_| Error::Invalid("invalid player nickname or car key"))?;
        if self
            .player
            .car
            .as_deref()
            .is_some_and(|car| !CAR_NAMES.contains(&car))
            && self.race.directory.is_none()
        {
            return Err(Error::Invalid("custom player cars require race.assets"));
        }
        if !self.client.music.volume.is_finite()
            || !(0.0..=1.0).contains(&self.client.music.volume)
            || self
                .client
                .music
                .stage
                .is_some_and(|stage| !(1..=32).contains(&stage))
        {
            return Err(Error::Invalid(
                "client.music requires volume 0..1 and stage 1..32",
            ));
        }
        if !self.client.effects.volume.is_finite()
            || !(0.0..=1.0).contains(&self.client.effects.volume)
        {
            return Err(Error::Invalid("client.effects requires volume 0..1"));
        }
        if self.client.display.width == 0 || self.client.display.height == 0 {
            return Err(Error::Invalid("client.display dimensions must be positive"));
        }
        Ok(())
    }
    fn validate_race(&self) -> Result<(), Error> {
        if !(20..=240).contains(&self.race.tick_hz) {
            return Err(Error::Invalid("race.tick_hz must be 20..240"));
        }
        if self.race.laps.is_some_and(|laps| !(1..=15).contains(&laps)) {
            return Err(Error::Invalid("race.laps must be 1..15"));
        }
        if self.race.stage.trim().is_empty()
            || self.race.cars.is_empty()
            || self.race.cars.len() > 256
            || self.race.cars.iter().any(|car| car.trim().is_empty())
        {
            return Err(Error::Invalid(
                "select a stage and 1..256 nonempty car names",
            ));
        }
        if self.race.paint.len() > 256
            || (self.race.paint.len() > 1
                && self.race.cars.len() > 1
                && self.race.paint.len() != self.race.cars.len())
        {
            return Err(Error::Invalid(
                "supply one paint scheme or one per car, up to 256",
            ));
        }
        let bots = usize::from(self.race.bots);
        if (!self.race.ai.is_empty()
            && (bots == 0 || (self.race.ai.len() != 1 && self.race.ai.len() != bots)))
            || self
                .race
                .ai
                .iter()
                .any(|profile| profile.validate().is_err())
        {
            return Err(Error::Invalid("supply one valid AI profile or one per bot"));
        }
        if self.server.capacity.get() < 2 {
            return Err(Error::Invalid("room capacity must be at least 2"));
        }
        if bots >= 256
            || self.server.capacity.get() + bots > 256
            || self
                .client
                .players
                .is_some_and(|players| players.get() + bots > 256)
            || (self.race.cars.len() > 1 && self.race.cars.len() <= bots)
        {
            return Err(Error::Invalid("humans plus bots must fit 1..256 car slots"));
        }
        Ok(())
    }
    fn validate_connection(&self) -> Result<(), Error> {
        if self.client.menu && (self.client.connect.is_some() || self.client.casual.is_some()) {
            return Err(Error::Invalid(
                "client.menu cannot be combined with a configured network session",
            ));
        }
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

/// Validated application choices. A joiner has no local race selection.
#[derive(Clone, Debug)]
pub enum LaunchMode {
    Offline {
        race: RaceOptions,
    },
    /// Connect to a persistent server's room directory.
    ServerBrowser {
        server: SocketAddr,
    },
    /// Internal handoff from a committed room to its race authority.
    AuthoritativeJoin {
        server: SocketAddr,
    },
    CasualHost {
        race: RaceOptions,
        players: PlayerCount,
        bind: SocketAddr,
        advertise: Option<SocketAddr>,
    },
    CasualJoin {
        host: SocketAddr,
        bind: Option<SocketAddr>,
        advertise: Option<SocketAddr>,
    },
}
impl LaunchMode {
    #[must_use]
    pub fn selection(&self) -> Option<&RaceOptions> {
        match self {
            Self::Offline { race } | Self::CasualHost { race, .. } => Some(race),
            _ => None,
        }
    }
}
#[derive(Clone, Debug)]
pub struct LocalPreferences {
    pub assets: Option<PathBuf>,
    pub music: Music,
    pub effects: Effects,
    pub display: Display,
    pub navigation: Navigation,
}
#[derive(Clone, Debug)]
pub struct GameConfig {
    pub launch: LaunchMode,
    pub local: LocalPreferences,
    pub player: nfm_sim::player::PlayerSelection,
}
impl Config {
    /// Resolve the external TOML shape into one application launch mode.
    /// # Errors
    /// Rejects conflicting modes, invalid local settings, and unsupported offline rosters.
    pub fn into_game(mut self) -> Result<GameConfig, Error> {
        self.validate_local()?;
        self.validate_connection()?;
        if !self.client.receives_race_settings() {
            self.validate_race()?;
        }
        let local = LocalPreferences {
            assets: self.race.directory.take(),
            music: self.client.music,
            effects: self.client.effects,
            display: self.client.display,
            navigation: self.client.navigation,
        };
        let launch = if let Some(server) = self.client.connect {
            LaunchMode::ServerBrowser { server }
        } else if let Some(casual) = self.client.casual {
            match casual {
                nfm_net::config::Casual::Host {
                    bind,
                    players,
                    advertise,
                } => LaunchMode::CasualHost {
                    race: self.race,
                    bind,
                    players,
                    advertise,
                },
                nfm_net::config::Casual::Join {
                    host,
                    bind,
                    advertise,
                } => LaunchMode::CasualJoin {
                    host,
                    bind,
                    advertise,
                },
            }
        } else {
            let players = self.client.players.map_or_else(
                || {
                    self.race
                        .selection_humans()
                        .map_err(|_| Error::Invalid("invalid offline roster"))
                },
                Ok,
            )?;
            if players.get() != 1 {
                return Err(Error::Invalid(
                    "offline play supports one human; use race.bots for opponents",
                ));
            }
            LaunchMode::Offline {
                race: self
                    .race
                    .with_players(std::slice::from_ref(&self.player))
                    .map_err(|_| Error::Invalid("invalid offline player selection"))?,
            }
        };
        Ok(GameConfig {
            launch,
            local,
            player: self.player,
        })
    }
}
