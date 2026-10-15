//! Presentation and hardware input only; deterministic physics lives in nfm-sim.
use bevy::prelude::*;
use clap::Parser;
mod cli;
mod content;
mod presentation;
mod race;
fn main() -> Result<AppExit, Box<dyn std::error::Error>> {
    let cli::Arguments {
        race: options,
        server,
        players,
        smoke,
    } = cli::Arguments::parse();
    let sources = content::ContentSourcesPlugin::new(&options)?;
    let exit = App::new()
        .add_plugins(sources)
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
        ))
        .run();
    Ok(exit)
}
