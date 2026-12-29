//! Shared application configuration; no simulation or transport side effects.
mod settings;
pub use settings::{
    CameraView, Display, Effects, MenuTrack, MsaaSamples, Music, Navigation, Settings,
    ThemePreference, TrackLighting,
};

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
    #[serde(deserialize_with = "launch_player")]
    pub player: nfm_sim::player::PlayerSelection,
    pub server: Server,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConfigKind {
    General,
    Client,
    Server,
}

// Launch files own car/paint choices; nickname belongs to local Settings.
fn launch_player<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<nfm_sim::player::PlayerSelection, D::Error> {
    #[derive(Default, Deserialize)]
    #[serde(default, deny_unknown_fields)]
    struct Selection {
        car: Option<String>,
        paint: Option<nfm_sim::definition::CarPaint>,
    }
    let selection = Selection::deserialize(deserializer)?;
    Ok(nfm_sim::player::PlayerSelection {
        car: selection.car,
        paint: selection.paint,
        nickname: None,
    })
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Client {
    pub connect: Option<SocketAddr>,
    pub casual: Option<nfm_net::config::Casual>,
    pub players: Option<PlayerCount>,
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
            bind: SocketAddr::from(([0, 0, 0, 0], 3456)),
            capacity: PlayerCount::new(nfm_net::lobby::MAX_DRIVERS)
                .expect("valid default room capacity"),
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
        Self::load_for(path, ConfigKind::General)
    }
    /// Load local presentation settings. Connected clients receive race selections from the host.
    /// # Errors
    /// Reports unreadable files, malformed TOML or invalid local preferences.
    pub fn load_client(path: &Path) -> Result<Self, Error> {
        Self::load_for(path, ConfigKind::Client)
    }

    /// Load a dedicated server's room defaults, including bot fill when omitted.
    /// # Errors
    /// Reports unreadable files, malformed TOML, and invalid settings.
    pub fn load_server(path: &Path) -> Result<Self, Error> {
        Self::load_for(path, ConfigKind::Server)
    }

    fn load_for(path: &Path, kind: ConfigKind) -> Result<Self, Error> {
        let path = path.canonicalize()?;
        let mut config = Self::parse_for(&std::fs::read_to_string(&path)?, kind)?;
        let directory = path
            .parent()
            .ok_or(Error::Invalid("configuration must be a file"))?;
        if let Some(assets) = &mut config.race.directory {
            *assets = directory.join(&*assets);
        }
        if kind == ConfigKind::Client && config.client.receives_race_settings() {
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
        Self::parse_for(source, ConfigKind::General)
    }
    /// Parse a client launch; connected clients ignore local race selections.
    /// # Errors
    /// Reports malformed TOML and invalid launch settings.
    pub fn parse_client(source: &str) -> Result<Self, Error> {
        Self::parse_for(source, ConfigKind::Client)
    }

    /// Parse dedicated server settings without resolving paths.
    /// # Errors
    /// Reports malformed TOML and invalid settings.
    pub fn parse_server(source: &str) -> Result<Self, Error> {
        Self::parse_for(source, ConfigKind::Server)
    }

    fn parse_for(source: &str, kind: ConfigKind) -> Result<Self, Error> {
        let (mut config, fill_bots): (Self, bool) = if kind == ConfigKind::Server {
            let table: toml::Table = toml::from_str(source)?;
            let has_bot_limit = table
                .get("race")
                .and_then(toml::Value::as_table)
                .is_some_and(|race| race.contains_key("bots"));
            (table.try_into()?, !has_bot_limit)
        } else {
            (toml::from_str(source)?, false)
        };
        if let Some(region) = &config.server.region {
            region
                .validate()
                .map_err(|_| Error::Invalid("invalid regional server configuration"))?;
        }
        config.validate_player()?;
        config.validate_connection()?;
        if kind != ConfigKind::Client || !config.client.receives_race_settings() {
            config.validate_race()?;
        }
        if fill_bots {
            // Room rosters determine the actual bot count after players join.
            config.race.bots = nfm_net::lobby::FILL_BOTS;
        }
        Ok(config)
    }
    fn validate_player(&self) -> Result<(), Error> {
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
        Ok(())
    }
    fn validate_race(&self) -> Result<(), Error> {
        if !(20..=240).contains(&self.race.tick_hz) {
            return Err(Error::Invalid("race.tick_hz must be 20..240"));
        }
        if self
            .race
            .ai_planning_interval_ticks
            .is_some_and(|n| !(1..=240).contains(&n))
        {
            return Err(Error::Invalid(
                "race.ai_planning_interval_ticks must be 1..240",
            ));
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
        if !nfm_net::lobby::CAPACITIES.contains(&self.server.capacity.get()) {
            return Err(Error::Invalid("room capacity must be between 2 and 7"));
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
pub struct GameConfig {
    pub launch: LaunchMode,
    pub assets: Option<PathBuf>,
    pub player: nfm_sim::player::PlayerSelection,
}
impl Config {
    /// Resolve the external TOML shape into one application launch mode.
    /// # Errors
    /// Rejects conflicting modes, invalid player selections, and unsupported offline rosters.
    pub fn into_game(mut self) -> Result<GameConfig, Error> {
        self.validate_player()?;
        self.validate_connection()?;
        if !self.client.receives_race_settings() {
            self.validate_race()?;
        }
        let assets = self.race.directory.take();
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
            assets,
            player: self.player,
        })
    }
}
