//! Native objects live on the I/O executor, including teardown. The menu polls snapshots.
use super::Nearby;
use crate::menu::{Page, network::NetworkMenu};
use bevy::prelude::*;
use futures::FutureExt;
use nfm_nearby::direct::{self, Advertisement, Peer};
use std::{
    io,
    sync::{Arc, Mutex},
    time::Duration,
};
#[derive(Default)]
struct Snapshot {
    games: Vec<Peer>,
    error: Option<String>,
    host_error: Option<String>,
}
type Pending = nfm_runtime::Task<io::Result<(Vec<std::net::SocketAddr>, nfm_runtime::Task<()>)>>;
#[derive(Default)]
pub(in crate::menu) struct Controller {
    pub games: Vec<Peer>,
    snapshot: Arc<Mutex<Snapshot>>,
    scan: Option<nfm_runtime::Task<()>>,
    host: Option<(
        async_channel::Sender<Option<Advertisement>>,
        nfm_runtime::Task<()>,
    )>,
    last_host: Option<Advertisement>,
    enabled: bool,
    pending: Option<(Pending, bool)>,
    lease: Option<nfm_runtime::Task<()>>,
}
impl Controller {
    pub fn host(&mut self) {
        self.enabled = true;
        self.snapshot.lock().unwrap().host_error = None;
    }
    pub fn refresh(&mut self) {
        self.scan = None;
        self.games.clear();
        let mut snapshot = self.snapshot.lock().unwrap();
        snapshot.error = None;
        snapshot.games.clear();
        if snapshot.host_error.take().is_some() {
            self.host = None;
            self.last_host = None;
        }
    }
    pub fn connect(&mut self, peer: Peer, spectating: bool) -> io::Result<()> {
        self.cancel_connect();
        self.pending = Some((
            nfm_runtime::spawn(async move {
                let opening = direct::connect(&peer);
                futures::pin_mut!(opening);
                let lease = match futures::future::select(
                    opening,
                    Box::pin(nfm_runtime::sleep(Duration::from_secs(20))),
                )
                .await
                {
                    futures::future::Either::Left((result, _)) => result?,
                    futures::future::Either::Right(_) => return Err(io::ErrorKind::TimedOut.into()),
                };
                let addresses = lease.addresses.clone();
                // Cancellation drops the physical group on the I/O executor.
                let keep = nfm_runtime::spawn(async move {
                    let _lease = lease;
                    futures::future::pending::<()>().await;
                })?;
                Ok((addresses, keep))
            })?,
            spectating,
        ));
        Ok(())
    }
    pub fn cancel_connect(&mut self) {
        self.pending = None;
        self.lease = None;
    }
    pub fn update(&mut self, browsing: bool, advertisement: Option<Advertisement>) {
        if browsing && self.scan.is_none() {
            let state = self.snapshot.clone();
            match nfm_runtime::spawn(async move {
                loop {
                    match discover().await {
                        Ok(games) => {
                            let mut state = state.lock().unwrap();
                            state.games = games;
                            state.error = None;
                        }
                        Err(error) => {
                            let mut state = state.lock().unwrap();
                            state.games.clear();
                            state.error =
                                Some(format!("Wi-Fi Direct discovery unavailable: {error}"));
                        }
                    }
                    nfm_runtime::sleep(Duration::from_secs(2)).await;
                }
            }) {
                Ok(task) => self.scan = Some(task),
                Err(error) => self.snapshot.lock().unwrap().error = Some(error.to_string()),
            }
        } else if !browsing {
            self.scan = None;
        }
        self.games = self.snapshot.lock().unwrap().games.clone();
        if self.enabled
            && self.host.is_none()
            && let Some(info) = advertisement.clone()
        {
            let (tx, rx) = async_channel::bounded::<Option<Advertisement>>(1);
            let state = self.snapshot.clone();
            match nfm_runtime::spawn(async move {
                let result = async {
                    let host = direct::Host::start(&info)?;
                    loop {
                        let command = rx.recv().fuse();
                        let timer = nfm_runtime::sleep(Duration::from_millis(250)).fuse();
                        futures::pin_mut!(command, timer);
                        futures::select! {
                            value = command => match value {
                                Ok(Some(info)) => host.update(&info)?,
                                Ok(None) => host.hide()?,
                                Err(_) => break,
                            },
                            () = timer => if let Some(error) = host.error() { return Err(io::Error::other(error)); },
                        }
                    }
                    Ok::<_, io::Error>(())
                }.await;
                if let Err(error) = result {
                    state.lock().unwrap().host_error =
                        Some(format!("Wi-Fi Direct hosting unavailable: {error}"));
                }
            }) {
                Ok(task) => {
                    self.host = Some((tx, task));
                    self.last_host.clone_from(&advertisement);
                }
                Err(error) => self.snapshot.lock().unwrap().error = Some(error.to_string()),
            }
        }
        if let Some((tx, _)) = &self.host
            && self.last_host != advertisement
        {
            let _ = tx.force_send(advertisement.clone());
            self.last_host = advertisement;
        }
    }
}
pub(super) fn poll(
    mut nearby: ResMut<Nearby>,
    mut network: Option<ResMut<NetworkMenu>>,
    page: Option<Res<Page>>,
    session: Option<Res<crate::menu::LobbySession>>,
) {
    let controller = &mut nearby.direct;
    if let Some(network) = network.as_mut()
        && let Some((task, spectating)) = &mut controller.pending
        && let Some(result) = task.now_or_never()
    {
        let spectating = *spectating;
        controller.pending = None;
        match result {
            Ok((addresses, keep)) => {
                controller.lease = Some(keep);
                if let Err(error) = network.connect_discovered(addresses, spectating) {
                    network.error = Some(error.to_string());
                    controller.cancel_connect();
                }
            }
            Err(error) => network.error = Some(format!("Cannot establish Wi-Fi Direct: {error}")),
        }
    }
    let connecting = page.as_deref() == Some(&Page::NearbyConnecting);
    let in_room = page.as_deref() == Some(&Page::Lobby)
        || network.as_ref().is_some_and(|n| n.lobby.is_some())
        || session
            .as_ref()
            .is_some_and(|s| s.rejoin_context().is_some());
    if !connecting && !in_room {
        controller.cancel_connect();
        controller.host = None;
        controller.enabled = false;
        controller.last_host = None;
    }
    let error = {
        let snapshot = controller.snapshot.lock().unwrap();
        snapshot
            .host_error
            .clone()
            .or_else(|| snapshot.error.clone())
    };
    if let Some(error) = error {
        nearby.error = Some(error);
    }
}

async fn discover() -> io::Result<Vec<Peer>> {
    let scan = direct::discover(nfm_net::protocol::VERSION);
    futures::pin_mut!(scan);
    match futures::future::select(scan, Box::pin(nfm_runtime::sleep(Duration::from_secs(5)))).await
    {
        futures::future::Either::Left((result, _)) => result,
        futures::future::Either::Right(_) => Err(io::ErrorKind::TimedOut.into()),
    }
}
