//! Presentation and hardware input only; deterministic physics lives in nfm-sim.
use bevy::prelude::*;
use clap::Parser;
mod audio;
mod cli;
mod content;
mod display;
mod input;
mod presentation;
mod race;
fn main() -> Result<AppExit, Box<dyn std::error::Error>> {
    let args = cli::Arguments::parse();
    let config = args
        .config
        .as_deref()
        .map(|path| {
            nfm_config::Config::load_client(path)
                .map_err(|error| format!("{}: {error}", path.display()))
        })
        .transpose()?
        .unwrap_or_else(default_game_config);
    let nfm_config::GameConfig {
        launch,
        local,
        player,
    } = config.into_game()?;
    let nfm_config::LocalPreferences {
        assets,
        music,
        effects,
        display,
        navigation,
    } = local;
    let soundtrack = audio::MusicPlugin::new(music);
    let sources = content::ContentSourcesPlugin::for_launch(&launch, assets.clone())?;
    let exit = App::new()
        .add_plugins((
            sources,
            audio::MusicSourcesPlugin,
            audio::EffectsSourcesPlugin,
        ))
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Need for Madness · Race prototype".into(),
                resolution: (display.width, display.height).into(),
                mode: display::window_mode(
                    display.fullscreen,
                    bevy::window::MonitorSelection::Primary,
                ),
                // Avoid a queue of old-size frames during fullscreen/resize changes.
                desired_maximum_frame_latency: std::num::NonZero::new(1),
                ..default()
            }),
            ..default()
        }))
        .insert_resource(race::LocalPlayer(player))
        .insert_resource(presentation::NavigationSettings::new(navigation))
        .insert_resource(presentation::CameraSettings {
            zoom: display.camera_zoom,
            view: display.camera_view,
        })
        .add_plugins((
            content::ContentPlugin,
            race::RacePlugin { launch, assets },
            presentation::PresentationPlugin,
            display::DisplayPlugin,
            soundtrack,
            audio::EffectsPlugin(effects),
        ))
        .run();
    Ok(exit)
}

fn default_game_config() -> nfm_config::Config {
    let mut config = nfm_config::Config::default();
    config.race.bots = 1;
    config.race.tick_hz = 120;
    config
}

#[cfg(test)]
mod tests {
    #[test]
    fn no_config_game_has_one_ai_opponent() {
        let config = super::default_game_config();
        assert_eq!(config.race.bots, 1);
        assert_eq!(config.race.tick_hz, 120);
        let definition = config.race.selection().unwrap();
        assert_eq!(definition.humans().get(), 1);
        assert_eq!(definition.bot_count(), 1);
        assert_eq!(definition.players().get(), 2);
    }
}
