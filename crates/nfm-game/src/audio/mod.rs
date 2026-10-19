//! Local soundtrack playback. No simulation resources, tick counters, or networking.
#![allow(clippy::needless_pass_by_value)]
mod bundled;
mod effects;
mod effects_bundled;
pub(super) use effects::{EffectsPlugin, EffectsSourcesPlugin};
mod tracker;
use crate::race::{Race, RacePhase, RaceSettings};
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
        root.insert_asset(Path::new("interface.mod"), bundled::MENU);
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
    track: Option<Track>,
    handle: Option<Handle<TrackerAudio>>,
    volume: f32,
    muted: bool,
    started: bool,
    failed: bool,
    stage_override: Option<u8>,
}
/// The original interface module stays continuous while browsing maps/cars.
/// [Java interface track](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/xtGraphics.java#L652).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Track {
    Menu,
    Stage(u8),
}
impl Track {
    fn path(self) -> String {
        match self {
            Self::Menu => "soundtrack://interface.mod".into(),
            Self::Stage(stage) => format!("soundtrack://stage{stage}.mod"),
        }
    }
}
#[derive(Component)]
struct MusicPlayer;
impl Plugin for MusicPlugin {
    fn build(&self, app: &mut App) {
        app.add_audio_source::<TrackerAudio>()
            .init_asset_loader::<TrackerLoader>();
        if self.settings.enabled {
            app.insert_resource(Soundtrack {
                track: None,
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
type MusicContext<'w> = (
    Option<Res<'w, Race>>,
    Option<Res<'w, RaceSettings>>,
    Option<Res<'w, State<RacePhase>>>,
);
fn start(
    mut commands: Commands,
    context: MusicContext,
    mut music: ResMut<Soundtrack>,
    assets: Res<Assets<TrackerAudio>>,
    server: Res<AssetServer>,
    players: Query<Entity, With<MusicPlayer>>,
) {
    let (race, settings, phase) = context;
    let desired = if race.is_some() {
        Track::Stage(stage_for(
            settings
                .as_ref()
                .map_or("practice", |settings| settings.options.stage.as_str()),
            music.stage_override,
        ))
    } else if phase.is_some_and(|phase| *phase.get() == RacePhase::Menu) {
        Track::Menu
    } else {
        // Hold the menu loop through the grid descent and asynchronous loading.
        // Configured launches have no existing voice to keep playing here.
        return;
    };
    if music.track != Some(desired) {
        music.track = Some(desired);
        music.handle = Some(server.load(desired.path()));
        music.started = false;
        music.failed = false;
    }
    if music.started || music.failed {
        return;
    }
    let Some(handle) = &music.handle else {
        return;
    };
    if let Some(bevy::asset::LoadState::Failed(error)) = server.get_load_state(handle.id()) {
        warn!(%error, "soundtrack failed to load; retaining any current music");
        music.failed = true;
        return;
    }
    if !assets.contains(handle) {
        return;
    }
    // Replace only after decoding finishes; never overlap menu and race voices.
    for player in &players {
        commands.entity(player).despawn();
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
    info!(track = ?music.track, "original soundtrack started");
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
                track: None,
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
    #[test]
    fn menu_loop_survives_loading_and_is_replaced_by_one_muted_race_voice() {
        use std::time::{Duration, Instant};
        let mut app = App::new();
        app.add_plugins(MusicSourcesPlugin)
            .add_plugins((
                MinimalPlugins,
                bevy::asset::AssetPlugin::default(),
                bevy::state::app::StatesPlugin,
            ))
            .init_asset::<TrackerAudio>()
            .init_asset_loader::<TrackerLoader>()
            .insert_state(RacePhase::Menu)
            .insert_resource(Soundtrack {
                track: None,
                handle: None,
                volume: 0.6,
                muted: true,
                started: false,
                failed: false,
                stage_override: None,
            })
            .add_systems(Update, start);
        app.finish();
        app.cleanup();
        let deadline = Instant::now() + Duration::from_secs(30);
        while !app.world().resource::<Soundtrack>().started {
            app.update();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        let menu = app
            .world_mut()
            .query_filtered::<Entity, With<MusicPlayer>>()
            .single(app.world())
            .unwrap();
        for _ in 0..10 {
            app.update();
        }
        assert_eq!(
            app.world_mut()
                .query_filtered::<Entity, With<MusicPlayer>>()
                .single(app.world())
                .unwrap(),
            menu
        );
        app.world_mut()
            .resource_mut::<NextState<RacePhase>>()
            .set(RacePhase::Loading);
        app.update();
        assert!(
            app.world().get_entity(menu).is_ok(),
            "menu song survives asset loading"
        );
        let definition = std::sync::Arc::new(nfm_sim::definition::RaceDefinition::practice(
            nfm_sim::roster::PlayerCount::default(),
        ));
        let simulation = nfm_sim::race::Simulation::from_definition(&definition);
        let snapshot = simulation.snapshot();
        app.insert_resource(Race {
            mode: crate::race::Mode::Offline(Box::new(simulation)),
            current: snapshot.clone(),
            previous: snapshot,
            definition,
            error: None,
            start: crate::race::StartSequence::Running,
        });
        app.update();
        while !app.world().resource::<Soundtrack>().started {
            app.update();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(app.world().get_entity(menu).is_err());
        let (race, playback) = app
            .world_mut()
            .query_filtered::<(Entity, &PlaybackSettings), With<MusicPlayer>>()
            .single(app.world())
            .unwrap();
        assert_ne!(race, menu);
        assert!(playback.muted);
        assert_eq!(
            app.world().resource::<Soundtrack>().track,
            Some(Track::Stage(1))
        );
    }
}
