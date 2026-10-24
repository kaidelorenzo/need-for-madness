//! Minimal menu defaults, separate from campaign progress and explicit launches.
use super::Values;
use bevy::prelude::Resource;
use serde::{Deserialize, Serialize};
use std::{io, path::PathBuf};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    hdr: bool,
    tick_hz: u32,
}
impl Saved {
    fn read(text: &str) -> io::Result<Self> {
        let saved: Self = toml::from_str(text).map_err(io::Error::other)?;
        if !(20..=240).contains(&saved.tick_hz) {
            return Err(io::Error::other("menu tick_hz must be between 20 and 240"));
        }
        Ok(saved)
    }
}

/// No path means persistence is disabled, including for every config-file launch.
#[derive(Resource, Default)]
pub(crate) struct Store {
    path: Option<PathBuf>,
    pub(super) error: Option<String>,
}
impl Store {
    pub fn for_launch(menu_launch: bool, config: &mut nfm_config::Config) -> Self {
        if !menu_launch {
            return Self::default();
        }
        match nfm_content::user_data::data_dir() {
            Ok(root) => Self::open(root.join("menu.toml"), config),
            Err(error) => Self {
                error: Some(error.to_string()),
                ..Self::default()
            },
        }
    }
    pub(in crate::menu) fn open(path: PathBuf, config: &mut nfm_config::Config) -> Self {
        let result = match std::fs::read_to_string(&path) {
            Ok(text) => Saved::read(&text).map(Some),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        };
        match result {
            Ok(saved) => {
                if let Some(saved) = saved {
                    config.client.display.hdr = saved.hdr;
                    config.race.tick_hz = saved.tick_hz;
                }
                Self {
                    path: Some(path),
                    error: None,
                }
            }
            // Loading never rewrites a bad save. An explicit settings edit may
            // replace it with the current minimal format.
            Err(error) => Self {
                error: Some(format!("{}: {error}", path.display())),
                path: Some(path),
            },
        }
    }
    pub(super) fn persistent(&self) -> bool {
        self.path.is_some()
    }
    pub(super) fn save(&mut self, values: &Values) {
        let Some(path) = &self.path else {
            return;
        };
        let saved = Saved {
            hdr: values.hdr,
            tick_hz: values.tick_hz,
        };
        self.error = toml::to_string(&saved)
            .map_err(io::Error::other)
            .and_then(|text| nfm_content::user_data::atomic_write(path, text.as_bytes()))
            .err()
            .map(|error| format!("{}: {error}", path.display()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn values(config: &nfm_config::Config) -> Values {
        Values::new(
            &config.client.display,
            &config.client.music,
            &config.client.effects,
            config.race.tick_hz,
        )
    }
    #[test]
    fn only_hdr_and_tick_rate_round_trip() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("menu.toml");
        let mut config = crate::default_game_config();
        let mut store = Store::open(path.clone(), &mut config);
        let mut edited = values(&config);
        edited.hdr = false;
        edited.tick_hz = 21;
        edited.fullscreen = false;
        edited.music_volume = 0.2;
        store.save(&edited);
        assert!(store.error.is_none());
        let text = std::fs::read_to_string(&path).unwrap();
        let fields: toml::Table = toml::from_str(&text).unwrap();
        assert_eq!(fields.len(), 2);
        assert_eq!(fields["hdr"].as_bool(), Some(false));
        assert_eq!(fields["tick_hz"].as_integer(), Some(21));
        let mut fresh = crate::default_game_config();
        Store::open(path, &mut fresh);
        assert!(!fresh.client.display.hdr);
        assert_eq!(fresh.race.tick_hz, 21);
        assert!(fresh.client.display.fullscreen);
        assert_eq!(
            fresh.client.music.volume,
            crate::default_game_config().client.music.volume
        );
    }
    #[test]
    fn config_launches_disable_persistence_and_preserve_explicit_values() {
        let mut config = crate::default_game_config();
        config.race.tick_hz = 144;
        config.client.display.hdr = false;
        let mut store = Store::for_launch(false, &mut config);
        assert!(!store.persistent());
        assert!(store.error.is_none());
        assert_eq!(config.race.tick_hz, 144);
        assert!(!config.client.display.hdr);
        store.save(&values(&config));
        assert!(store.error.is_none());
    }
    #[test]
    fn malformed_saves_use_defaults_and_are_not_rewritten_until_a_settings_edit() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("menu.toml");
        for text in [
            "not valid toml",
            "hdr = false\ntick_hz = 0",
            "hdr = false\ntick_hz = 241",
            "hdr = false\ntick_hz = 120\npaint = 'old'",
        ] {
            std::fs::write(&path, text).unwrap();
            let mut config = crate::default_game_config();
            let mut store = Store::open(path.clone(), &mut config);
            assert!(store.error.is_some());
            assert!(config.client.display.hdr);
            assert_eq!(config.race.tick_hz, 120);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
            let mut edited = values(&config);
            edited.hdr = false;
            edited.tick_hz = 21;
            store.save(&edited);
            assert!(store.error.is_none());
            let saved = Saved::read(&std::fs::read_to_string(&path).unwrap()).unwrap();
            assert!(!saved.hdr);
            assert_eq!(saved.tick_hz, 21);
        }
    }
}
