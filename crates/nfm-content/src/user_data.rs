//! Platform-native save/content locations and atomic persistence.
use crate::campaign::Progress;
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
};
fn project() -> io::Result<directories::ProjectDirs> {
    directories::ProjectDirs::from("", "", "need-for-madness")
        .ok_or_else(|| io::Error::other("no user data directory available"))
}
/// # Errors
/// Returns an error if the operating system has no user data directory.
pub fn data_dir() -> io::Result<PathBuf> {
    Ok(project()?.data_local_dir().to_owned())
}
/// # Errors
/// Returns an error if the operating system has no user cache directory.
pub fn cache_dir() -> io::Result<PathBuf> {
    Ok(project()?.cache_dir().join("content"))
}
/// # Errors
/// Returns an error if no user data directory is available.
pub fn progress_path() -> io::Result<PathBuf> {
    Ok(data_dir()?.join("progress.toml"))
}
/// Load local saved data, atomically replacing corrupt/invalid files with blank ones.
/// Missing and blank files use the format's defaults.
/// # Errors
/// Reports filesystem read failures or failure to replace an invalid file.
pub fn load_saved<T: Default, E>(
    path: &Path,
    parse: impl FnOnce(&str) -> Result<T, E>,
) -> io::Result<T> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => Some(text),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(T::default()),
        Err(error) if error.kind() == io::ErrorKind::InvalidData => None,
        Err(error) => return Err(error),
    };
    if let Some(text) = text
        && let Ok(value) = parse(&text)
    {
        return Ok(value);
    }
    atomic_write(path, b"")?;
    Ok(T::default())
}
/// # Errors
/// Reports filesystem read or reset failures; missing/invalid saves start fresh.
pub fn load_progress(path: &Path) -> io::Result<Progress> {
    load_saved(path, Progress::parse)
}
/// # Errors
/// Reports serialization, filesystem, or atomic replacement failures.
pub fn save_progress(path: &Path, progress: &Progress) -> io::Result<()> {
    atomic_write(
        path,
        toml::to_string(progress)
            .map_err(io::Error::other)?
            .as_bytes(),
    )
}
/// # Errors
/// Reports missing parent paths or filesystem/atomic replacement failures.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("file needs parent directory"))?;
    std::fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|error| error.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_encoding_resets_but_filesystem_errors_do_not_delete_paths() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("save.toml");
        std::fs::write(&file, [0xff, 0xfe]).unwrap();
        assert_eq!(load_progress(&file).unwrap(), Progress::default());
        assert_eq!(std::fs::read(&file).unwrap(), Vec::<u8>::new());
        assert!(load_progress(directory.path()).is_err());
        assert!(directory.path().is_dir());
    }
}
