//! Global local preferences; launch files never override presentation settings.
use super::Values;
use bevy::{
    prelude::*,
    tasks::{IoTaskPool, Task, block_on, futures::check_ready},
};
use nfm_config::Settings;
use std::{
    io,
    path::{Path, PathBuf},
};

/// An absent path is used only by headless tests or when no user data path exists.
#[derive(Resource, Default)]
pub(crate) struct Store {
    path: Option<PathBuf>,
    pub(super) error: Option<String>,
    pending: Option<Settings>,
    writing: Option<Task<Result<(), String>>>,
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
                ..Self::default()
            },
            settings,
        )
    }
    pub(super) fn persistent(&self) -> bool {
        self.path.is_some()
    }
    pub(crate) fn save(&mut self, values: &Values) {
        if self.path.is_some() {
            // Whole snapshots let rapid edits replace the queued save.
            self.pending = Some(values.0.clone());
        }
    }

    pub(in crate::menu) fn saving(&self) -> bool {
        self.pending.is_some() || self.writing.is_some()
    }

    fn poll(&mut self) {
        if let Some(result) = self.writing.as_mut().and_then(check_ready) {
            self.writing = None;
            self.error = result.err();
        }
        if self.writing.is_none()
            && let (Some(path), Some(settings)) = (&self.path, self.pending.take())
        {
            let path = path.clone();
            self.writing = Some(IoTaskPool::get().spawn(async move { write(&path, &settings) }));
        }
    }

    fn flush(&mut self) {
        if let Some(task) = self.writing.take() {
            self.error = block_on(task).err();
        }
        if let (Some(path), Some(settings)) = (&self.path, self.pending.take()) {
            self.error = write(path, &settings).err();
        }
    }
}

fn write(path: &Path, settings: &Settings) -> Result<(), String> {
    toml::to_string(settings)
        .map_err(io::Error::other)
        .and_then(|text| nfm_content::user_data::atomic_write(path, text.as_bytes()))
        .map_err(|error| format!("{}: {error}", path.display()))
}

pub(super) fn poll_writes(mut store: ResMut<Store>) {
    if store.saving() {
        store.poll();
    }
}

pub(super) fn flush_on_exit(mut store: ResMut<Store>, exits: MessageReader<AppExit>) {
    if !exits.is_empty() && store.saving() {
        store.flush();
        if let Some(error) = &store.error {
            warn!(%error, "Could not save menu settings on exit");
        }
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
        assert!(!edited.keep_bluetooth_pairings);
        edited.keep_bluetooth_pairings = true;
        edited.ai_planning_interval_ticks = Some(6);
        edited.display.hdr = false;
        edited.display.render_divisor = 3;
        edited.display.fullscreen = false;
        edited.display.msaa = nfm_config::MsaaSamples::Off;
        edited.display.track_lighting = nfm_config::TrackLighting::Simplified;
        edited.display.car_shadows = false;
        edited.display.backdrop = false;
        edited.display.show_fps = false;
        edited.music.volume = 0.2;
        edited.music.main_menu = nfm_config::MenuTrack::Nfm1Cars;
        edited.navigation = nfm_config::Navigation::Opponent;
        edited.nickname = Some("Road Runner".into());
        store.save(&edited);
        store.flush();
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
    fn exit_saves_the_latest_preferences_after_an_in_flight_write() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_systems(Last, flush_on_exit);
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("menu.toml");
        let (mut store, original) = Store::open(path.clone());
        let (release, held) = futures::channel::oneshot::channel();
        let older_path = path.clone();
        let older = original.clone();
        store.writing = Some(IoTaskPool::get().spawn(async move {
            held.await.unwrap();
            write(&older_path, &older)
        }));

        let mut values = Values::new(original);
        values.tick_hz = 60;
        store.save(&values);
        values.tick_hz = 144;
        store.save(&values);
        store.poll();
        assert_eq!(store.pending.as_ref(), Some(&values.0));

        app.insert_resource(store);
        release.send(()).unwrap();
        app.world_mut().write_message(AppExit::Success);
        app.update();

        assert!(!app.world().resource::<Store>().saving());
        assert_eq!(Store::open(path).1, values.0);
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
            store.flush();
            assert!(store.error.is_none());
            let (_, restored) = Store::open(path.clone());
            assert!(!restored.display.hdr);
        }
    }
}
