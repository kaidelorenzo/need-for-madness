//! Presentation and hardware input only; deterministic physics lives in nfm-sim.
use bevy::prelude::*;
use clap::Parser;
mod audio;
mod cli;
mod content;
mod input;
mod presentation;
mod race;
fn main() -> Result<AppExit, Box<dyn std::error::Error>> {
    let args = cli::Arguments::parse();
    let nfm_config::Config {
        race: options,
        client,
        ..
    } = nfm_config::Config::load(&args.config)
        .map_err(|error| format!("{}: {error}", args.config.display()))?;
    let nfm_config::Client {
        connect: server,
        players,
        smoke,
        music,
        effects,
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
                resolution: (1280, 720).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((
            content::ContentPlugin,
            race::RacePlugin {
                options,
                server,
                players,
                smoke,
            },
            presentation::PresentationPlugin,
            soundtrack,
            audio::EffectsPlugin(effects),
        ))
        .run();
    Ok(exit)
}
