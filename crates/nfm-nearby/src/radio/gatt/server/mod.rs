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

// Allow a transient interruption, restart once, then verify the restart.
// A confirmed recovery gives a later interruption its own retry budget.
#[cfg(any(target_os = "linux", target_os = "windows"))]
#[derive(Default)]
struct AdvertisingWatch {
    misses: u8,
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
impl AdvertisingWatch {
    fn restart(&mut self, active: bool, idle: bool) -> io::Result<bool> {
        if active {
            self.misses = 0;
        } else if idle {
            self.misses += 1;
            match self.misses {
                2 => return Ok(true),
                4.. => {
                    return Err(io::Error::other(
                        "Bluetooth advertising did not recover after restart",
                    ));
                }
                _ => {}
            }
        }
        Ok(false)
    }
}

#[cfg(all(test, any(target_os = "linux", target_os = "windows")))]
#[test]
fn advertising_recovery_requires_a_confirmed_restart() {
    let mut watch = AdvertisingWatch::default();
    for _ in 0..2 {
        assert!(!watch.restart(true, true).unwrap());
        assert!(!watch.restart(false, true).unwrap());
        assert!(!watch.restart(false, false).unwrap());
        assert!(watch.restart(false, true).unwrap());
        assert!(!watch.restart(false, true).unwrap());
    }
    assert!(watch.restart(false, true).is_err());
}
