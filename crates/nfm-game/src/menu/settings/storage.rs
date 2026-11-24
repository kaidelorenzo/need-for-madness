//! Global local preferences; launch files never override presentation settings.
use super::Values;
use bevy::prelude::Resource;
use nfm_config::Settings;
use std::{io, path::PathBuf};

/// An absent path is used only by headless tests or when no user data path exists.
#[derive(Resource, Default)]
pub(crate) struct Store {
    path: Option<PathBuf>,
    pub(super) error: Option<String>,
}
impl Store {
    pub fn load() -> (Self, Settings) {
        match nfm_content::user_data::data_dir() {
            Ok(root) => Self::open(root.join("menu.toml")),
            Err(error) => (
                Self {
                    error: Some(error.to_string()),
                    ..Self::default()
                },
                Settings::default(),
            ),
        }
    }
    pub(in crate::menu) fn open(path: PathBuf) -> (Self, Settings) {
        let result = nfm_content::user_data::load_saved(&path, Settings::parse);
        let (settings, error) = match result {
            Ok(settings) => (settings, None),
            Err(error) => (
                Settings::default(),
                Some(format!("{}: {error}", path.display())),
            ),
        };
        (
            Self {
                path: Some(path),
                error,
            },
            settings,
        )
    }
    pub(super) fn persistent(&self) -> bool {
        self.path.is_some()
    }
    pub(crate) fn save(&mut self, values: &Values) {
        let Some(path) = &self.path else {
            return;
        };
        self.error = toml::to_string(&values.0)
            .map_err(io::Error::other)
            .and_then(|text| nfm_content::user_data::atomic_write(path, text.as_bytes()))
            .err()
            .map(|error| format!("{}: {error}", path.display()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preferences_round_trip_without_player_or_launch_data() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("menu.toml");
        let (mut store, settings) = Store::open(path.clone());
        let mut edited = Values::new(settings);
        edited.tick_hz = 60;
        edited.ai_planning_interval_ticks = Some(6);
        edited.display.hdr = false;
        edited.display.fullscreen = false;
        edited.display.msaa = nfm_config::MsaaSamples::Off;
        edited.display.show_fps = false;
        edited.music.volume = 0.2;
        edited.music.main_menu = nfm_config::MenuTrack::Nfm1Cars;
        edited.navigation = nfm_config::Navigation::Opponent;
        edited.nickname = Some("Road Runner".into());
        store.save(&edited);
        assert!(store.error.is_none());
        let text = std::fs::read_to_string(&path).unwrap();
        let fields: toml::Table = toml::from_str(&text).unwrap();
        for forbidden in ["race", "player", "client", "paint", "progress"] {
            assert!(!fields.contains_key(forbidden));
        }
        assert_eq!(fields["display"]["msaa"].as_str(), Some("off"));
        let (_, restored) = Store::open(path);
        assert_eq!(restored, edited.0);
    }
    #[test]
    fn invalid_saves_are_replaced_with_blank_files_and_defaults() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("menu.toml");
        for text in [
            "not valid toml",
            "tick_hz = 0",
            "tick_hz = 241",
            "ai_planning_interval_ticks = 0",
            "ai_planning_interval_ticks = 241",
            "paint = 'old'",
            "[display]\nhdr='wrong type'",
            "[music]\nvolume=2.0",
            "nickname='abcdefghijklmnopqrstuvwxyz'",
        ] {
            std::fs::write(&path, text).unwrap();
            let (mut store, settings) = Store::open(path.clone());
            assert!(store.error.is_none());
            assert_eq!(settings, Settings::default());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), "");
            let (reopened, restored) = Store::open(path.clone());
            assert!(reopened.error.is_none());
            assert_eq!(restored, Settings::default());
            let mut edited = Values::new(settings);
            edited.display.hdr = false;
            store.save(&edited);
            assert!(store.error.is_none());
            let (_, restored) = Store::open(path.clone());
            assert!(!restored.display.hdr);
        }
    }
}
