//! Reliable control streams and best-effort packets on one native session.
//! Yamux owns reliable multiplexing/flow control. Simulation never sees this I/O.
pub mod bootstrap;
mod datagram;
mod driver;
mod mux;
mod relay;
mod stream;
use crate::NativeAddress;
pub use datagram::Datagram;
use datagram::DatagramState;
use futures::channel::oneshot;
use nfm_nearby::{direct::Advertisement, radio};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::{Arc, Mutex, Weak},
};
use stream::ListenerState;
pub use stream::{Listener, Stream};

const MAX_PORTS: usize = 256;
const MAX_PACKET: usize = 2048;
const PIPE_MESSAGES: usize = 128;
const OUTGOING: usize = 256;
const MAX_STREAMS: usize = 4;
const RECEIVE_WINDOW: usize = MAX_STREAMS * 256 * 1024;
type Reply = oneshot::Sender<io::Result<Stream>>;
pub(super) enum Out {
    Disconnected(u64),
    Packet {
        peer: u64,
        reliable: bool,
        bytes: Vec<u8>,
    },
    Open {
        peer: u64,
        port: u16,
        reply: Reply,
    },
    Command(radio::Command),
}
#[derive(Default)]
struct State {
    relay: Option<relay::Relay>,
    #[cfg(target_os = "linux")]
    host_pairing: Option<radio::HostPairing>,
    error: Option<String>,
    listeners: BTreeMap<u16, Weak<ListenerState>>,
    datagrams: BTreeMap<u16, Weak<DatagramState>>,
    discovered: BTreeMap<u64, Advertisement>,
    hotspots: BTreeSet<u64>,
    next_port: u16,
}
struct Context {
    bluetooth: bool,
    id: u64,
    state: Arc<Mutex<State>>,
    outgoing: flume::Sender<Out>,
    task: Mutex<Option<nfm_runtime::Task<()>>>,
}
#[derive(Clone)]
pub struct Hub(Arc<Context>);
impl Hub {
    /// # Panics
    /// Panics if an I/O worker panicked while holding shared transport state.
    #[cfg(target_os = "linux")]
    #[must_use]
    pub fn host_pairing(&self) -> Option<radio::HostPairing> {
        self.0.state.lock().unwrap().host_pairing
    }

    /// # Errors
    /// Reports failure to start the native I/O driver.
    /// # Panics
    /// Panics if an I/O worker panicked while holding shared transport state.
    pub fn new(node: radio::Node, protocol: u8) -> io::Result<Self> {
        Self::start(node, protocol, false)
    }
    /// Use the lobby listener to forward race inputs between Bluetooth guests.
    /// # Errors
    /// Reports failure to start the native I/O driver.
    pub fn bluetooth(node: radio::Node, protocol: u8) -> io::Result<Self> {
        Self::start(node, protocol, true)
    }
    pub(crate) fn uses_relay(&self) -> bool {
        self.0.bluetooth
    }
    pub(crate) fn configure_race(&self, host: u64, members: &[crate::lobby::Member]) {
        if self.uses_relay() {
            self.0.state.lock().unwrap().relay = Some(relay::Relay::new(host, members));
        }
    }
    pub(crate) fn end_race(&self) {
        self.0.state.lock().unwrap().relay = None;
    }
    fn start(node: radio::Node, protocol: u8, bluetooth: bool) -> io::Result<Self> {
        if node.id == 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let (outgoing, incoming) = flume::bounded(OUTGOING);
        let state = Arc::new(Mutex::new(State::default()));
        let hub = Self(Arc::new(Context {
            id: node.id,
            bluetooth,
            state: state.clone(),
            outgoing,
            task: Mutex::default(),
        }));
        let context = Arc::downgrade(&hub.0);
        let task = nfm_runtime::spawn(async move {
            let result = driver::run(node, protocol, state.clone(), context, incoming).await;
            fail(
                &state,
                result
                    .err()
                    .map_or_else(|| "Nearby transport closed".into(), |e| e.to_string()),
            );
        })?;
        *hub.0.task.lock().unwrap() = Some(task);
        Ok(hub)
    }
    /// A failed native driver is visible to the menu even before joining a room.
    #[must_use]
    /// # Panics
    /// Panics if an I/O worker panicked while holding shared transport state.
    pub fn error(&self) -> Option<String> {
        self.0.state.lock().unwrap().error.clone()
    }
    #[must_use]
    pub fn id(&self) -> u64 {
        self.0.id
    }
    #[must_use]
    /// # Panics
    /// Panics if an I/O worker panicked while holding shared transport state.
    pub fn games(&self) -> Vec<(NativeAddress, Advertisement, bool)> {
        let state = self.0.state.lock().unwrap();
        state
            .discovered
            .iter()
            .map(|(peer, info)| {
                (
                    NativeAddress {
                        node: *peer,
                        port: info.port,
                    },
                    info.clone(),
                    state.hotspots.contains(peer),
                )
            })
            .collect()
    }
    /// # Errors
    /// Reports backpressure or a closed native owner.
    pub fn command(&self, command: radio::Command) -> io::Result<()> {
        send(&self.0.outgoing, Out::Command(command))
    }
    /// # Errors
    /// Reports invitation rejection, closure or a missing remote service.
    pub async fn connect(&self, destination: NativeAddress) -> io::Result<Stream> {
        if destination.node == self.id() || destination.node == 0 || destination.port == 0 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let (reply, receiver) = oneshot::channel();
        self.0
            .outgoing
            .send_async(Out::Open {
                peer: destination.node,
                port: destination.port,
                reply,
            })
            .await
            .map_err(|_| closed())?;
        receiver.await.map_err(|_| closed())?
    }
    /// # Errors
    /// Reports an occupied service port or a closed session.
    pub fn listen(&self, port: u16) -> io::Result<Listener> {
        stream::listen(self.clone(), port)
    }
    /// # Errors
    /// Reports an occupied datagram port or a closed session.
    pub fn bind(&self, port: u16) -> io::Result<Datagram> {
        datagram::bind(self.clone(), port)
    }
}
fn closed() -> io::Error {
    io::ErrorKind::BrokenPipe.into()
}
fn send(sender: &flume::Sender<Out>, packet: Out) -> io::Result<()> {
    sender.try_send(packet).map_err(|e| match e {
        flume::TrySendError::Full(_) => io::ErrorKind::WouldBlock.into(),
        flume::TrySendError::Disconnected(_) => closed(),
    })
}
fn allocate<T>(next: &mut u16, entries: &mut BTreeMap<u16, Weak<T>>, port: u16) -> io::Result<u16> {
    entries.retain(|_, slot| slot.strong_count() != 0);
    if entries.len() >= MAX_PORTS {
        return Err(io::Error::other("Too many nearby services"));
    }
    if port != 0 {
        return if entries.contains_key(&port) {
            Err(io::ErrorKind::AddrInUse.into())
        } else {
            Ok(port)
        };
    }
    for _ in 0..u16::MAX {
        *next = next.wrapping_add(1).max(1);
        if !entries.contains_key(next) {
            return Ok(*next);
        }
    }
    Err(io::ErrorKind::AddrNotAvailable.into())
}
fn fail(state: &Mutex<State>, error: String) {
    let mut state = state.lock().unwrap();
    state.error.get_or_insert(error);
    for listener in state.listeners.values().filter_map(Weak::upgrade) {
        listener.waker.wake();
    }
    for socket in state.datagrams.values().filter_map(Weak::upgrade) {
        socket.waker.wake();
    }
}
fn check(state: &State) -> io::Result<()> {
    state
        .error
        .as_ref()
        .map_or(Ok(()), |error| Err(io::Error::other(error.clone())))
}

#[cfg(test)]
mod tests;
