//! A lobby can still own streams when the app receives its exit event.
//! Stop the native workers first, then drain jobs scheduled by bond destructors.
use super::Command;
use std::{
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
static WORKERS: Mutex<Vec<async_channel::WeakReceiver<Command>>> = Mutex::new(Vec::new());
static PENDING: AtomicUsize = AtomicUsize::new(0);

pub(super) struct Pending;
impl Pending {
    pub(super) fn new() -> Self {
        PENDING.fetch_add(1, Ordering::SeqCst);
        Self
    }
}
impl Drop for Pending {
    fn drop(&mut self) {
        PENDING.fetch_sub(1, Ordering::SeqCst);
    }
}
pub(super) fn register(commands: &async_channel::Receiver<Command>) -> Pending {
    let mut workers = WORKERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    workers.retain(|w| w.upgrade().is_some());
    workers.push(commands.downgrade());
    Pending::new()
}

/// Stop all desktop Bluetooth sessions at process exit. Never wait on a frame.
pub fn shutdown_bluetooth() {
    let deadline = Instant::now() + Duration::from_secs(3);
    for worker in WORKERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .drain(..)
    {
        if let Some(commands) = worker.upgrade() {
            commands.close();
        }
    }
    while PENDING.load(Ordering::SeqCst) > 0 {
        if Instant::now() >= deadline {
            tracing::warn!(
                "Timed out waiting for Bluetooth shutdown and temporary pairing removal"
            );
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
#[test]
fn exit_waits_for_cleanup_started_during_stream_teardown() {
    let (node, driver) = super::channels(1);
    let worker = register(&driver.commands);
    let (tx, rx) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        assert!(driver.commands.recv_blocking().is_err());
        let cleanup = Pending::new();
        drop(worker);
        std::thread::sleep(Duration::from_millis(30));
        tx.send(()).unwrap();
        drop(cleanup);
    });
    shutdown_bluetooth();
    assert!(rx.try_recv().is_ok());
    assert!(node.commands.is_closed());
    thread.join().unwrap();
}
