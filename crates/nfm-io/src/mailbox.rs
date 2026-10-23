//! Bounded messages across protocol owners and dedicated CPU workers.
use super::wake::Wake;
use std::sync::Arc;
pub struct Sender<T> {
    channel: async_channel::Sender<T>,
    wake: Arc<Wake>,
    writable: Arc<Wake>,
}
pub struct Receiver<T> {
    channel: async_channel::Receiver<T>,
    wake: Arc<Wake>,
    writable: Arc<Wake>,
}
#[must_use]
pub fn mailbox<T>(capacity: usize) -> (Sender<T>, Receiver<T>) {
    let (sender, receiver) = async_channel::bounded(capacity);
    let wake = Arc::new(Wake::default());
    let writable = Arc::new(Wake::default());
    (
        Sender {
            channel: sender,
            wake: wake.clone(),
            writable: writable.clone(),
        },
        Receiver {
            channel: receiver,
            wake,
            writable,
        },
    )
}
impl<T> Sender<T> {
    /// # Errors
    /// Reports a full or closed mailbox without blocking its owner.
    pub fn try_send(&self, message: T) -> Result<(), async_channel::TrySendError<T>> {
        self.writable.register();
        self.channel.try_send(message)?;
        self.wake.notify();
        Ok(())
    }
    pub fn wake(&self) {
        self.wake.notify();
    }
}
impl<T> Receiver<T> {
    /// # Errors
    /// Reports an empty or closed mailbox without blocking its owner.
    pub fn try_recv(&self) -> Result<T, async_channel::TryRecvError> {
        self.wake.register();
        let result = self.channel.try_recv();
        if result.is_ok() {
            self.writable.notify();
        }
        if !self.channel.is_empty() {
            self.wake.notify();
        }
        result
    }
}
