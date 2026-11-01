//! One sidecar loader for bundled/custom music and sound effects.
use bevy::asset::{AssetPath, LoadContext, ReadAssetBytesError, io::AssetReaderError};
use nfm_content::audio_metadata::{self, AudioMetadata};

pub(super) async fn load(context: &mut LoadContext<'_>) -> Result<AudioMetadata, std::io::Error> {
    let path = AssetPath::from_path_buf(std::path::PathBuf::from(audio_metadata::key(
        &context.path().path().to_string_lossy(),
    )))
    .with_source(context.path().source().clone_owned());
    match context.read_asset_bytes(path).await {
        Ok(bytes) => {
            AudioMetadata::parse(std::str::from_utf8(&bytes).map_err(std::io::Error::other)?)
                .map_err(std::io::Error::other)
        }
        Err(ReadAssetBytesError::AssetReaderError(AssetReaderError::NotFound(_))) => {
            Ok(AudioMetadata::default())
        }
        Err(error) => Err(std::io::Error::other(error)),
    }
}
