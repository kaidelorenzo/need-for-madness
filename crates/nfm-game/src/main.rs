//! Presentation and hardware input only; deterministic physics lives in nfm-sim.
use bevy::prelude::*;
use clap::Parser;
mod audio;
mod cli;
mod content;
mod display;
mod input;
mod menu;
mod presentation;
mod race;
fn main() -> Result<AppExit, Box<dyn std::error::Error>> {
    let args = cli::Arguments::parse();
    let no_config = args.config.is_none();
    let config = args
        .config
        .as_deref()
        .map(|path| {
            nfm_config::Config::load_client(path)
                .map_err(|error| format!("{}: {error}", path.display()))
        })
        .transpose()?
        .unwrap_or_else(default_game_config);
    let show_menu = no_config || config.client.menu || config.client.connect.is_some();
    let nfm_config::GameConfig {
        mut launch,
        local,
        player,
    } = config.into_game()?;
    let nfm_config::LocalPreferences {
        assets,
        mut music,
        mut effects,
        mut display,
        navigation,
    } = local;
    let mut preferences = menu::settings::Values::new(
        &display,
        &music,
        &effects,
        launch.selection().map_or(120, |r| r.tick_hz),
    );
    let preference_store = menu::settings::Store::load(&mut preferences, no_config);
    display.fullscreen = preferences.fullscreen;
    display.hdr = preferences.hdr;
    music.volume = preferences.music_volume;
    effects.volume = preferences.effects_volume;
    if no_config && let nfm_config::LaunchMode::Offline { race } = &mut launch {
        race.tick_hz = preferences.tick_hz;
    }
    let soundtrack = audio::MusicPlugin::new(music);
    let sources = content::ContentSourcesPlugin::for_launch(&launch, assets.clone())?;
    let mut app = App::new();
    app.add_plugins((
        sources,
        audio::MusicSourcesPlugin,
        audio::EffectsSourcesPlugin,
    ))
    .add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Need for Madness".into(),
            resolution: (display.width, display.height).into(),
            mode: display::window_mode(display.fullscreen, bevy::window::MonitorSelection::Primary),
            // Use strict VSync so rendering is capped by display backpressure
            // without tearing or wasting work on frames that cannot be shown.
            present_mode: bevy::window::PresentMode::Fifo,
            // Keep Bevy/wgpu's default frame latency of two so CPU and GPU
            // work can overlap. A limit of one can serialize them.
            ..default()
        }),
        ..default()
    }))
    .insert_resource(preferences)
    .insert_resource(preference_store)
    .insert_resource(menu::rejoin::LastLobby::load())
    .insert_resource(race::LocalPlayer(player))
    .insert_resource(presentation::NavigationSettings::new(navigation))
    .insert_resource(presentation::CameraSettings::new(display.camera_view))
    .insert_resource(presentation::RenderingSettings::new(display.hdr))
    .add_plugins((
        content::ContentPlugin,
        race::RacePlugin { launch, assets },
        presentation::PresentationPlugin,
        display::DisplayPlugin,
        soundtrack,
        audio::EffectsPlugin(effects),
    ));
    app.add_plugins(menu::MenuPlugin {
        initially_open: show_menu,
    });
    Ok(app.run())
}

fn default_game_config() -> nfm_config::Config {
    let mut config = nfm_config::Config::default();
    config.race.bots = 6;
    config.race.tick_hz = 120;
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
