//! Native Bevy effect decoding, with the shared per-file gain sidecar.
use bevy::{
    asset::{AssetLoader, LoadContext, io::Reader},
    audio::{AudioSource, Decodable, Source},
    prelude::*,
};

#[derive(Asset, TypePath)]
pub(super) struct EffectAudio {
    source: AudioSource,
    gain: f32,
}
impl Decodable for EffectAudio {
    type Decoder = rodio::source::Amplify<<AudioSource as Decodable>::Decoder>;
    fn decoder(&self) -> Self::Decoder {
        self.source.decoder().amplify(self.gain)
    }
}

#[derive(Default, TypePath)]
pub(super) struct EffectLoader;
impl AssetLoader for EffectLoader {
    type Asset = EffectAudio;
    type Settings = ();
    type Error = std::io::Error;
    async fn load(
        &self,
        reader: &mut dyn Reader,
        (): &(),
        context: &mut LoadContext<'_>,
    ) -> Result<EffectAudio, Self::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        let metadata = super::metadata::load(context).await?;
        Ok(EffectAudio {
            source: AudioSource {
                bytes: bytes.into(),
            },
            gain: metadata.gain,
        })
    }
    fn extensions(&self) -> &[&str] {
        &["wav"]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::io::{
        AssetSourceBuilder,
        memory::{Dir, MemoryAssetReader},
    };
    use std::{
        path::Path,
        time::{Duration, Instant},
    };

    #[test]
    fn effects_share_optional_audio_sidecars_and_apply_gain_before_category_volume() {
        let root = Dir::default();
        let wav = include_bytes!("../../../../assets/sounds/powerup.wav");
        root.insert_asset(Path::new("quiet.wav"), wav.as_slice());
        root.insert_asset(Path::new("original.wav"), wav.as_slice());
        root.insert_asset_text(Path::new("quiet.wav.toml"), "gain = 0.25");
        let mut app = App::new();
        app.register_asset_source(
            "effects-test",
            AssetSourceBuilder::new(move || Box::new(MemoryAssetReader { root: root.clone() })),
        );
        app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()))
            .init_asset::<EffectAudio>()
            .init_asset_loader::<EffectLoader>();
        app.finish();
        app.cleanup();
        let server = app.world().resource::<AssetServer>();
        let quiet: Handle<EffectAudio> = server.load("effects-test://quiet.wav");
        let original: Handle<EffectAudio> = server.load("effects-test://original.wav");
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            app.update();
            let assets = app.world().resource::<Assets<EffectAudio>>();
            if let (Some(quiet), Some(original)) = (assets.get(&quiet), assets.get(&original)) {
                assert_eq!(quiet.gain, 0.25);
                assert_eq!(original.gain, 1.0);
                let samples = original
                    .decoder()
                    .zip(quiet.decoder())
                    .take(4096)
                    .collect::<Vec<_>>();
                assert!(samples.iter().any(|(sample, _)| sample.abs() > 0.01));
                assert!(
                    samples
                        .iter()
                        .all(|(source, scaled)| (source * 0.25 - scaled).abs() < f32::EPSILON)
                );
                break;
            }
            assert!(Instant::now() < deadline, "effects did not load");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}
