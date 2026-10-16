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
    let nfm_config::Config {
        race: options,
        client,
        ..
    } = args
        .config
        .as_deref()
        .map(|path| {
            nfm_config::Config::load(path).map_err(|error| format!("{}: {error}", path.display()))
        })
        .transpose()?
        .unwrap_or_default();
    let nfm_config::Client {
        connect: server,
        players,
        smoke,
        music,
        effects,
        display,
    } = client;
    let soundtrack = audio::MusicPlugin::new(&options.stage, music);
    let sources = content::ContentSourcesPlugin::new(&options)?;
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
                ..default()
            }),
            ..default()
        }))
        .insert_resource(presentation::CameraSettings {
            zoom: display.camera_zoom,
        })
        .add_plugins((
            content::ContentPlugin,
            race::RacePlugin {
                options,
                server,
                players,
                smoke,
            },
            presentation::PresentationPlugin,
            display::DisplayPlugin,
            soundtrack,
            audio::EffectsPlugin(effects),
        ))
        .run();
    Ok(exit)
}
