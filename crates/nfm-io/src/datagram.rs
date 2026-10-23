use super::wake::Wake;
use async_channel::{Receiver, Sender};
use futures::future::{poll_fn, select};
use std::{
    io,
    net::SocketAddr,
    sync::Arc,
    task::{Context, Poll},
};
/// The only UDP-specific operations an executor adapter supplies.
pub trait DatagramIo: Send + Sync + 'static {
    fn poll_receive(
        &self,
        cx: &mut Context<'_>,
        buffer: &mut [u8],
    ) -> Poll<io::Result<(usize, SocketAddr)>>;
    fn poll_send(
        &self,
        cx: &mut Context<'_>,
        buffer: &[u8],
        target: SocketAddr,
    ) -> Poll<io::Result<usize>>;
}
pub struct DatagramPort {
    limit: usize,
    address: SocketAddr,
    incoming: Receiver<io::Result<(Vec<u8>, SocketAddr)>>,
    outgoing: Sender<(Vec<u8>, SocketAddr)>,
    wake: Arc<Wake>,
}
impl DatagramPort {
    #[must_use]
    pub fn local_addr(&self) -> SocketAddr {
        self.address
    }
    /// # Errors
    /// Reports `WouldBlock` on an empty mailbox or an asynchronous socket error.
    pub fn recv_from(&self, buffer: &mut [u8]) -> io::Result<(usize, SocketAddr)> {
        let (packet, source) = super::receive(&self.incoming, &self.wake)?;
        let len = packet.len().min(buffer.len());
        buffer[..len].copy_from_slice(&packet[..len]);
        Ok((len, source))
    }
    /// Discard only the currently queued arrivals when beginning a new session.
    /// In-flight datagrams remain subject to the owner's session identity checks.
    pub fn discard_received(&self) {
        for _ in 0..self.incoming.len() {
            let _ = self.incoming.try_recv();
        }
    }
    /// # Errors
    /// Reports bounded outgoing backpressure or a closed transport.
    pub fn send_to(&self, bytes: &[u8], target: SocketAddr) -> io::Result<usize> {
        if bytes.len() > self.limit {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.wake.register();
        self.outgoing
            .try_send((bytes.to_vec(), target))
            .map_err(|error| {
                if error.is_full() {
                    super::empty()
                } else {
                    super::disconnected()
                }
            })?;
        Ok(bytes.len())
    }
}
/// Incoming packets are bounded by both queue length and maximum retained size.
/// Oversized datagrams are truncated; protocol owners must reject their length.
pub fn datagrams<S: DatagramIo>(
    socket: S,
    address: SocketAddr,
    limit: usize,
) -> (DatagramPort, impl std::future::Future<Output = ()> + Send) {
    let (sender, incoming) = async_channel::bounded(256);
    let (outgoing, receiver) = async_channel::bounded::<(Vec<u8>, SocketAddr)>(256);
    let wake = Arc::new(Wake::default());
    let port = DatagramPort {
        limit,
        address,
        incoming,
        outgoing,
        wake: wake.clone(),
    };
    let run = async move {
        let reading = async {
            loop {
                let mut bytes = vec![0; limit];
                let result = poll_fn(|cx| socket.poll_receive(cx, &mut bytes)).await;
                match result {
                    Ok((len, source)) => {
                        bytes.truncate(len);
                        if sender.send(Ok((bytes, source))).await.is_err() {
                            return;
                        }
                        wake.notify();
                    }
                    Err(error) => {
                        let _ = sender.send(Err(error)).await;
                        wake.notify();
                        return;
                    }
                }
            }
        };
        let writing = async {
            while let Ok((bytes, target)) = receiver.recv().await {
                if let Err(error) = poll_fn(|cx| socket.poll_send(cx, &bytes, target)).await {
                    let _ = sender.send(Err(error)).await;
                    wake.notify();
                    return;
                }
                wake.notify();
            }
        };
        let closed = sender.closed();
        futures::pin_mut!(reading, writing, closed);
        let both = select(reading, writing);
        futures::pin_mut!(both);
        let _ = select(both, closed).await;
    };
    (port, run)
}
