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
    pub fn hosting(&self) -> bool {
        self.host.is_some()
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
    pub fn host(&mut self, hub: nfm_net::nearby::Hub, link: nfm_net::link::Wifi) -> io::Result<()> {
        self.status = Arc::new(Mutex::new(HostState::Starting));
        let status = self.status.clone();
        self.host = Some(nfm_runtime::spawn(async move {
            let result = async {
                let (details, running) = nfm_nearby::bootstrap::host(
                    hub.id(),
                    link.address()?.port(),
                    nfm_net::protocol::VERSION,
                )
                .await?;
                link.activate(details.endpoint)?;
                let _service = nfm_net::nearby::bootstrap::serve(&hub, &details)?;
                *status.lock().unwrap() = HostState::Ready;
                running.await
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
