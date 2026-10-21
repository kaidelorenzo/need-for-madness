//! Atomic local persistence. Explicit launch configurations take precedence.
use super::{Panel, Values};
use bevy::prelude::*;
use std::path::PathBuf;
#[derive(Resource)]
pub(crate) struct Store {
    path: Option<PathBuf>,
    snapshot: Values,
    elapsed: f32,
    writable: bool,
    pub(super) error: Option<String>,
}
impl Store {
    pub fn memory(snapshot: Values) -> Self {
        Self {
            path: None,
            snapshot,
            elapsed: 0.0,
            writable: true,
            error: None,
        }
    }
    pub fn load(values: &mut Values, use_saved: bool) -> Self {
        match nfm_content::user_data::data_dir() {
            Ok(root) => Self::open(root.join("settings.toml"), values, use_saved),
            Err(error) => {
                let mut store = Self::memory(values.clone());
                store.error = Some(error.to_string());
                store.writable = false;
                store
            }
        }
    }
    fn open(path: PathBuf, values: &mut Values, use_saved: bool) -> Self {
        let mut store = Self::memory(values.clone());
        match std::fs::read_to_string(&path) {
            Ok(text) => match toml::from_str::<Values>(&text) {
                Ok(saved) if saved.valid() => {
                    if use_saved {
                        *values = saved;
                    }
                }
                _ => {
                    store.error = Some("Invalid saved settings; file preserved".into());
                    store.writable = false;
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                store.error = Some(e.to_string());
                store.writable = false;
            }
        }
        store.path = Some(path);
        store.snapshot = values.clone();
        store
    }
    fn write(&mut self, values: &Values) {
        let result = self.path.as_ref().map_or(Ok(()), |path| {
            let text = toml::to_string(values).map_err(std::io::Error::other)?;
            nfm_content::user_data::atomic_write(path, text.as_bytes())
        });
        self.error = result.err().map(|e| e.to_string());
        self.snapshot = values.clone();
        self.elapsed = 0.0;
    }
}
pub(super) fn save(
    values: Res<Values>,
    panel: Res<Panel>,
    time: Res<Time<Real>>,
    mut store: ResMut<Store>,
    mut exit: MessageReader<AppExit>,
) {
    let quitting = exit.read().next().is_some();
    if !store.writable || *values == store.snapshot {
        return;
    }
    store.elapsed += time.delta_secs();
    if !panel.open || quitting || store.elapsed >= 0.5 {
        store.write(&values);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preferences_roundtrip_and_reject_invalid_values() {
        let mut values = Values::new(
            &nfm_config::Display::default(),
            &nfm_config::Music::default(),
            &nfm_config::Effects::default(),
            21,
        );
        values.adjust(super::super::Row::Music, false);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let mut store = Store::memory(values.clone());
        store.path = Some(path.clone());
        store.write(&values);
        assert_eq!(
            toml::from_str::<Values>(&std::fs::read_to_string(&path).unwrap()).unwrap(),
            values
        );
        let mut configured = values.clone();
        configured.hdr = !values.hdr;
        let expected = configured.clone();
        let store = Store::open(path.clone(), &mut configured, false);
        assert!(store.writable);
        assert_eq!(configured, expected, "explicit config wins");
        Store::open(path.clone(), &mut configured, true);
        assert_eq!(configured, values, "no-config launches restore preferences");
        std::fs::write(&path, "not valid settings").unwrap();
        let store = Store::open(path.clone(), &mut configured, true);
        assert!(!store.writable);
        assert!(store.error.is_some());
        assert_eq!(configured, values);
        assert_eq!(std::fs::read_to_string(path).unwrap(), "not valid settings");
        assert!(values.valid());
        values.tick_hz = 241;
        assert!(!values.valid());
        values.tick_hz = 120;
        values.music_volume = f32::NAN;
        assert!(!values.valid());
    }
}
