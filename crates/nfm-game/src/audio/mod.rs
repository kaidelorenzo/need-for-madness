//! Local soundtrack playback. No simulation resources, tick counters, or networking.
#![allow(clippy::needless_pass_by_value)]
mod bundled;
mod effects;
mod effects_bundled;
pub(super) use effects::{EffectsPlugin, EffectsSourcesPlugin};
mod tracker;
use crate::race::Race;
use bevy::{
    asset::{
        AssetLoader, LoadContext,
        io::{
            AssetSourceBuilder, Reader,
            memory::{Dir, MemoryAssetReader},
        },
    },
    audio::{AddAudioSource, AudioSinkPlayback, Volume},
    prelude::*,
};
use nfm_config::Music;
use std::path::Path;
use tracker::TrackerAudio;

/// Register before `AssetPlugin`, independently of replacement model/stage directories.
pub(super) struct MusicSourcesPlugin;
impl Plugin for MusicSourcesPlugin {
    fn build(&self, app: &mut App) {
        let root = Dir::default();
        for (index, &bytes) in bundled::TRACKS.iter().enumerate() {
            root.insert_asset(Path::new(&format!("stage{}.mod", index + 1)), bytes);
        }
        app.register_asset_source(
            "soundtrack",
            AssetSourceBuilder::new(move || Box::new(MemoryAssetReader { root: root.clone() })),
        );
    }
}
pub(super) struct MusicPlugin {
    settings: Music,
}
impl MusicPlugin {
    pub fn new(settings: Music) -> Self {
        Self { settings }
    }
}
#[derive(Resource)]
struct Soundtrack {
    handle: Option<Handle<TrackerAudio>>,
    volume: f32,
    muted: bool,
    started: bool,
    failed: bool,
    stage_override: Option<u8>,
}
#[derive(Component)]
struct MusicPlayer;
impl Plugin for MusicPlugin {
    fn build(&self, app: &mut App) {
        app.add_audio_source::<TrackerAudio>()
            .init_asset_loader::<TrackerLoader>();
        if self.settings.enabled {
            app.insert_resource(Soundtrack {
                handle: None,
                volume: self.settings.volume,
                muted: false,
                started: false,
                failed: false,
                stage_override: self.settings.stage,
            })
            .add_systems(Update, (start, mute).chain());
        }
    }
}
#[derive(Default, TypePath)]
struct TrackerLoader;
impl AssetLoader for TrackerLoader {
    type Asset = TrackerAudio;
    type Settings = ();
    type Error = tracker::Error;
    async fn load(
        &self,
        reader: &mut dyn Reader,
        (): &(),
        _: &mut LoadContext<'_>,
    ) -> Result<TrackerAudio, Self::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        // CPU work stays off both the asset I/O executor and the game frame loop.
        bevy::tasks::AsyncComputeTaskPool::get()
            .spawn(async move { tracker::render(&bytes) })
            .await
    }
    fn extensions(&self) -> &[&str] {
        &["mod"]
    }
}
fn start(
    mut commands: Commands,
    race: Option<Res<Race>>,
    settings: Option<Res<crate::race::RaceSettings>>,
    mut music: ResMut<Soundtrack>,
    assets: Res<Assets<TrackerAudio>>,
    server: Res<AssetServer>,
) {
    if music.started || music.failed {
        return;
    }
    if race.is_none() {
        return;
    }
    if music.handle.is_none() {
        let stage = stage_for(
            settings
                .as_ref()
                .map_or("practice", |settings| settings.options.stage.as_str()),
            music.stage_override,
        );
        music.handle = Some(server.load(format!("soundtrack://stage{stage}.mod")));
    }
    let Some(handle) = &music.handle else {
        return;
    };
    if let Some(bevy::asset::LoadState::Failed(error)) = server.get_load_state(handle.id()) {
        warn!(%error, "soundtrack failed to load; continuing race without music");
        music.failed = true;
        return;
    }
    if !assets.contains(handle) {
        return;
    }
    commands.spawn((
        MusicPlayer,
        AudioPlayer(handle.clone()),
        PlaybackSettings {
            volume: Volume::Linear(music.volume),
            muted: music.muted,
            ..PlaybackSettings::ONCE
        },
    ));
    music.started = true;
    info!("original stage soundtrack started");
}
fn stage_for(stage: &str, stage_override: Option<u8>) -> u8 {
    stage_override
        .or_else(|| stage.parse().ok().filter(|n| (1..=32).contains(n)))
        .unwrap_or(1)
}
fn mute(
    keys: Res<ButtonInput<KeyCode>>,
    mut music: ResMut<Soundtrack>,
    mut players: Query<(Option<&mut AudioSink>, &mut PlaybackSettings), With<MusicPlayer>>,
) {
    if keys.just_pressed(KeyCode::KeyM) {
        music.muted = !music.muted;
        for (sink, mut settings) in &mut players {
            // Also cover the frame before Bevy attaches an AudioSink.
            settings.muted = music.muted;
            if let Some(mut sink) = sink {
                if music.muted {
                    sink.mute();
                } else {
                    sink.unmute();
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selection_defaults_and_custom_stage_override() {
        assert_eq!(stage_for("8", None), 8);
        assert_eq!(stage_for("practice", None), 1);
        assert_eq!(stage_for("custom.txt", Some(12)), 12);
    }

    #[test]
    fn mute_before_the_audio_sink_exists_is_retained() {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(Soundtrack {
                handle: None,
                volume: 0.6,
                muted: false,
                started: true,
                failed: false,
                stage_override: None,
            })
            .add_systems(Update, mute);
        let player = app
            .world_mut()
            .spawn((MusicPlayer, PlaybackSettings::ONCE))
            .id();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyM);
        app.update();
        assert!(app.world().get::<PlaybackSettings>(player).unwrap().muted);
        assert!(app.world().resource::<Soundtrack>().muted);
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(KeyCode::KeyM);
        app.update();
        assert!(!app.world().get::<PlaybackSettings>(player).unwrap().muted);
    }
}
