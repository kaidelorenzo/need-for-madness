//! Presentation and hardware input only; deterministic physics lives in nfm-sim.
#![cfg_attr(
    all(windows, not(debug_assertions), not(test)),
    windows_subsystem = "windows"
)]

use bevy::light::cluster::GlobalClusterSettings;
use bevy::prelude::*;
use clap::Parser;
mod audio;
mod cli;
mod clipboard;
mod content;
mod display;
mod input;
mod menu;
mod presentation;
mod race;
fn main() -> Result<AppExit, Box<dyn std::error::Error>> {
    let args = cli::Arguments::parse();
    let no_config = args.config.is_none();
    let mut config = args
        .config
        .as_deref()
        .map(|path| {
            nfm_config::Config::load_client(path)
                .map_err(|error| format!("{}: {error}", path.display()))
        })
        .transpose()?
        .unwrap_or_else(default_game_config);
    let (settings_store, settings) = menu::settings::Store::load();
    config.player.nickname.clone_from(&settings.nickname);
    let configured_race = menu::settings::ConfiguredRace(!no_config);
    if no_config {
        config.race.tick_hz = settings.tick_hz;
        config.race.ai_planning_interval_ticks = settings.ai_planning_interval_ticks;
    }
    #[cfg(feature = "performance-replay")]
    if let Some(stage) = args.performance_replay {
        config.race.stage = stage.to_string();
        fastrand::seed(2);
    }
    let show_menu = no_config || config.client.connect.is_some();
    let nfm_config::GameConfig {
        launch,
        assets,
        player,
    } = config.into_game()?;
    let preferences = menu::settings::Values::new(settings.clone());
    let nfm_config::Settings {
        music,
        effects,
        display,
        navigation,
        ..
    } = settings;
    let soundtrack = audio::MusicPlugin::new(music);
    let sources = content::ContentSourcesPlugin::for_launch(&launch, assets.clone())?;
    let plugins = DefaultPlugins
        .set(display::render_plugin())
        .disable::<bevy::audio::AudioPlugin>();
    let mut app = App::new();
    app.add_plugins((
        sources,
        audio::MusicSourcesPlugin,
        audio::EffectsSourcesPlugin,
    ))
    .add_plugins(plugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Need for Madness".into(),
            resolution: (display.width, display.height).into(),
            mode: display::initial_window_mode(display.fullscreen),
            visible: !(cfg!(target_os = "windows") && display.fullscreen),
            present_mode: bevy::window::PresentMode::Fifo,
            // Keep Bevy/wgpu's default frame latency of two so CPU and GPU
            // work can overlap. A limit of one can serialize them.
            ..default()
        }),
        ..default()
    }))
    .add_systems(PreStartup, |mut clusters: ResMut<GlobalClusterSettings>| {
        // The track's nearby car lamps are the only clustered lights. CPU
        // assignment avoids recording the GPU clustering passes every frame.
        clusters.gpu_clustering = None;
    })
    .insert_resource(settings_store)
    .insert_resource(preferences)
    .insert_resource(configured_race)
    .insert_resource(race::LocalPlayer(player))
    .insert_resource(presentation::NavigationSettings::new(navigation))
    .insert_resource(presentation::CameraSettings::new(display.camera_view))
    .insert_resource(presentation::RenderingSettings::new(
        display.hdr,
        display.msaa,
    ))
    .add_plugins((
        content::ContentPlugin,
        race::RacePlugin { launch, assets },
        MaterialPlugin::<presentation::StageMaterial>::default(),
        presentation::PresentationPlugin,
        display::DisplayPlugin,
        audio::OutputPlugin,
        soundtrack,
        audio::EffectsPlugin(effects),
    ));
    app.add_plugins(menu::MenuPlugin {
        initially_open: show_menu,
    });
    #[cfg(feature = "performance-replay")]
    if args.performance_replay.is_some() {
        menu::performance_replay::install(&mut app);
    }
    Ok(app.run())
}

fn default_game_config() -> nfm_config::Config {
    let mut config = nfm_config::Config::default();
    config.race.bots = nfm_net::lobby::FILL_BOTS;
    config
}

#[cfg(test)]
mod tests {
    #[test]
    fn no_config_game_has_six_ai_opponents() {
        let config = super::default_game_config();
        assert_eq!(config.race.bots, 6);
        assert_eq!(config.race.tick_hz, 120);
        let definition = config.race.selection().unwrap();
        assert_eq!(definition.humans().get(), 1);
        assert_eq!(definition.bot_count(), 6);
        assert_eq!(definition.players().get(), 7);
        assert!(
            config.race.ai.is_empty(),
            "the menu finalizes random roles at launch"
        );
    }
}
