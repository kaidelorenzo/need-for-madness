//! Nonblocking use of the library's safe Foundation stream handles.
//! `CoreBluetooth` owns these streams on one I/O thread. A bounded readiness
//! timer is used because the wrapper does not expose stream readiness callbacks.
use corebluetooth::{InputStreamHandle, L2capChannel, OutputStreamHandle, StreamStatus};
use futures::io::{AsyncRead, AsyncWrite};
use std::{
    future::Future,
    io,
    pin::Pin,
    task::{Context, Poll},
    time::Duration,
};
type Readiness = Option<Pin<Box<dyn Future<Output = ()>>>>;
pub(super) struct Socket {
    _channel: L2capChannel,
    input: InputStreamHandle,
    output: OutputStreamHandle,
    read_wait: Readiness,
    write_wait: Readiness,
}
impl Socket {
    pub fn new(channel: L2capChannel) -> Self {
        let input = channel.input_stream();
        let output = channel.output_stream();
        input.open();
        output.open();
        Self {
            _channel: channel,
            input,
            output,
            read_wait: None,
            write_wait: None,
        }
    }
}
impl Drop for Socket {
    fn drop(&mut self) {
        self.input.close();
        self.output.close();
    }
}
fn wait(timer: &mut Readiness, cx: &mut Context<'_>) -> Poll<io::Result<usize>> {
    if timer
        .as_mut()
        .is_some_and(|f| f.as_mut().poll(cx).is_ready())
    {
        *timer = None;
    }
    if timer.is_none() {
        *timer = Some(Box::pin(nfm_runtime::sleep(Duration::from_millis(2))));
    }
    let _ = timer.as_mut().unwrap().as_mut().poll(cx);
    Poll::Pending
}
impl AsyncRead for Socket {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &mut [u8],
    ) -> Poll<io::Result<usize>> {
        if bytes.is_empty() {
            return Poll::Ready(Ok(0));
        }
        if self.input.has_bytes_available() {
            self.read_wait = None;
            return Poll::Ready(self.input.read(bytes).map_err(io::Error::other));
        }
        match self.input.status() {
            StreamStatus::AtEnd | StreamStatus::Closed => Poll::Ready(Ok(0)),
            StreamStatus::Error => {
                Poll::Ready(Err(io::Error::other("Bluetooth input stream failed")))
            }
            _ => wait(&mut self.read_wait, cx),
        }
    }
}
impl AsyncWrite for Socket {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        if bytes.is_empty() {
            return Poll::Ready(Ok(0));
        }
        if self.output.has_space_available() {
            let count = self.output.write(bytes).map_err(io::Error::other)?;
            if count != 0 {
                self.write_wait = None;
                return Poll::Ready(Ok(count));
            }
        }
        match self.output.status() {
            StreamStatus::AtEnd | StreamStatus::Closed | StreamStatus::Error => {
                Poll::Ready(Err(io::ErrorKind::BrokenPipe.into()))
            }
            _ => wait(&mut self.write_wait, cx),
        }
    }
    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
    fn poll_close(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.input.close();
        self.output.close();
        Poll::Ready(Ok(()))
    }
}
