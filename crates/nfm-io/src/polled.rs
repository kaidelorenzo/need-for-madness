//! Nonblocking std I/O over an async stream, with readiness forwarding.
//! A stable waker preserves notifications between a try-I/O call and `poll_ready`.
use crate::Ready;
use futures::{
    io::{AsyncRead, AsyncWrite},
    task::{ArcWake, AtomicWaker, waker_ref},
};
use std::{
    io::{self, Read, Write},
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    task::{Context, Poll},
};

#[derive(Default)]
struct Signal {
    notified: AtomicBool,
    waiter: AtomicWaker,
}
impl ArcWake for Signal {
    fn wake_by_ref(signal: &Arc<Self>) {
        signal.notified.store(true, Ordering::Release);
        signal.waiter.wake();
    }
}
pub struct Polled<S> {
    stream: S,
    signal: Arc<Signal>,
}
impl<S> Polled<S> {
    #[must_use]
    pub fn into_inner(self) -> S {
        self.stream
    }
    pub fn new(stream: S) -> Self {
        Self {
            stream,
            signal: Arc::default(),
        }
    }
}
impl<S: AsyncRead + Unpin> Read for Polled<S> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let waker = waker_ref(&self.signal);
        match Pin::new(&mut self.stream).poll_read(&mut Context::from_waker(&waker), bytes) {
            Poll::Ready(result) => result,
            Poll::Pending => Err(io::ErrorKind::WouldBlock.into()),
        }
    }
}
impl<S: AsyncWrite + Unpin> Write for Polled<S> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let waker = waker_ref(&self.signal);
        match Pin::new(&mut self.stream).poll_write(&mut Context::from_waker(&waker), bytes) {
            Poll::Ready(result) => result,
            Poll::Pending => Err(io::ErrorKind::WouldBlock.into()),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        let waker = waker_ref(&self.signal);
        match Pin::new(&mut self.stream).poll_flush(&mut Context::from_waker(&waker)) {
            Poll::Ready(result) => result,
            Poll::Pending => Err(io::ErrorKind::WouldBlock.into()),
        }
    }
}
impl<S> Ready for Polled<S> {
    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        self.signal.waiter.register(cx.waker());
        if self.signal.notified.swap(false, Ordering::AcqRel) {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::{Stream, channel::mpsc};
    struct Reader(mpsc::Receiver<u8>);
    impl AsyncRead for Reader {
        fn poll_read(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            out: &mut [u8],
        ) -> Poll<io::Result<usize>> {
            if out.is_empty() {
                return Poll::Ready(Ok(0));
            }
            match Pin::new(&mut self.0).poll_next(cx) {
                Poll::Ready(Some(byte)) => {
                    out[0] = byte;
                    Poll::Ready(Ok(1))
                }
                Poll::Ready(None) => Poll::Ready(Ok(0)),
                Poll::Pending => Poll::Pending,
            }
        }
    }
    #[test]
    fn a_notification_before_readiness_registration_is_not_lost() {
        let (mut tx, rx) = mpsc::channel(1);
        let mut stream = Polled::new(Reader(rx));
        let mut bytes = [0; 1];
        assert_eq!(
            stream.read(&mut bytes).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        tx.try_send(42).unwrap();
        let mut cx = Context::from_waker(futures::task::noop_waker_ref());
        assert!(stream.poll_ready(&mut cx).is_ready());
        assert_eq!(stream.read(&mut bytes).unwrap(), 1);
        assert_eq!(bytes, [42]);
        assert_eq!(
            stream.read(&mut bytes).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert!(stream.poll_ready(&mut cx).is_pending());
        drop(tx);
        assert!(stream.poll_ready(&mut cx).is_ready());
        assert_eq!(stream.read(&mut bytes).unwrap(), 0);
    }
}
