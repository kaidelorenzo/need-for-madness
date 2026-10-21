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
/// # Errors
/// Reports unreadable or malformed saves; a missing save starts fresh.
pub fn load_progress(path: &Path) -> io::Result<Progress> {
    match std::fs::read_to_string(path) {
        Ok(text) => toml::from_str(&text).map_err(io::Error::other),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Progress::default()),
        Err(error) => Err(error),
    }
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
