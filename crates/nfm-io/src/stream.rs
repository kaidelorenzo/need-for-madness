use super::wake::Wake;
use async_channel::{Receiver, Sender};
use futures::{
    Stream, StreamExt,
    future::select,
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
};
use std::{
    io::{self, Read, Write},
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
const CHUNK: usize = 64 * 1024;
const QUEUE: usize = 4;
pub struct StreamPort {
    address: SocketAddr,
    incoming: Receiver<io::Result<Vec<u8>>>,
    outgoing: Sender<Vec<u8>>,
    buffer: Vec<u8>,
    offset: usize,
    pending: Arc<AtomicUsize>,
    wake: Arc<Wake>,
    eof: bool,
}
impl StreamPort {
    /// # Errors
    /// Returns the address retained when the native socket was registered.
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        Ok(self.address)
    }

    #[must_use]
    pub fn flushed(&self) -> bool {
        self.wake.register();
        self.pending.load(Ordering::Acquire) == 0
    }
}
impl Read for StreamPort {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        if bytes.is_empty() || self.eof {
            return Ok(0);
        }
        if self.offset == self.buffer.len() {
            self.buffer = super::receive(&self.incoming, &self.wake)?;
            self.offset = 0;
            if self.buffer.is_empty() {
                self.eof = true;
                return Ok(0);
            }
        }
        let len = bytes.len().min(self.buffer.len() - self.offset);
        bytes[..len].copy_from_slice(&self.buffer[self.offset..self.offset + len]);
        self.offset += len;
        if self.offset < self.buffer.len() {
            self.wake.notify();
        }
        Ok(len)
    }
}
impl Write for StreamPort {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.wake.register();
        if bytes.is_empty() {
            return Ok(0);
        }
        let count = bytes.len().min(CHUNK);
        self.pending.fetch_add(count, Ordering::AcqRel);
        if let Err(error) = self.outgoing.try_send(bytes[..count].to_vec()) {
            self.pending.fetch_sub(count, Ordering::AcqRel);
            return Err(if error.is_full() {
                super::empty()
            } else {
                super::disconnected()
            });
        }
        Ok(count)
    }
    fn flush(&mut self) -> io::Result<()> {
        if self.flushed() {
            Ok(())
        } else {
            Err(super::empty())
        }
    }
}
/// Pump both halves concurrently with bounded backpressure. Dropping the port
/// closes its mailboxes, allowing the adapter to release the underlying socket.
pub fn connection<S>(
    stream: S,
    address: SocketAddr,
) -> (StreamPort, impl std::future::Future<Output = ()> + Send)
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (input, incoming) = async_channel::bounded(QUEUE);
    let (outgoing, output) = async_channel::bounded::<Vec<u8>>(QUEUE);
    let pending = Arc::new(AtomicUsize::new(0));
    let wake = Arc::new(Wake::default());
    let port = StreamPort {
        address,
        incoming,
        outgoing,
        buffer: Vec::new(),
        offset: 0,
        pending: pending.clone(),
        wake: wake.clone(),
        eof: false,
    };
    let (mut reader, mut writer) = stream.split();
    let read_input = input.clone();
    let read_wake = wake.clone();
    let read = async move {
        loop {
            let mut bytes = vec![0; CHUNK];
            let result = reader.read(&mut bytes).await;
            let terminal = match result {
                Ok(len) => {
                    bytes.truncate(len);
                    len == 0
                }
                Err(error) => {
                    let _ = read_input.send(Err(error)).await;
                    read_wake.notify();
                    return;
                }
            };
            if read_input.send(Ok(bytes)).await.is_err() {
                return;
            }
            read_wake.notify();
            if terminal {
                // EOF closes the read half, not the writer. Keep pending replies
                // alive until the protocol owner releases the connection.
                read_input.closed().await;
                return;
            }
        }
    };
    let write = async move {
        while let Ok(bytes) = output.recv().await {
            if let Err(error) = writer.write_all(&bytes).await {
                let _ = input.send(Err(error)).await;
                wake.notify();
                return;
            }
            pending.fetch_sub(bytes.len(), Ordering::AcqRel);
            wake.notify();
        }
        let _ = writer.close().await;
    };
    (port, async move {
        futures::pin_mut!(read, write);
        let _ = select(read, write).await;
    })
}
pub struct ListenerPort {
    address: SocketAddr,
    incoming: Receiver<io::Result<(StreamPort, SocketAddr)>>,
    wake: Arc<Wake>,
}
impl ListenerPort {
    /// # Errors
    /// Reports `WouldBlock` when there is no accepted connection, or listener failure.
    pub fn accept(&self) -> io::Result<(StreamPort, SocketAddr)> {
        super::receive(&self.incoming, &self.wake)
    }
    #[must_use]
    pub fn local_addr(&self) -> SocketAddr {
        self.address
    }
}
/// Accept independently of domain polling. A closed port cancels the pending
/// accept, so an idle listener does not keep a bound socket alive indefinitely.
pub fn accept<S>(
    address: SocketAddr,
    connections: S,
) -> (ListenerPort, impl std::future::Future<Output = ()> + Send)
where
    S: Stream<Item = io::Result<(StreamPort, SocketAddr)>> + Send + 'static,
{
    let (sender, incoming) = async_channel::bounded(16);
    let wake = Arc::new(Wake::default());
    let port = ListenerPort {
        address,
        incoming,
        wake: wake.clone(),
    };
    let run = async move {
        futures::pin_mut!(connections);
        let serve = async {
            while let Some(connection) = connections.next().await {
                let terminal = connection.is_err();
                if sender.send(connection).await.is_err() {
                    return;
                }
                wake.notify();
                if terminal {
                    return;
                }
            }
        };
        let closed = sender.closed();
        futures::pin_mut!(serve, closed);
        let _ = select(serve, closed).await;
    };
    (port, run)
}
