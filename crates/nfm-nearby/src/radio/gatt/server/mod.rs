//! Platform adapters expose the same one read and two acknowledged-write attributes.
use super::session::Request;
#[cfg(any(target_os = "linux", target_os = "windows"))]
use std::io;
use uuid::Uuid;
const ATTRIBUTES: [(Uuid, bool); 3] = [
    (super::STATUS, true),
    (super::OPEN, false),
    (super::DATA, false),
];
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub(super) use linux::Server;
#[cfg(target_os = "macos")]
mod apple;
#[cfg(target_os = "macos")]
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
