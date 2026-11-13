//! Bluetooth only supplies setup. `NetworkManager` and reliable-service ownership
//! remain on I/O tasks; the ordinary IP lobby owns race admission and simulation.
use super::Nearby;
use crate::menu::{Page, network::NetworkMenu};
use bevy::prelude::*;
use futures::FutureExt;
use nfm_nearby::bootstrap::Details;
use std::{
    io,
    net::SocketAddr,
    sync::{Arc, Mutex},
};
#[derive(Default)]
struct Status {
    ready: bool,
    error: Option<String>,
    progress: Option<&'static str>,
}
struct Joined {
    addresses: Vec<SocketAddr>,
    lease: nfm_runtime::Task<()>,
}
#[derive(Default)]
pub(in crate::menu) struct Controller {
    status: Arc<Mutex<Status>>,
    host: Option<nfm_runtime::Task<()>>,
    joining: Option<(nfm_runtime::Task<io::Result<Joined>>, bool)>,
    lease: Option<nfm_runtime::Task<()>>,
}
impl Controller {
    pub fn progress(&self) -> Option<&'static str> {
        self.status.lock().unwrap().progress
    }
    pub fn host_notice(&self) -> Option<String> {
        self.host.as_ref()?;
        let status = self.status.lock().unwrap();
        status.error.clone().or_else(|| {
            (self.host.is_some() && !status.ready).then(|| "Creating Wi-Fi hotspot...".into())
        })
    }
    pub fn ready(&self) -> bool {
        self.status.lock().unwrap().ready
    }
    pub fn host(&mut self, hub: nfm_net::nearby::Hub, port: u16) -> io::Result<()> {
        self.status = Arc::default();
        let status = self.status.clone();
        self.host = Some(nfm_runtime::spawn(async move {
            let result = async {
                let (lease, credentials, endpoint) =
                    nfm_nearby::wifi::Lease::host(hub.id(), port).await?;
                let details = Details {
                    protocol: nfm_net::protocol::VERSION,
                    credentials,
                    endpoint,
                };
                let service = nfm_net::nearby::bootstrap::serve(&hub, &details)?;
                status.lock().unwrap().ready = true;
                let (_lease, _service) = (lease, service);
                futures::future::pending::<()>().await;
                Ok::<_, io::Error>(())
            }
            .await;
            if let Err(error) = result {
                status.lock().unwrap().error = Some(format!("Hotspot setup failed: {error}"));
            }
        })?);
        Ok(())
    }
    pub fn connect(
        &mut self,
        hub: nfm_net::nearby::Hub,
        address: nfm_net::NativeAddress,
        spectating: bool,
    ) -> io::Result<()> {
        self.cancel();
        self.status = Arc::new(Mutex::new(Status {
            progress: Some("Getting Wi-Fi details over Bluetooth..."),
            ..Status::default()
        }));
        let status = self.status.clone();
        let task = nfm_runtime::spawn(async move {
            struct Release(nfm_net::nearby::Hub);
            impl Drop for Release {
                fn drop(&mut self) {
                    let _ = self.0.command(nfm_nearby::radio::Command::Disconnect);
                }
            }
            let _release = Release(hub.clone());
            let connecting = async {
                let details =
                    nfm_net::nearby::bootstrap::request(&hub, address, nfm_net::protocol::VERSION)
                        .await?;
                status.lock().unwrap().progress = Some("Joining the host's Wi-Fi network...");
                let lease = nfm_nearby::wifi::Lease::join(&details.credentials).await?;
                status.lock().unwrap().progress = Some("Connecting to game over Wi-Fi...");
                let keep = nfm_runtime::spawn(async move {
                    let _lease = lease;
                    futures::future::pending::<()>().await;
                })?;
                Ok::<_, io::Error>(Joined {
                    addresses: vec![details.endpoint],
                    lease: keep,
                })
            };
            futures::pin_mut!(connecting);
            match futures::future::select(
                connecting,
                Box::pin(nfm_runtime::sleep(std::time::Duration::from_secs(30))),
            )
            .await
            {
                futures::future::Either::Left((result, _)) => result,
                futures::future::Either::Right(_) => Err(io::ErrorKind::TimedOut.into()),
            }
        })?;
        self.joining = Some((task, spectating));
        Ok(())
    }
    pub fn cancel(&mut self) {
        self.joining = None;
        self.lease = None;
        self.status.lock().unwrap().progress = None;
    }
}
pub(super) fn poll(
    mut nearby: ResMut<Nearby>,
    mut network: Option<ResMut<NetworkMenu>>,
    page: Option<Res<Page>>,
    session: Option<Res<crate::menu::LobbySession>>,
) {
    let controller = &mut nearby.hotspot;
    if let Some(network) = network.as_mut()
        && let Some((task, spectating)) = &mut controller.joining
        && let Some(result) = task.now_or_never()
    {
        let spectating = *spectating;
        controller.joining = None;
        match result {
            Ok(joined) => {
                controller.lease = Some(joined.lease);
                if let Err(error) = network.connect_discovered(joined.addresses, spectating) {
                    network.error = Some(error.to_string());
                    controller.cancel();
                }
            }
            Err(error) => network.error = Some(format!("Cannot join hotspot: {error}")),
        }
    }
    let active = page.as_deref() == Some(&Page::Lobby)
        || network.as_ref().is_some_and(|n| n.lobby.is_some())
        || session
            .as_ref()
            .is_some_and(|s| s.rejoin_context().is_some());
    if page.as_deref() != Some(&Page::NearbyConnecting) && !active {
        controller.cancel();
        controller.host = None;
        *controller.status.lock().unwrap() = Status::default();
    }
    let error = controller.status.lock().unwrap().error.clone();
    if let Some(error) = error {
        nearby.error = Some(error);
    }
}
