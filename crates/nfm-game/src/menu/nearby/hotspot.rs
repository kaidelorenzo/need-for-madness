//! Bluetooth supplies setup details before the native Wi-Fi adapter joins.
#[cfg(any(target_os = "linux", target_os = "windows"))]
mod host;
use super::connection::{Established, Progress, Stage};
#[cfg(any(target_os = "linux", target_os = "windows"))]
pub(in crate::menu) use host::Controller;
use std::io;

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
    let (lease, local) = nfm_nearby::bootstrap::join(&details).await?;
    Established::new(
        lease,
        vec![details.endpoint],
        std::net::SocketAddr::new(local, 0),
    )
}
