//! Native nearby message links. Radio callbacks never touch simulation state.
use async_channel::{Receiver, Sender};
use std::collections::BTreeMap;

pub const MAX_MESSAGE: usize = 16 * 1024;
pub const MAX_PEERS: usize = 8;
pub const MAX_DISCOVERED: usize = 64;
#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows", test))]
// Seven remote connections, each capped at 1 MiB by the reliable mux, fit
// inside this callback queue even before its background consumer is scheduled.
const QUEUE: usize = 1024;

#[derive(Clone, Debug)]
pub enum Event {
    Found {
        peer: u64,
        properties: BTreeMap<String, String>,
    },
    Lost(u64),
    Connected(u64),
    Disconnected(u64),
    Data {
        peer: u64,
        bytes: Vec<u8>,
    },
    Failed(String),
}
#[derive(Debug)]
pub enum Command {
    Browse(bool),
    Advertise(Option<BTreeMap<String, String>>),
    Invite(u64),
    Send {
        peer: u64,
        bytes: Vec<u8>,
        reliable: bool,
    },
    Disconnect,
}
/// Closing the last command sender shuts down the native owner and its radios.
pub struct Node {
    pub id: u64,
    pub commands: Sender<Command>,
    pub events: Receiver<Event>,
}
#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows", test))]
pub(super) struct Driver {
    id: u64,
    commands: Receiver<Command>,
    events: Sender<Event>,
}
#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows", test))]
fn channels(id: u64) -> (Node, Driver) {
    let (commands, input) = async_channel::bounded(QUEUE);
    let (events, output) = async_channel::bounded(QUEUE);
    (
        Node {
            id,
            commands,
            events: output,
        },
        Driver {
            id,
            commands: input,
            events,
        },
    )
}
#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows", test))]
impl Driver {
    fn publish(&self, event: Event) -> bool {
        match self.events.try_send(event) {
            Ok(()) => true,
            Err(async_channel::TrySendError::Closed(_)) => false,
            Err(async_channel::TrySendError::Full(_)) => {
                // Reliable bytes cannot be silently dropped. Terminate the link.
                let _ = self
                    .events
                    .force_send(Event::Failed("Nearby receive queue overflow".into()));
                false
            }
        }
    }
}
/// Apple sessions use the public Multipeer Connectivity framework.
/// # Errors
/// Reports native thread creation failure or an invalid local identity.
#[cfg(target_os = "macos")]
pub fn apple(id: u64) -> std::io::Result<Node> {
    if id == 0 {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let (node, driver) = channels(id);
    std::thread::Builder::new()
        .name("nfm-apple-nearby".into())
        .spawn(move || {
            // The library's native objects are !Send. They are created, driven and
            // destroyed on this one I/O owner; no per-room simulation threads exist.
            if let Err(error) = futures::executor::block_on(apple::run(&driver)) {
                let _ = driver.events.force_send(Event::Failed(error.to_string()));
            }
        })?;
    Ok(node)
}
#[cfg(target_os = "macos")]
mod apple;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overflow_is_a_visible_link_failure_instead_of_silent_stream_corruption() {
        let (node, driver) = channels(42);
        for _ in 0..QUEUE {
            assert!(driver.publish(Event::Data {
                peer: 1,
                bytes: vec![7]
            }));
        }
        assert!(!driver.publish(Event::Data {
            peer: 1,
            bytes: vec![8]
        }));
        let mut failed = false;
        while let Ok(event) = node.events.try_recv() {
            failed |= matches!(event, Event::Failed(_));
        }
        assert!(failed);
        assert_eq!(driver.id, 42);
        drop(node);
        assert!(driver.commands.is_closed());
    }
}

#[cfg(any(target_os = "linux", target_os = "macos", test))]
mod beacon;
#[cfg(target_os = "linux")]
mod bluetooth;
#[cfg(target_os = "macos")]
mod bluetooth_apple;
#[cfg(target_os = "windows")]
mod bluetooth_windows;
#[cfg(any(target_os = "windows", test))]
mod rfcomm;
#[cfg(any(target_os = "macos", target_os = "windows", test))]
mod streams;
mod wire;

/// Start native Bluetooth-only discovery and reliable message links.
/// Apple uses BLE L2CAP; Windows uses classic Bluetooth RFCOMM.
/// # Errors
/// Reports an invalid identity or failure to start the native I/O owner.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub fn bluetooth(id: u64, protocol: u8) -> std::io::Result<Node> {
    if id == 0 || id >= (1 << 48) {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let (node, driver) = channels(id);
    std::thread::Builder::new()
        .name("nfm-bluetooth".into())
        .spawn(move || {
            #[cfg(target_os = "macos")]
            let result = futures::executor::block_on(bluetooth_apple::run(&driver, protocol));
            #[cfg(target_os = "windows")]
            let result = futures::executor::block_on(bluetooth_windows::run(&driver, protocol));
            if let Err(error) = result {
                let _ = driver
                    .events
                    .force_send(Event::Failed(format!("Bluetooth unavailable: {error}")));
            }
        })?;
    Ok(node)
}
/// Start native BLE discovery and credit-based L2CAP message links.
/// # Errors
/// Reports invalid identity or failure to start the I/O executor.
#[cfg(target_os = "linux")]
pub fn bluetooth(id: u64, protocol: u8) -> std::io::Result<Node> {
    if id == 0 || id >= (1 << 48) {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let (node, driver) = channels(id);
    nfm_runtime::spawn(async move {
        if let Err(error) = bluetooth::run(&driver, protocol).await {
            driver.publish(Event::Failed(format!("Bluetooth unavailable: {error}")));
        }
    })?
    .forget();
    Ok(node)
}
