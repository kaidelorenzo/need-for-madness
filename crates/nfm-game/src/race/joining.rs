//! Connection and settings exchange precede asynchronous asset loading.
use super::{RaceAssets, RacePlugin};
use crate::content::SelectionPaths;
use bevy::prelude::*;
use nfm_net::client::Client;
use std::{
    net::SocketAddr,
    time::{SystemTime, UNIX_EPOCH},
};
#[derive(Resource)]
pub(super) struct Joining {
    pub client: Option<Client>,
    requested: bool,
}
pub(super) fn connect(address: SocketAddr) -> Result<Joining, Box<dyn std::error::Error>> {
    let nonce = u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_micros())?;
    Ok(Joining {
        client: Some(Client::join(address, nonce)?),
        requested: false,
    })
}
pub(super) fn poll(
    mut commands: Commands,
    mut joining: ResMut<Joining>,
    mut launch: ResMut<RacePlugin>,
    assets: Res<AssetServer>,
    mut exit: MessageWriter<AppExit>,
) {
    if let Err(error) = update(&mut joining, &mut launch, &assets, &mut commands) {
        error!(%error, "could not join race");
        exit.write(AppExit::error());
        commands.remove_resource::<Joining>();
        commands.remove_resource::<RaceAssets>();
    }
}
fn update(
    joining: &mut Joining,
    launch: &mut RacePlugin,
    assets: &AssetServer,
    commands: &mut Commands,
) -> Result<(), Box<dyn std::error::Error>> {
    let client = joining.client.as_mut().ok_or("joining client missing")?;
    client.poll()?;
    if !joining.requested
        && let (Some(bytes), Some(config)) = (client.manifest(), client.config())
    {
        let manifest = nfm_content::manifest::Manifest::decode(bytes, config.players)?;
        launch.options = manifest.local_options(launch.options.directory.clone())?;
        let paths = SelectionPaths::from_manifest(&launch.options);
        commands.insert_resource(RaceAssets::request(assets, &paths));
        joining.requested = true;
        info!(
            humans = config.players.get(),
            bots = launch.options.bots,
            "received server race settings"
        );
    }
    Ok(())
}
