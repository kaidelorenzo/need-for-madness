//! Local soundtrack playback. No simulation resources, tick counters, or networking.
#![allow(clippy::needless_pass_by_value)]
mod bundled;
mod effects;
mod effects_bundled;
pub(super) use effects::{EffectsPlugin, EffectsSourcesPlugin};
mod effect_asset;
#[cfg(test)]
mod gain_tests;
mod metadata;
mod now_playing;
mod output;
pub(crate) use now_playing::spawn as spawn_now_playing;
pub(super) use output::OutputPlugin;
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
    audio::{AudioSinkPlayback, Volume},
    prelude::*,
};
use nfm_config::{MenuTrack, Music};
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
        root.insert_asset(Path::new("cars.mod"), bundled::CARS);
        root.insert_asset(Path::new("stages.mod"), bundled::STAGES);
        root.insert_asset(Path::new("nfm2-menu.mod"), bundled::NFM2_MENU);
        root.insert_asset(Path::new("nfm2-cars.mod"), bundled::NFM2_CARS);
        root.insert_asset(Path::new("nfm2-stages.mod"), bundled::NFM2_STAGES);
        for &(file, source) in bundled::SIDECARS {
            root.insert_asset_text(Path::new(file), source);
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
pub(crate) struct StageSong(pub crate::content::StageMusic);

/// Local menu cue: prepare this stage while browsing, then play it on Start.
#[derive(Resource)]
pub(crate) struct MenuMusic {
    pub stage: String,
    pub starting: bool,
}
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct PlaybackUpdate;

#[derive(Resource)]
struct Soundtrack {
    track: Option<Track>,
    handle: Option<Handle<TrackerAudio>>,
    volume: f32,
    muted: bool,
    started: bool,
    failed: bool,
    stage_override: Option<u8>,
    prepared: Option<(Track, Handle<TrackerAudio>)>,
    menu_tracks: [MenuTrack; 3],
    // Keep the configured menu themes decoded across races. Releasing the
    // buffers at handoff can stall the app thread while its heap grows.
    menu_handles: Vec<(MenuTrack, Handle<TrackerAudio>)>,
}
/// Local screen context, independent of preview loading and race simulation.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum MenuTheme {
    #[default]
    Home,
    Tracks,
    Cars,
}
/// Original menu modules, selected by the active screen.
/// [Java interface track](https://github.com/catb0t/need-for-madness-source/blob/f0874f99c6630085da1d57a51874f68a712a8908/xtGraphics.java#L652).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Track {
    Menu(MenuTrack),
    Stage(u8),
    File(bevy::asset::AssetPath<'static>),
}
impl Track {
    fn path(&self) -> bevy::asset::AssetPath<'static> {
        match self {
            Self::Menu(MenuTrack::Interface) => "soundtrack://interface.mod".into(),
            Self::Menu(MenuTrack::Nfm1Stages) => "soundtrack://stages.mod".into(),
            Self::Menu(MenuTrack::Nfm1Cars) => "soundtrack://cars.mod".into(),
            Self::Menu(MenuTrack::Nfm2Menu) => "soundtrack://nfm2-menu.mod".into(),
            Self::Menu(MenuTrack::Nfm2Stages) => "soundtrack://nfm2-stages.mod".into(),
            Self::Menu(MenuTrack::Nfm2Cars) => "soundtrack://nfm2-cars.mod".into(),
            Self::Stage(stage) => format!("soundtrack://stage{stage}.mod").into(),
            Self::File(path) => path.clone(),
        }
    }
}
#[derive(Component)]
struct MusicPlayer {
    gain: f32,
}
impl Plugin for MusicPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<crate::input::ControllerInput>()
            .init_asset::<TrackerAudio>()
            .init_asset_loader::<TrackerLoader>();
        app.insert_resource(Soundtrack {
            track: None,
            handle: None,
            volume: if self.settings.enabled {
                self.settings.volume
            } else {
                0.0
            },
            muted: false,
            started: false,
            failed: false,
            stage_override: self.settings.stage,
            prepared: None,
            menu_handles: Vec::new(),
            menu_tracks: [
                self.settings.main_menu,
                self.settings.stage_selection,
                self.settings.car_selection,
            ],
        })
        .add_systems(
            Update,
            (levels, start.after(crate::menu::MusicCue), mute, pause)
                .chain()
                .in_set(PlaybackUpdate),
        )
        .add_systems(
            Update,
            (now_playing::update, now_playing::status).after(PlaybackUpdate),
        );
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
        context: &mut LoadContext<'_>,
    ) -> Result<TrackerAudio, Self::Error> {
        let mut bytes = Vec::new();
        let mut limited = bevy::asset::AsyncReadExt::take(
            reader,
            (nfm_content::stage_metadata::MAX_AUDIO_BYTES + 1) as u64,
        );
        bevy::asset::AsyncReadExt::read_to_end(&mut limited, &mut bytes).await?;
        if bytes.len() > nfm_content::stage_metadata::MAX_AUDIO_BYTES {
            return Err(std::io::Error::other("music exceeds 16 MiB").into());
        }
        let is_mod = context
            .path()
            .path()
            .extension()
            .is_some_and(|extension| extension == "mod");
        let metadata = metadata::load(context).await?;
        // CPU work stays off both the asset I/O executor and the game frame loop.
        bevy::tasks::AsyncComputeTaskPool::get()
            .spawn(async move {
                let mut audio = tracker::decode(bytes, is_mod)?;
                audio.gain = metadata.gain;
                audio.title = metadata.title.or(audio.title);
                Ok(audio)
            })
            .await
    }
    fn extensions(&self) -> &[&str] {
        &["mod", "wav", "ogg", "mp3"]
    }
}
type MusicContext<'w> = (
    Option<Res<'w, Race>>,
    Option<Res<'w, RaceSettings>>,
    Option<Res<'w, State<RacePhase>>>,
    Option<Res<'w, MenuMusic>>,
    Option<Res<'w, MenuTheme>>,
    Option<Res<'w, StageSong>>,
);
fn start(
    mut commands: Commands,
    context: MusicContext,
    mut music: ResMut<Soundtrack>,
    assets: Res<Assets<TrackerAudio>>,
    server: Res<AssetServer>,
    players: Query<Entity, With<MusicPlayer>>,
) {
    let (race, settings, phase, menu, theme, song) = context;
    let in_menu = phase
        .as_ref()
        .is_some_and(|phase| *phase.get() == RacePhase::Menu);
    if in_menu {
        // Decode destination themes while browsing, so selecting a screen can
        // start its music in the input frame rather than after the camera trip.
        for track in music.menu_tracks {
            if !music
                .menu_handles
                .iter()
                .any(|(loaded, _)| *loaded == track)
            {
                music
                    .menu_handles
                    .push((track, server.load(Track::Menu(track).path())));
            }
        }
    }
    let menu_track = menu
        .as_ref()
        .and_then(|menu| stage_track(&menu.stage, music.stage_override, song.as_deref()));
    let race_track = stage_track(
        settings
            .as_ref()
            .map_or("practice", |settings| settings.options.stage.as_str()),
        music.stage_override,
        song.as_deref(),
    );
    if let Some(track) = menu_track.as_ref()
        && music
            .prepared
            .as_ref()
            .is_none_or(|(prepared, _)| prepared != track)
    {
        music.prepared = Some((track.clone(), server.load(track.path())));
    }
    let desired = if race.is_some() {
        let Some(track) = race_track else {
            return;
        };
        track
    } else if menu.as_ref().is_some_and(|menu| menu.starting) {
        let Some(track) = menu_track else {
            return;
        };
        track
    } else if in_menu {
        let index = match theme.map_or(MenuTheme::Home, |theme| *theme) {
            MenuTheme::Home => 0,
            MenuTheme::Tracks => 1,
            MenuTheme::Cars => 2,
        };
        Track::Menu(music.menu_tracks[index])
    } else {
        // Configured launches wait for their selected stage to become known.
        return;
    };
    let changed = music.track.as_ref() != Some(&desired);
    if changed {
        music.track = Some(desired.clone());
        music.handle = Some(match &music.prepared {
            Some((track, handle)) if desired == *track => handle.clone(),
            _ => music
                .menu_handles
                .iter()
                .find(|(track, _)| desired == Track::Menu(*track))
                .map_or_else(|| server.load(desired.path()), |(_, handle)| handle.clone()),
        });
        // Every navigation cue ends the previous song in the input frame.
        // If decoding is still pending, wait silently instead of carrying the
        // previous screen's theme through the transition.
        for player in &players {
            commands.entity(player).despawn();
        }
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
        warn!(%error, "soundtrack failed to load");
        music.failed = true;
        return;
    }
    let Some(audio) = assets.get(handle) else {
        return;
    };
    commands.spawn((
        MusicPlayer { gain: audio.gain },
        AudioPlayer(handle.clone()),
        PlaybackSettings {
            volume: Volume::Linear(music.volume * audio.gain),
            muted: music.muted,
            ..PlaybackSettings::ONCE
        },
    ));
    music.started = true;
    info!(track = ?music.track, "soundtrack started");
}
fn stage_track(stage: &str, stage_override: Option<u8>, song: Option<&StageSong>) -> Option<Track> {
    if let Some(song) = stage_override {
        return Some(Track::Stage(song));
    }
    song.map(|song| match &song.0 {
        crate::content::StageMusic::Bundled(song) => Track::Stage(*song),
        crate::content::StageMusic::File(path) => Track::File(path.clone()),
    })
    .or_else(|| stage_for(stage, None).map(Track::Stage))
}
fn stage_for(stage: &str, stage_override: Option<u8>) -> Option<u8> {
    stage_override.or_else(|| {
        if stage == "practice" {
            return nfm_content::stage_metadata::bundled(1).and_then(|metadata| {
                match metadata.music {
                    nfm_content::stage_metadata::Music::Bundled(song) => Some(song),
                    nfm_content::stage_metadata::Music::File(_) => None,
                }
            });
        }
        stage
            .parse()
            .ok()
            .and_then(nfm_content::stage_metadata::bundled)
            .and_then(|metadata| match metadata.music {
                nfm_content::stage_metadata::Music::Bundled(song) => Some(song),
                nfm_content::stage_metadata::Music::File(_) => None,
            })
    })
}
fn levels(
    values: Option<Res<crate::menu::settings::Values>>,
    mut music: ResMut<Soundtrack>,
    mut players: Query<(&MusicPlayer, Option<&mut AudioSink>, &mut PlaybackSettings)>,
) {
    let Some(values) = values else {
        return;
    };
    if music.volume.to_bits() == values.music_volume().to_bits() {
        return;
    }
    music.volume = values.music_volume();
    for (player, sink, mut settings) in &mut players {
        settings.volume = Volume::Linear(music.volume * player.gain);
        if let Some(mut sink) = sink {
            sink.set_volume(settings.volume);
        }
    }
}
fn mute(
    keys: Res<ButtonInput<KeyCode>>,
    controller: Res<crate::input::ControllerInput>,
    mut music: ResMut<Soundtrack>,
    menu: Option<Res<crate::menu::Page>>,
    mut players: Query<(Option<&mut AudioSink>, &mut PlaybackSettings), With<MusicPlayer>>,
) {
    if menu.is_none()
        && (keys.just_pressed(KeyCode::KeyM)
            || controller.just_pressed_action(crate::input::PromptAction::Music))
    {
        music.muted = !music.muted;
        for (sink, mut settings) in &mut players {
            // Also cover the frame before the output system attaches an AudioSink.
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
// Cover both an attached sink and deferred creation of that sink.
fn pause(
    ui: Option<Res<crate::race::RaceUi>>,
    mut players: Query<(Option<&mut AudioSink>, &mut PlaybackSettings), With<MusicPlayer>>,
) {
    let paused = ui.is_some_and(|ui| ui.is_open());
    for (sink, mut settings) in &mut players {
        if settings.paused != paused {
            settings.paused = paused;
        }
        if let Some(sink) = sink {
            if paused && !sink.is_paused() {
                sink.pause();
            } else if !paused && sink.is_paused() {
                sink.play();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pause_menu_pauses_and_resumes_existing_and_deferred_music_without_restarting() {
        let mut app = App::new();
        app.init_resource::<crate::race::RaceUi>()
            .add_systems(Update, pause);
        let (player, _output) = rodio::Player::new();
        let playing = app
            .world_mut()
            .spawn((
                MusicPlayer { gain: 1.0 },
                PlaybackSettings::ONCE,
                AudioSink::new(player),
            ))
            .id();
        let deferred = app
            .world_mut()
            .spawn((MusicPlayer { gain: 1.0 }, PlaybackSettings::ONCE))
            .id();
        for page in [
            crate::race::PausePage::Menu,
            crate::race::PausePage::Controls,
            crate::race::PausePage::Closed,
        ] {
            app.world_mut().resource_mut::<crate::race::RaceUi>().page = page;
            app.update();
            let paused = page != crate::race::PausePage::Closed;
            assert_eq!(
                app.world().get::<AudioSink>(playing).unwrap().is_paused(),
                paused
            );
            for entity in [playing, deferred] {
                assert_eq!(
                    app.world().get::<PlaybackSettings>(entity).unwrap().paused,
                    paused
                );
            }
        }
    }
    #[test]
    fn selection_defaults_and_custom_stage_override() {
        assert_eq!(stage_for("custom.txt", None), None);
        assert_eq!(stage_for("8", None), Some(8));
        assert_eq!(stage_for("practice", None), Some(1));
        assert_eq!(stage_for("custom.txt", Some(12)), Some(12));
    }

    #[test]
    fn mute_before_the_audio_sink_exists_is_retained() {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<crate::input::ControllerInput>()
            .insert_resource(Soundtrack {
                track: None,
                handle: None,
                volume: 0.6,
                muted: false,
                started: true,
                failed: false,
                stage_override: None,
                prepared: None,
                menu_handles: Vec::new(),
                menu_tracks: [
                    MenuTrack::Interface,
                    MenuTrack::Nfm2Stages,
                    MenuTrack::Nfm2Cars,
                ],
            })
            .add_systems(Update, mute);
        let player = app
            .world_mut()
            .spawn((MusicPlayer { gain: 1.0 }, PlaybackSettings::ONCE))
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
    pub(super) fn menu_music_app() -> App {
        use std::time::{Duration, Instant};
        let mut app = App::new();
        let recordings = Dir::default();
        recordings.insert_asset(
            Path::new("song.wav"),
            include_bytes!("../../../../assets/sounds/powerup.wav").as_slice(),
        );
        recordings.insert_asset(
            Path::new("song.wav.toml"),
            b"gain = 0.5\ntitle = 'Custom Song'".as_slice(),
        );
        recordings.insert_asset(Path::new("song.mod"), bundled::TRACKS[0]);
        app.register_asset_source(
            "test-music",
            AssetSourceBuilder::new(move || {
                Box::new(MemoryAssetReader {
                    root: recordings.clone(),
                })
            }),
        );
        app.add_plugins(MusicSourcesPlugin)
            .add_plugins((
                MinimalPlugins,
                bevy::asset::AssetPlugin::default(),
                bevy::state::app::StatesPlugin,
            ))
            .init_asset::<TrackerAudio>()
            .init_asset_loader::<TrackerLoader>()
            .init_asset::<bevy::audio::AudioSource>()
            .init_asset_loader::<bevy::audio::AudioLoader>()
            .insert_state(RacePhase::Menu)
            .insert_resource(Soundtrack {
                track: None,
                handle: None,
                volume: 0.6,
                muted: true,
                started: false,
                failed: false,
                stage_override: None,
                prepared: None,
                menu_handles: Vec::new(),
                menu_tracks: [
                    MenuTrack::Interface,
                    MenuTrack::Nfm2Stages,
                    MenuTrack::Nfm2Cars,
                ],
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
        app
    }

    #[test]
    fn now_playing_follows_playback_titles_custom_files_and_mute() {
        use bevy::ecs::system::RunSystemOnce;
        use std::time::{Duration, Instant};
        fn label(app: &mut App) -> (String, Visibility) {
            let (text, visibility) = app
                .world_mut()
                .query_filtered::<(&Text, &Visibility), With<now_playing::Label>>()
                .single(app.world())
                .unwrap();
            (text.0.clone(), *visibility)
        }
        fn playing(app: &mut App) {
            let deadline = Instant::now() + Duration::from_secs(30);
            app.update();
            while !app.world().resource::<Soundtrack>().started {
                app.update();
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        let mut app = menu_music_app();
        app.world_mut()
            .run_system_once(crate::display::status_hud)
            .unwrap();
        app.add_systems(Update, now_playing::update.after(start));
        app.update();
        assert_eq!(
            label(&mut app),
            ("Now playing: arcane (muted)".into(), Visibility::Inherited)
        );
        app.world_mut().resource_mut::<Soundtrack>().muted = false;
        app.update();
        assert_eq!(label(&mut app).0, "Now playing: arcane");
        app.insert_resource(MenuTheme::Cars);
        playing(&mut app);
        assert_eq!(label(&mut app).0, "Now playing: Select YO Caar");
        app.insert_resource(StageSong(crate::content::StageMusic::File(
            "test-music://song.wav".into(),
        )));
        app.insert_resource(MenuMusic {
            stage: "1".into(),
            starting: true,
        });
        playing(&mut app);
        assert_eq!(label(&mut app).0, "Now playing: Custom Song");
        app.world_mut().resource_mut::<Soundtrack>().volume = 0.0;
        app.update();
        assert_eq!(label(&mut app).0, "Now playing: Custom Song (muted)");
        app.world_mut().resource_mut::<Soundtrack>().started = false;
        app.world_mut()
            .run_system_once(now_playing::update)
            .unwrap();
        assert_eq!(label(&mut app), (String::new(), Visibility::Hidden));
    }

    #[test]
    fn selection_screens_replace_music_without_overlap_or_restarting_on_every_frame() {
        use std::time::{Duration, Instant};
        let mut app = menu_music_app();
        let deadline = Instant::now() + Duration::from_secs(30);
        while !app
            .world()
            .resource::<Soundtrack>()
            .menu_handles
            .iter()
            .all(|(_, handle)| {
                app.world()
                    .resource::<Assets<TrackerAudio>>()
                    .contains(handle)
            })
        {
            app.update();
            assert!(Instant::now() < deadline, "menu themes did not preload");
            std::thread::sleep(Duration::from_millis(1));
        }
        for (theme, track) in [
            (MenuTheme::Tracks, MenuTrack::Nfm2Stages),
            (MenuTheme::Cars, MenuTrack::Nfm2Cars),
            (MenuTheme::Home, MenuTrack::Interface),
        ] {
            let previous = app
                .world_mut()
                .query_filtered::<Entity, With<MusicPlayer>>()
                .single(app.world())
                .unwrap();
            app.insert_resource(theme);
            app.update();
            assert!(
                app.world().get_entity(previous).is_err(),
                "the old song must stop on the navigation frame"
            );
            assert!(
                app.world().resource::<Soundtrack>().started,
                "a preloaded destination must start on the navigation frame"
            );
            assert_eq!(
                app.world().resource::<Soundtrack>().track,
                Some(Track::Menu(track))
            );
            let player = app
                .world_mut()
                .query_filtered::<Entity, With<MusicPlayer>>()
                .single(app.world())
                .unwrap();
            assert!(app.world().get::<PlaybackSettings>(player).unwrap().muted);
            app.update();
            assert!(app.world().get_entity(player).is_ok());
        }
    }

    #[test]
    fn a_pending_destination_stops_the_previous_song_on_the_navigation_frame() {
        use std::time::{Duration, Instant};
        let mut app = menu_music_app();
        let previous = app
            .world_mut()
            .query_filtered::<Entity, With<MusicPlayer>>()
            .single(app.world())
            .unwrap();
        let handle = app
            .world()
            .resource::<Soundtrack>()
            .menu_handles
            .iter()
            .find(|(track, _)| *track == MenuTrack::Nfm2Cars)
            .unwrap()
            .1
            .clone();
        let deadline = Instant::now() + Duration::from_secs(30);
        while !app
            .world()
            .resource::<Assets<TrackerAudio>>()
            .contains(&handle)
        {
            app.update();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        // Keep the actual decoded PCM, but make it unavailable to playback until
        // the next update. This tests readiness independently of worker timing.
        let audio = app
            .world_mut()
            .resource_mut::<Assets<TrackerAudio>>()
            .remove(handle.id())
            .unwrap();
        app.insert_resource(MenuTheme::Cars);
        app.update();
        assert!(app.world().get_entity(previous).is_err());
        assert!(!app.world().resource::<Soundtrack>().started);
        app.world_mut()
            .resource_mut::<Assets<TrackerAudio>>()
            .insert(handle.id(), audio)
            .unwrap();
        app.update();
        assert!(app.world().resource::<Soundtrack>().started);
        assert_eq!(
            app.world_mut()
                .query_filtered::<Entity, With<MusicPlayer>>()
                .iter(app.world())
                .count(),
            1
        );
    }

    #[test]
    fn screens_using_the_same_configured_song_keep_the_existing_voice() {
        let mut app = menu_music_app();
        let player = app
            .world_mut()
            .query_filtered::<Entity, With<MusicPlayer>>()
            .single(app.world())
            .unwrap();
        app.world_mut().resource_mut::<Soundtrack>().menu_tracks = [MenuTrack::Interface; 3];
        for theme in [MenuTheme::Tracks, MenuTheme::Cars, MenuTheme::Home] {
            app.insert_resource(theme);
            app.update();
            assert_eq!(
                app.world().resource::<Soundtrack>().track,
                Some(Track::Menu(MenuTrack::Interface))
            );
            assert!(app.world().get_entity(player).is_ok());
        }
        app.world_mut().resource_mut::<Soundtrack>().menu_tracks[2] = MenuTrack::Nfm1Cars;
        app.insert_resource(MenuTheme::Cars);
        app.update();
        assert_eq!(
            app.world().resource::<Soundtrack>().track,
            Some(Track::Menu(MenuTrack::Nfm1Cars))
        );
    }

    #[test]
    fn custom_file_music_loads_and_starts_through_the_typed_asset_loader() {
        use bevy::ecs::system::RunSystemOnce;
        use std::time::{Duration, Instant};
        let mut app = menu_music_app();
        for (path, gain) in [
            ("test-music://song.wav", 0.5),
            ("test-music://song.mod", 1.0),
        ] {
            app.insert_resource(MenuMusic {
                stage: "tracks/custom.txt".into(),
                starting: true,
            });
            app.insert_resource(StageSong(crate::content::StageMusic::File(path.into())));
            let deadline = Instant::now() + Duration::from_secs(30);
            loop {
                app.update();
                let music = app.world().resource::<Soundtrack>();
                assert!(!music.failed, "custom track failed: {path}");
                if music.started {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "custom track did not start: {path}"
                );
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(
                app.world().resource::<Soundtrack>().track,
                Some(Track::File(path.into()))
            );
            if path == "test-music://song.wav" {
                let music = app.world().resource::<Soundtrack>();
                let audio = app
                    .world()
                    .resource::<Assets<TrackerAudio>>()
                    .get(music.handle.as_ref().unwrap())
                    .unwrap();
                assert_eq!(audio.title.as_deref(), Some("Custom Song"));
            }
            let world = app.world_mut();
            let (player, playback) = world
                .query::<(&MusicPlayer, &PlaybackSettings)>()
                .single(world)
                .unwrap();
            assert_eq!(player.gain, gain);
            assert_eq!(playback.volume, Volume::Linear(0.6 * gain));
            // Updating user volume must retain this file's adjustment.
            let mut preferences =
                crate::menu::settings::Values::new(nfm_config::Settings::default());
            preferences.music.volume = 0.4;
            world.insert_resource(preferences);
            world.run_system_once(levels).unwrap();
            let playback = world
                .query_filtered::<&PlaybackSettings, With<MusicPlayer>>()
                .single(world)
                .unwrap();
            assert_eq!(playback.volume, Volume::Linear(0.4 * gain));
            world.resource_mut::<Soundtrack>().volume = 0.6;
        }
    }

    #[test]
    fn custom_stage_uses_metadata_song_and_honors_local_override() {
        let mut app = menu_music_app();
        app.insert_resource(MenuMusic {
            stage: "tracks/custom.txt".into(),
            starting: true,
        });
        app.insert_resource(StageSong(crate::content::StageMusic::Bundled(8)));
        app.update();
        assert_eq!(
            app.world().resource::<Soundtrack>().track,
            Some(Track::Stage(8))
        );
        app.world_mut().resource_mut::<Soundtrack>().stage_override = Some(12);
        app.update();
        assert_eq!(
            app.world().resource::<Soundtrack>().track,
            Some(Track::Stage(12))
        );
    }

    fn cached_menu_themes(app: &App) -> Vec<(MenuTrack, AssetId<TrackerAudio>)> {
        app.world()
            .resource::<Soundtrack>()
            .menu_handles
            .iter()
            .map(|(track, handle)| (*track, handle.id()))
            .collect::<Vec<_>>()
    }

    fn enter_music_test_race(app: &mut App) {
        let definition = std::sync::Arc::new(nfm_sim::definition::RaceDefinition::practice(
            nfm_sim::roster::PlayerCount::default(),
        ));
        let simulation = nfm_sim::race::Simulation::from_definition(&definition);
        let snapshot = simulation.snapshot();
        app.insert_resource(RaceSettings {
            options: nfm_content::RaceOptions {
                stage: "2".into(),
                ..default()
            },
            humans: nfm_sim::roster::PlayerCount::default(),
        })
        .insert_resource(Race {
            mode: crate::race::Mode::offline(simulation),
            current: snapshot.clone(),
            previous: snapshot,
            definition,
            error: None,
            start: crate::race::StartSequence::Running,
        });
        app.world_mut().remove_resource::<MenuMusic>();
        app.update();
    }

    #[test]
    fn race_handoff_keeps_menu_themes_and_uses_the_preloaded_stage_track() {
        use std::time::{Duration, Instant};
        let mut app = menu_music_app();
        let deadline = Instant::now() + Duration::from_secs(30);
        let menu_themes = cached_menu_themes(&app);
        assert_eq!(menu_themes.len(), 3);
        let menu = app
            .world_mut()
            .query_filtered::<Entity, With<MusicPlayer>>()
            .single(app.world())
            .unwrap();
        app.insert_resource(MenuMusic {
            stage: "2".into(),
            starting: false,
        });
        app.update();
        let prepared = app
            .world()
            .resource::<Soundtrack>()
            .prepared
            .as_ref()
            .unwrap()
            .1
            .clone();
        while !app
            .world()
            .resource::<Assets<TrackerAudio>>()
            .contains(&prepared)
        {
            app.update();
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(
            app.world().get_entity(menu).is_ok(),
            "browsing keeps the current menu theme"
        );
        app.world_mut().resource_mut::<MenuMusic>().starting = true;
        app.update();
        assert!(!app.world().contains_resource::<Race>());
        assert!(app.world().get_entity(menu).is_err());
        assert_eq!(
            app.world().resource::<Soundtrack>().track,
            Some(Track::Stage(2))
        );
        assert_eq!(
            app.world().resource::<Soundtrack>().handle.as_ref(),
            Some(&prepared)
        );
        let track_player = app
            .world_mut()
            .query_filtered::<Entity, With<MusicPlayer>>()
            .single(app.world())
            .unwrap();
        app.world_mut()
            .resource_mut::<NextState<RacePhase>>()
            .set(RacePhase::Loading);
        app.update();
        assert_eq!(cached_menu_themes(&app), menu_themes);
        assert!(app.world().get_entity(track_player).is_ok());
        enter_music_test_race(&mut app);
        assert!(
            app.world().get_entity(track_player).is_ok(),
            "countdown does not restart the song"
        );
        let (race, playback) = app
            .world_mut()
            .query_filtered::<(Entity, &PlaybackSettings), With<MusicPlayer>>()
            .single(app.world())
            .unwrap();
        assert_ne!(race, menu);
        assert!(playback.muted);
        assert_eq!(
            app.world().resource::<Soundtrack>().track,
            Some(Track::Stage(2))
        );

        app.world_mut().remove_resource::<Race>();
        app.world_mut().remove_resource::<RaceSettings>();
        app.world_mut()
            .resource_mut::<NextState<RacePhase>>()
            .set(RacePhase::Menu);
        app.update();
        let soundtrack = app.world().resource::<Soundtrack>();
        assert_eq!(soundtrack.track, Some(Track::Menu(MenuTrack::Interface)));
        assert_eq!(
            soundtrack.handle.as_ref().map(Handle::id),
            Some(menu_themes[0].1)
        );
        assert!(
            soundtrack.started,
            "return starts the cached song immediately"
        );
        assert!(app.world().get_entity(track_player).is_err());
        assert_eq!(cached_menu_themes(&app), menu_themes);
    }
}
