//! Bounded socket mailboxes and runtime-independent concurrent I/O. Simulation
//! and protocol owners drain mailboxes synchronously; adapters only supply I/O.
mod connect;
pub use connect::connect;
mod mailbox;
pub use mailbox::{Receiver, Sender, mailbox};
mod datagram;
mod stream;
mod task;
mod wake;
pub use datagram::{DatagramIo, DatagramPort, datagrams};
use std::io;
pub use stream::{ListenerPort, StreamPort, accept, connection};
pub use task::Task;
pub use wake::{drive, scope};
fn disconnected() -> io::Error {
    io::ErrorKind::BrokenPipe.into()
}
fn empty() -> io::Error {
    io::ErrorKind::WouldBlock.into()
}
fn receive<T>(
    receiver: &async_channel::Receiver<io::Result<T>>,
    wake: &wake::Wake,
) -> io::Result<T> {
    wake.register();
    match receiver.try_recv() {
        Ok(value) => {
            if !receiver.is_empty() {
                wake.notify();
            }
            value
        }
        Err(async_channel::TryRecvError::Empty) => Err(empty()),
        Err(async_channel::TryRecvError::Closed) => Err(disconnected()),
    }
}
