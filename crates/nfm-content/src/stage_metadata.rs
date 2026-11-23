//! Soundtrack and encounter metadata shared by filesystem, Bevy loading and lobby bundles.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StageMetadata {
    /// A bundled soundtrack number or a portable file key in the content root.
    pub music: Music,
    #[serde(default)]
    pub ai: crate::ai::TrackAi,
}
/// Explicit track music: a bundled song number or a user-supplied audio file.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum Music {
    Bundled(u8),
    File(String),
}
impl Music {
    /// # Errors
    /// Rejects invalid bundled numbers and nonportable/unsupported file keys.
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::Bundled(stage) if (1..=32).contains(stage) => Ok(()),
            Self::File(key) if crate::safe_asset_key(key) && supported_file(key) => Ok(()),
            _ => Err("music must be a bundled number 1..32 or a relative .mod, .wav, .ogg or .mp3 file key".into()),
        }
    }
}
pub const MAX_AUDIO_BYTES: usize = 16 * 1024 * 1024;
#[must_use]
pub fn supported_file(key: &str) -> bool {
    std::path::Path::new(key)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| matches!(ext, "mod" | "wav" | "ogg" | "mp3"))
}
/// Check transfer bounds before invoking an audio decoder.
/// # Errors
/// Rejects empty, oversized and unsupported files.
pub fn validate_audio(key: &str, bytes: &[u8]) -> Result<(), String> {
    if !supported_file(key) || bytes.is_empty() || bytes.len() > MAX_AUDIO_BYTES {
        return Err("music must be a nonempty supported audio file of at most 16 MiB".into());
    }
    Ok(())
}
/// Cheap discovery check; menu scanning must not read every song into memory.
/// # Errors
/// Reports unavailable, empty, oversized or unsupported files.
pub fn check_audio_file(path: &std::path::Path) -> Result<(), std::io::Error> {
    let metadata = std::fs::metadata(path)?;
    if !metadata.is_file()
        || metadata.len() == 0
        || metadata.len() > MAX_AUDIO_BYTES as u64
        || !supported_file(path.to_str().unwrap_or(""))
    {
        return Err(std::io::Error::other(
            "music must be a nonempty supported audio file of at most 16 MiB",
        ));
    }
    Ok(())
}
/// Read with a hard cap, even if the file grows after opening.
/// # Errors
/// Reports unreadable or oversized files.
pub fn read_audio(path: &std::path::Path) -> Result<Vec<u8>, std::io::Error> {
    use std::io::Read;
    check_audio_file(path)?;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take((MAX_AUDIO_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    validate_audio(path.to_str().unwrap_or(""), &bytes).map_err(std::io::Error::other)?;
    Ok(bytes)
}
impl StageMetadata {
    /// # Errors
    /// Rejects missing, unknown or invalid music selections.
    pub fn parse(source: &str) -> Result<Self, String> {
        let metadata: Self = toml::from_str(source).map_err(|error| error.to_string())?;
        metadata.music.validate()?;
        if !metadata.ai.valid() {
            return Err("invalid track AI roles, ambusher car key, or ambush locations".into());
        }
        Ok(metadata)
    }
}
/// Bundled metadata comes from the same sidecar format as custom stages.
#[must_use]
pub fn bundled(stage: u8) -> Option<StageMetadata> {
    let key = format!("stages/{stage}.toml");
    crate::bundled_sources()
        .find(|(path, _)| *path == key)
        .and_then(|(_, source)| StageMetadata::parse(source).ok())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metadata_requires_one_valid_explicit_song() {
        for source in [
            "",
            "music = 0",
            "music = 33",
            "music = '../song.ogg'",
            "music = '/song.ogg'",
            "music = 'song.exe'",
            "music = 8\nother = 1",
        ] {
            assert!(StageMetadata::parse(source).is_err(), "{source}");
        }
        assert_eq!(
            StageMetadata::parse("music = 8").unwrap().music,
            Music::Bundled(8)
        );
        for stage in 1..=32 {
            assert!(bundled(stage).is_some());
        }
    }
}
