//! An owned listen server uses the same authority runtime as nfm-server.
use bevy::prelude::*;
use nfm_net::{
    config::MatchConfig,
    server::{SERVER_POLL_INTERVAL, Server},
};
use nfm_sim::roster::PlayerCount;
use std::{
    net::UdpSocket,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::Instant,
};
#[derive(Resource)]
pub(super) struct LocalAuthority {
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}
impl LocalAuthority {
    pub fn spawn(
        socket: UdpSocket,
        mut options: nfm_content::RaceOptions,
        players: PlayerCount,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        // UDP discovery assigns slots. Reapply each owner's choices in that
        // actual order instead of treating the lobby display order as authority.
        let bots = options.cars[players.get()..].to_vec();
        options.cars =
            std::iter::repeat_n(nfm_sim::catalog::CAR_NAMES[0].to_owned(), players.get())
                .chain(bots)
                .collect();
        options.paint.clear();
        options.names.clear();
        let mut server = Server::with_socket(
            socket,
            nfm_net::identity::new_nonce()?,
            MatchConfig {
                players,
                ..Default::default()
            },
        )?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let worker = std::thread::Builder::new()
            .name("nfm-listen-server".into())
            .spawn(move || {
                let result = (|| -> Result<(), Box<dyn std::error::Error>> {
                    while !stopping.load(Ordering::Relaxed) {
                        server.poll(Instant::now())?;
                        if let Some(selections) = server.selections() {
                            let selected = options.with_players(&selections)?;
                            let definition = selected.load(players)?;
                            let manifest = nfm_content::manifest::Manifest::pack(
                                &selected,
                                players,
                                selected.directory.as_deref(),
                            )?
                            .encode()?;
                            server.publish_content((*definition).clone(), manifest)?;
                        }
                        std::thread::sleep(SERVER_POLL_INTERVAL);
                    }
                    Ok(())
                })();
                if let Err(error) = result {
                    error!(%error,"local authority stopped");
                }
            })?;
        Ok(Self {
            stop,
            worker: Some(worker),
        })
    }
}
impl Drop for LocalAuthority {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
