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
/// Local menu cue: prepare this stage while browsing, then play it on Start.
#[derive(Resource)]
pub(crate) struct MenuMusic {
    pub stage: String,
    pub starting: bool,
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
    prepared: Option<(u8, Handle<TrackerAudio>)>,
    menu_tracks: [MenuTrack; 3],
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Track {
    Menu(MenuTrack),
    Stage(u8),
}
impl Track {
    fn path(self) -> String {
        match self {
            Self::Menu(MenuTrack::Interface) => "soundtrack://interface.mod".into(),
            Self::Menu(MenuTrack::Nfm1Stages) => "soundtrack://stages.mod".into(),
            Self::Menu(MenuTrack::Nfm1Cars) => "soundtrack://cars.mod".into(),
            Self::Menu(MenuTrack::Nfm2Menu) => "soundtrack://nfm2-menu.mod".into(),
            Self::Menu(MenuTrack::Nfm2Stages) => "soundtrack://nfm2-stages.mod".into(),
            Self::Menu(MenuTrack::Nfm2Cars) => "soundtrack://nfm2-cars.mod".into(),
            Self::Stage(stage) => format!("soundtrack://stage{stage}.mod"),
        }
    }
}
#[derive(Component)]
struct MusicPlayer;
impl Plugin for MusicPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<crate::input::ControllerInput>()
            .add_audio_source::<TrackerAudio>()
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
                prepared: None,
                menu_tracks: [
                    self.settings.main_menu,
                    self.settings.stage_selection,
                    self.settings.car_selection,
                ],
            })
            .add_systems(Update, (start.after(crate::menu::MusicCue), mute).chain());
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
    Option<Res<'w, MenuMusic>>,
    Option<Res<'w, MenuTheme>>,
);
fn start(
    mut commands: Commands,
    context: MusicContext,
    mut music: ResMut<Soundtrack>,
    assets: Res<Assets<TrackerAudio>>,
    server: Res<AssetServer>,
    players: Query<Entity, With<MusicPlayer>>,
) {
    let (race, settings, phase, menu, theme) = context;
    if let Some(menu) = &menu {
        let stage = stage_for(&menu.stage, music.stage_override);
        if music
            .prepared
            .as_ref()
            .is_none_or(|(prepared, _)| *prepared != stage)
        {
            music.prepared = Some((stage, server.load(Track::Stage(stage).path())));
        }
    }
    let desired = if race.is_some() {
        Track::Stage(stage_for(
            settings
                .as_ref()
                .map_or("practice", |settings| settings.options.stage.as_str()),
            music.stage_override,
        ))
    } else if let Some(menu) = menu.as_ref().filter(|menu| menu.starting) {
        Track::Stage(stage_for(&menu.stage, music.stage_override))
    } else if phase.is_some_and(|phase| *phase.get() == RacePhase::Menu) {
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
    let changed = music.track != Some(desired);
    if changed {
        music.track = Some(desired);
        music.handle = Some(match &music.prepared {
            Some((stage, handle)) if desired == Track::Stage(*stage) => handle.clone(),
            _ => server.load(desired.path()),
        });
        // Starting a race ends the menu theme immediately, even if the stage
        // decoder is still finishing. Never carry it into the countdown.
        if matches!(desired, Track::Stage(_)) {
            for player in &players {
                commands.entity(player).despawn();
            }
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
    if !assets.contains(handle) {
        return;
    }
    // Replace only after decoding finishes; never overlap menu and race voices.
    if !changed || matches!(desired, Track::Menu(_)) {
        for player in &players {
            commands.entity(player).despawn();
        }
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
    controller: Res<crate::input::ControllerInput>,
    mut music: ResMut<Soundtrack>,
    menu: Option<Res<crate::menu::Page>>,
    mut players: Query<(Option<&mut AudioSink>, &mut PlaybackSettings), With<MusicPlayer>>,
) {
    if (keys.just_pressed(KeyCode::KeyM) && !menu.is_some_and(|page| page.accepts_text()))
        || controller.just_pressed(GamepadButton::LeftThumb)
    {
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
                menu_tracks: [
                    MenuTrack::Interface,
                    MenuTrack::Nfm2Stages,
                    MenuTrack::Nfm2Cars,
                ],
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
    fn menu_music_app() -> App {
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
                prepared: None,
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
    fn selection_screens_replace_music_without_overlap_or_restarting_on_every_frame() {
        use std::time::{Duration, Instant};
        let mut app = menu_music_app();
        for (theme, track) in [
            (MenuTheme::Tracks, MenuTrack::Nfm2Stages),
            (MenuTheme::Cars, MenuTrack::Nfm2Cars),
            (MenuTheme::Home, MenuTrack::Interface),
        ] {
            app.insert_resource(theme);
            app.update();
            assert_eq!(
                app.world().resource::<Soundtrack>().track,
                Some(Track::Menu(track))
            );
            let deadline = Instant::now() + Duration::from_secs(30);
            while !app.world().resource::<Soundtrack>().started {
                app.update();
                assert!(Instant::now() < deadline, "{theme:?} did not load");
                std::thread::sleep(Duration::from_millis(1));
            }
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
    fn starting_from_menu_switches_to_preloaded_track_before_race_exists() {
        use std::time::{Duration, Instant};
        let mut app = menu_music_app();
        let deadline = Instant::now() + Duration::from_secs(30);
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
        assert!(app.world().get_entity(track_player).is_ok());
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
            mode: crate::race::Mode::Offline(Box::new(simulation)),
            current: snapshot.clone(),
            previous: snapshot,
            definition,
            error: None,
            start: crate::race::StartSequence::Running,
        });
        app.world_mut().remove_resource::<MenuMusic>();
        app.update();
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
    }
}
