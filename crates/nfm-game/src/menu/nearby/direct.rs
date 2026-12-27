//! Native objects live on the I/O executor, including teardown. The menu polls snapshots.
use super::connection::Established;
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
}
#[derive(Default)]
pub(in crate::menu) struct Controller {
    pub games: Vec<Peer>,
    snapshot: Arc<Mutex<Snapshot>>,
    host_error: Arc<Mutex<Option<String>>>,
    scan: Option<nfm_runtime::Task<()>>,
    host: Option<(
        async_channel::Sender<Option<Advertisement>>,
        nfm_runtime::Task<()>,
    )>,
    last_host: Option<Advertisement>,
    link: Option<nfm_net::link::Wifi>,
}
impl Controller {
    pub fn host(&mut self, link: nfm_net::link::Wifi) {
        self.stop_host();
        self.link = Some(link);
    }
    pub fn refresh(&mut self) {
        self.scan = None;
        self.games.clear();
        self.snapshot = Arc::default();
        let failed = self.host_error.lock().unwrap().is_some();
        if failed {
            self.host = None;
            self.last_host = None;
            self.host_error = Arc::default();
        }
    }
    pub fn stop_host(&mut self) {
        if self.link.is_none() && self.host.is_none() && self.last_host.is_none() {
            return;
        }
        self.host = None;
        self.link = None;
        self.last_host = None;
        self.host_error = Arc::default();
    }
    pub fn error(&self) -> Option<String> {
        self.host_error
            .lock()
            .unwrap()
            .clone()
            .or_else(|| self.snapshot.lock().unwrap().error.clone())
    }
    pub fn update(&mut self, browsing: bool, advertisement: Option<Advertisement>) {
        if browsing && self.scan.is_none() {
            self.snapshot = Arc::default();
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
        if let Some(link) = self.link.clone()
            && self.host.is_none()
            && let Some(info) = advertisement.clone()
        {
            let (tx, rx) = async_channel::bounded::<Option<Advertisement>>(1);
            let state = self.host_error.clone();
            match nfm_runtime::spawn(async move {
                let result = async {
                    let host = direct::Host::start(&info, move |local| link.activate(local))?;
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
                    *state.lock().unwrap() =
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
pub(super) async fn connect(peer: Peer) -> io::Result<Established> {
    let lease = direct::connect(&peer).await?;
    let addresses = lease.addresses.clone();
    let local = lease.local;
    Established::new(lease, addresses, local)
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
