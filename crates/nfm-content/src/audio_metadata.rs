//! Per-file audio mixing metadata, independent of stage selection and user volume.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AudioMetadata {
    /// Linear amplitude multiplier. 1 leaves the source level unchanged.
    pub gain: f32,
    /// Display title, overriding embedded tracker metadata or the file name.
    pub title: Option<String>,
}
impl Default for AudioMetadata {
    fn default() -> Self {
        Self {
            gain: 1.0,
            title: None,
        }
    }
}
impl AudioMetadata {
    /// # Errors
    /// Rejects malformed metadata, unknown fields and invalid gains.
    pub fn parse(source: &str) -> Result<Self, String> {
        if source.len() > 16 * 1024 {
            return Err("audio metadata exceeds 16 KiB".into());
        }
        let metadata: Self = toml::from_str(source).map_err(|error| error.to_string())?;
        if !metadata.gain.is_finite() || metadata.gain < 0.0 {
            return Err("audio gain must be finite and nonnegative".into());
        }
        if metadata.title.as_ref().is_some_and(|title| {
            title.trim().is_empty()
                || title.chars().count() > 120
                || title.chars().any(char::is_control)
        }) {
            return Err("audio title must contain 1–120 printable characters".into());
        }
        Ok(metadata)
    }
}
/// Append rather than replace the extension: song.ogg and song.mod can coexist.
#[must_use]
pub fn key(audio_key: &str) -> String {
    format!("{audio_key}.toml")
}
/// Missing metadata means unity gain; other read and validation errors are reported.
/// # Errors
/// Reports unreadable or invalid sidecars.
pub fn read(path: &std::path::Path) -> Result<Option<String>, std::io::Error> {
    use std::io::Read;
    match std::fs::File::open(path) {
        Ok(file) => {
            let mut source = String::new();
            file.take(16 * 1024 + 1).read_to_string(&mut source)?;
            AudioMetadata::parse(&source).map_err(std::io::Error::other)?;
            Ok(Some(source))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn per_file_gain_supports_attenuation_boost_and_silence() {
        for gain in [0.0, 0.5, 1.0, 2.0] {
            assert_eq!(
                AudioMetadata::parse(&format!("gain = {gain:?}"))
                    .unwrap()
                    .gain,
                gain
            );
        }
        assert_eq!(AudioMetadata::parse("").unwrap(), AudioMetadata::default());
        for source in ["gain = -1.0", "gain = nan", "gain = inf", "volume = 0.5"] {
            assert!(AudioMetadata::parse(source).is_err(), "{source}");
        }
        assert_eq!(key("music/song.ogg"), "music/song.ogg.toml");
    }

    #[test]
    fn titles_are_optional_bounded_display_metadata() {
        assert_eq!(
            AudioMetadata::parse("title = 'Snake Dance'")
                .unwrap()
                .title
                .as_deref(),
            Some("Snake Dance")
        );
        for source in ["title = ''", "title = '   '", "title = \"a\\nb\""] {
            assert!(AudioMetadata::parse(source).is_err());
        }
    }

    #[test]
    fn optional_sidecars_only_ignore_missing_files() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("song.ogg.toml");
        assert!(read(&path).unwrap().is_none());
        std::fs::write(&path, "gain = 0.5").unwrap();
        assert_eq!(read(&path).unwrap().as_deref(), Some("gain = 0.5"));
        std::fs::write(&path, "gain = nan").unwrap();
        assert!(read(&path).is_err());
        std::fs::write(&path, " ".repeat(16 * 1024 + 1)).unwrap();
        assert!(read(&path).is_err());
    }
}
