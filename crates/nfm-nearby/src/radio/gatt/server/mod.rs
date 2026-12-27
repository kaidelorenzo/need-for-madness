//! Platform adapters expose status, public presence and two acknowledged writes.
#[cfg(target_os = "android")]
pub(super) use super::android::Server;
#[cfg(not(target_os = "android"))]
use super::session::Request;
#[cfg(any(target_os = "linux", target_os = "windows"))]
use std::io;
use uuid::Uuid;
pub(super) const ATTRIBUTES: [(Uuid, bool); 4] = [
    (super::PRESENCE, true),
    (super::STATUS, true),
    (super::OPEN, false),
    (super::DATA, false),
];
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub(super) use linux::Server;
#[cfg(target_vendor = "apple")]
mod apple;
#[cfg(target_vendor = "apple")]
pub(super) use apple::Server;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
pub(super) use windows::Server;

#[cfg(any(target_os = "linux", target_os = "windows"))]
async fn answer<T>(
    events: &async_channel::Sender<Request>,
    request: Request,
    response: futures::channel::oneshot::Receiver<io::Result<T>>,
) -> io::Result<T> {
    super::super::wire::bounded(async {
        events.send(request).await.map_err(io::Error::other)?;
        response.await.map_err(io::Error::other)?
    })
    .await
}
