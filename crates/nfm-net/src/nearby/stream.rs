use super::{Hub, State, allocate, check};
use crate::NativeAddress;
use futures::task::AtomicWaker;
use nfm_io::{Polled, Ready};
use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context as TaskContext, Poll},
};

pub struct Stream {
    pub(super) io: Option<Polled<yamux::Stream>>,
    pub(super) hub: Hub,
    pub(super) local: NativeAddress,
    pub(super) remote: NativeAddress,
}
impl Stream {
    fn io(&mut self) -> &mut Polled<yamux::Stream> {
        self.io.as_mut().expect("live stream")
    }

    #[must_use]
    pub fn local_addr(&self) -> NativeAddress {
        self.local
    }
    #[must_use]
    pub fn peer_addr(&self) -> NativeAddress {
        self.remote
    }
    #[must_use]
    pub fn hub(&self) -> Hub {
        self.hub.clone()
    }
}
impl Read for Stream {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.io().read(bytes)
    }
}
impl Write for Stream {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.io().write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.io().flush()
    }
}
impl Ready for Stream {
    fn poll_ready(&mut self, cx: &mut TaskContext<'_>) -> Poll<()> {
        self.io().poll_ready(cx)
    }
}
pub(super) struct ListenerState {
    closed: AtomicBool,
    pub waker: AtomicWaker,
    accepted: Mutex<VecDeque<Stream>>,
}
impl ListenerState {
    pub fn push(&self, stream: Stream) -> io::Result<()> {
        let mut pending = self.accepted.lock().unwrap();
        if self.closed.load(Ordering::Acquire) {
            return Err(io::ErrorKind::ConnectionRefused.into());
        }
        if pending.len() >= 32 {
            return Err(io::Error::other("Nearby accept queue is full"));
        }
        pending.push_back(stream);
        self.waker.wake();
        Ok(())
    }
}
pub struct Listener {
    hub: Hub,
    state: Arc<ListenerState>,
    port: u16,
}
impl Listener {
    #[must_use]
    pub fn local_addr(&self) -> NativeAddress {
        NativeAddress {
            node: self.hub.id(),
            port: self.port,
        }
    }
    #[must_use]
    pub fn hub(&self) -> Hub {
        self.hub.clone()
    }
    /// # Errors
    /// Returns `WouldBlock` when no native control stream is ready.
    /// # Panics
    /// Panics if an I/O worker panicked while holding shared transport state.
    pub fn accept(&mut self) -> io::Result<(Stream, NativeAddress)> {
        if let Some(stream) = self.state.accepted.lock().unwrap().pop_front() {
            let peer = stream.peer_addr();
            return Ok((stream, peer));
        }
        check(&self.hub.0.state.lock().unwrap())?;
        Err(io::ErrorKind::WouldBlock.into())
    }
}
impl Ready for Listener {
    fn poll_ready(&mut self, cx: &mut TaskContext<'_>) -> Poll<()> {
        self.state.waker.register(cx.waker());
        if !self.state.accepted.lock().unwrap().is_empty()
            || self.hub.0.state.lock().unwrap().error.is_some()
        {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}
pub(super) fn listen(hub: Hub, port: u16) -> io::Result<Listener> {
    let state = Arc::new(ListenerState {
        closed: AtomicBool::new(false),
        accepted: Mutex::default(),
        waker: AtomicWaker::new(),
    });
    let chosen = {
        let mut shared = hub.0.state.lock().unwrap();
        check(&shared)?;
        let State {
            next_port,
            listeners,
            ..
        } = &mut *shared;
        let port = allocate(next_port, listeners, port)?;
        listeners.insert(port, Arc::downgrade(&state));
        port
    };
    Ok(Listener {
        hub,
        state,
        port: chosen,
    })
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.state.closed.store(true, Ordering::Release);
        let mut shared = self.hub.0.state.lock().unwrap();
        if shared
            .listeners
            .get(&self.port)
            .is_some_and(|s| s.ptr_eq(&Arc::downgrade(&self.state)))
        {
            shared.listeners.remove(&self.port);
        }
        drop(shared);
        self.state.accepted.lock().unwrap().clear();
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let Some(io) = self.io.take() else {
            return;
        };
        let mut stream = io.into_inner();
        let hub = self.hub.clone();
        // A native session owns queued reliable bytes. Retain it until the peer
        // closes its stream, so dropping the UI cannot discard a final Leave.
        if let Ok(task) = nfm_runtime::spawn(async move {
            use futures::io::{AsyncReadExt, AsyncWriteExt};
            let closing = async {
                stream.close().await?;
                let mut bytes = [0; 4096];
                while stream.read(&mut bytes).await? != 0 {}
                Ok::<_, io::Error>(())
            };
            let timer = nfm_runtime::sleep(std::time::Duration::from_secs(10));
            futures::pin_mut!(closing, timer);
            let _ = futures::future::select(closing, timer).await;
            drop(hub);
        }) {
            task.forget();
        }
    }
}
