//! Connection and settings exchange precede asynchronous asset loading.
use super::{RaceAssets, RacePlugin};
use crate::content::SelectionPaths;
use bevy::prelude::*;
use nfm_net::{casual::setup::Setup, client::Client, config::Casual};
use std::{
    net::SocketAddr,
    time::{SystemTime, UNIX_EPOCH},
};
#[derive(Resource)]
pub(super) struct Joining {
    pub connection: Option<Connection>,
    requested: bool,
}
pub(super) enum Connection {
    Authority(Box<Client>),
    Casual(Box<Setup>),
}
impl Connection {
    pub fn players(&self) -> Option<nfm_sim::roster::PlayerCount> {
        match self {
            Self::Authority(c) => c.config().map(|c| c.players),
            Self::Casual(s) => s.players(),
        }
    }
}
pub(super) fn connect(address: SocketAddr) -> Result<Joining, Box<dyn std::error::Error>> {
    let nonce = u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_micros())?;
    Ok(Joining {
        connection: Some(Connection::Authority(Box::new(Client::join(
            address, nonce,
        )?))),
        requested: false,
    })
}
pub(super) fn casual(config: &Casual) -> Result<Joining, Box<dyn std::error::Error>> {
    let Casual::Join {
        host,
        bind,
        advertise,
    } = *config
    else {
        return Err("expected casual join".into());
    };
    let nonce = u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_micros())?;
    Ok(Joining {
        connection: Some(Connection::Casual(Box::new(Setup::join(
            host, bind, advertise, nonce,
        )?))),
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
    let connection = joining
        .connection
        .as_mut()
        .ok_or("joining connection missing")?;
    let (bytes, players) = match connection {
        Connection::Authority(client) => {
            client.poll()?;
            (
                client.manifest(),
                client.config().map(|config| config.players),
            )
        }
        Connection::Casual(setup) => {
            setup.poll()?;
            (setup.manifest(), setup.players())
        }
    };
    if !joining.requested
        && let (Some(bytes), Some(players)) = (bytes, players)
    {
        let manifest = nfm_content::manifest::Manifest::decode(bytes, players)?;
        launch.options = manifest.local_options(launch.options.directory.clone())?;
        let paths = SelectionPaths::from_manifest(&launch.options);
        commands.insert_resource(RaceAssets::request(assets, &paths));
        joining.requested = true;
        info!(
            humans = players.get(),
            bots = launch.options.bots,
            "received host race settings"
        );
    }
    Ok(())
}
