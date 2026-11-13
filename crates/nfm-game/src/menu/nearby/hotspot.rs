//! Bluetooth supplies setup details; `NetworkManager` owns the physical IP link.
use super::connection::{Established, Progress, Stage};
use nfm_nearby::bootstrap::Details;
use std::{
    io,
    sync::{Arc, Mutex},
};

#[derive(Default)]
enum HostState {
    #[default]
    Stopped,
    Starting,
    Ready,
    Failed(String),
}
#[derive(Default)]
pub(in crate::menu) struct Controller {
    status: Arc<Mutex<HostState>>,
    host: Option<nfm_runtime::Task<()>>,
}
impl Controller {
    pub fn host_notice(&self) -> Option<String> {
        match &*self.status.lock().unwrap() {
            HostState::Starting => Some("Creating Wi-Fi hotspot...".into()),
            HostState::Failed(error) => Some(error.clone()),
            HostState::Stopped | HostState::Ready => None,
        }
    }
    pub fn ready(&self) -> bool {
        matches!(*self.status.lock().unwrap(), HostState::Ready)
    }
    pub fn error(&self) -> Option<String> {
        match &*self.status.lock().unwrap() {
            HostState::Failed(error) => Some(error.clone()),
            _ => None,
        }
    }
    pub fn host(&mut self, hub: nfm_net::nearby::Hub, port: u16) -> io::Result<()> {
        self.status = Arc::new(Mutex::new(HostState::Starting));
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
                *status.lock().unwrap() = HostState::Ready;
                let (_lease, _service) = (lease, service);
                futures::future::pending::<()>().await;
                Ok::<_, io::Error>(())
            }
            .await;
            if let Err(error) = result {
                *status.lock().unwrap() =
                    HostState::Failed(format!("Hotspot setup failed: {error}"));
            }
        })?);
        Ok(())
    }
    pub fn stop_host(&mut self) {
        if self.host.take().is_some() {
            // An old task may still be closing; its status belongs to that task.
            self.status = Arc::default();
        }
    }
}

pub(super) async fn connect(
    hub: nfm_net::nearby::Hub,
    address: nfm_net::NativeAddress,
    progress: Progress,
) -> io::Result<Established> {
    struct Release(nfm_net::nearby::Hub);
    impl Drop for Release {
        fn drop(&mut self) {
            let _ = self.0.command(nfm_nearby::radio::Command::Disconnect);
        }
    }
    let _release = Release(hub.clone());
    let details =
        nfm_net::nearby::bootstrap::request(&hub, address, nfm_net::protocol::VERSION).await?;
    let _ = progress.force_send(Stage::JoiningWifi);
    let lease = nfm_nearby::wifi::Lease::join(&details.credentials).await?;
    Established::new(lease, vec![details.endpoint])
}
