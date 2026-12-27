use nfm_io::Ready;
use std::{
    io::{self, Read, Write},
    net::{SocketAddr, ToSocketAddrs},
    sync::Arc,
    task::{Context, Poll},
};
/// Direct nonblocking I/O: no socket pumps, user-space packet queues or copies.
pub struct TcpStream {
    socket: tokio::net::TcpStream,
    reading: bool,
    writing: bool,
}
impl TcpStream {
    /// # Errors
    /// Reports socket endpoint inspection failure.
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.socket.local_addr()
    }
    /// # Errors
    /// Reports failure to inspect the connected remote endpoint.
    pub fn peer_addr(&self) -> io::Result<SocketAddr> {
        self.socket.peer_addr()
    }
}
impl Read for TcpStream {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        if bytes.is_empty() {
            return Ok(0);
        }
        let result = self.socket.try_read(bytes);
        self.reading = !matches!(result, Ok(0));
        result
    }
}
impl Write for TcpStream {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let result = self.socket.try_write(bytes);
        self.writing = result
            .as_ref()
            .is_err_and(|e| e.kind() == io::ErrorKind::WouldBlock);
        result
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
impl Ready for TcpStream {
    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        let read = self.reading && self.socket.poll_read_ready(cx).is_ready();
        let write = self.writing && self.socket.poll_write_ready(cx).is_ready();
        if read || write {
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}
pub struct TcpListener {
    runtime: tokio::runtime::Handle,
    socket: tokio::net::TcpListener,
    accepted: Option<io::Result<(TcpStream, SocketAddr)>>,
}
impl TcpListener {
    /// # Errors
    /// Reports bind or reactor-registration failure.
    pub fn bind(address: impl ToSocketAddrs) -> io::Result<Self> {
        let raw = std::net::TcpListener::bind(address)?;
        raw.set_nonblocking(true)?;
        let _guard = super::runtime()?.enter();
        Ok(Self {
            runtime: super::runtime()?.handle().clone(),
            socket: tokio::net::TcpListener::from_std(raw)?,
            accepted: None,
        })
    }
    /// # Errors
    /// Reports an unavailable endpoint or listener failure.
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.socket.local_addr()
    }
    /// # Errors
    /// Reports `WouldBlock` if no connection is available.
    pub fn accept(&mut self) -> io::Result<(TcpStream, SocketAddr)> {
        let _guard = self.runtime.enter();
        if let Some(result) = self.accepted.take() {
            return result;
        }
        // A frame-loop caller does not have a task context. Async owners register
        // their real context in poll_ready after processing the current batch.
        let mut cx = Context::from_waker(futures::task::noop_waker_ref());
        match self.socket.poll_accept(&mut cx) {
            Poll::Ready(result) => {
                result.and_then(|(socket, address)| Ok((adapt_stream(socket)?, address)))
            }
            Poll::Pending => Err(io::ErrorKind::WouldBlock.into()),
        }
    }
}
// Accept readiness retains the accepted connection until the next protocol pass.
// Using a native readiness poll here would otherwise consume the connection.
pub struct UdpSocket(Arc<tokio::net::UdpSocket>);
impl Clone for UdpSocket {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl UdpSocket {
    /// # Errors
    /// Reports bind or reactor-registration failure.
    pub fn bind(address: impl ToSocketAddrs) -> io::Result<Self> {
        Self::from_std(std::net::UdpSocket::bind(address)?)
    }
    /// # Errors
    /// Reports nonblocking or reactor-registration failure.
    pub fn from_std(socket: std::net::UdpSocket) -> io::Result<Self> {
        socket.set_nonblocking(true)?;
        let _guard = super::runtime()?.enter();
        Ok(Self(Arc::new(tokio::net::UdpSocket::from_std(socket)?)))
    }
    /// # Errors
    /// Reports an unavailable socket endpoint.
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.0.local_addr()
    }
    /// # Errors
    /// Reports `WouldBlock` if no packet is available, or a socket failure.
    pub fn recv_from(&self, bytes: &mut [u8]) -> io::Result<(usize, SocketAddr)> {
        self.0.try_recv_from(bytes)
    }
    /// # Errors
    /// Reports oversized packets, socket backpressure or a socket failure.
    pub fn send_to(&self, bytes: &[u8], target: SocketAddr) -> io::Result<usize> {
        if bytes.len() > 2048 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.0.try_send_to(bytes, target)
    }
    /// Clear old-session packets with a bounded amount of work.
    pub fn discard_received(&self) {
        let mut buffer = [0; 2048];
        for _ in 0..256 {
            if self.0.try_recv_from(&mut buffer).is_err() {
                break;
            }
        }
    }
}
impl Ready for UdpSocket {
    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        self.0.poll_recv_ready(cx).map(|_| ())
    }
}
fn adapt_stream(socket: tokio::net::TcpStream) -> io::Result<TcpStream> {
    socket.set_nodelay(true)?;
    Ok(TcpStream {
        socket,
        reading: true,
        writing: false,
    })
}
/// Adopt a reserved native socket.
/// # Errors
/// Reports nonblocking or reactor registration failures.
pub fn stream(stream: std::net::TcpStream) -> io::Result<TcpStream> {
    stream.set_nonblocking(true)?;
    let _guard = super::runtime()?.enter();
    adapt_stream(tokio::net::TcpStream::from_std(stream)?)
}
/// # Errors
/// Reports connection failure or the bounded reconnect deadline expiring.
pub async fn connect(address: SocketAddr, retry: bool) -> io::Result<TcpStream> {
    nfm_io::connect(
        address,
        retry,
        |address| async move { adapt_stream(tokio::net::TcpStream::connect(address).await?) },
        super::sleep,
    )
    .await
}

/// # Errors
/// Reports unavailable source addresses or connection failures on the selected network.
pub async fn connect_from(
    mut local: SocketAddr,
    address: SocketAddr,
    retry: bool,
) -> io::Result<TcpStream> {
    local.set_port(0);
    if local.ip().is_unspecified() || local.is_ipv4() != address.is_ipv4() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    nfm_io::connect(
        address,
        retry,
        |address| async move {
            let socket = if local.is_ipv4() {
                tokio::net::TcpSocket::new_v4()?
            } else {
                tokio::net::TcpSocket::new_v6()?
            };
            socket.bind(local)?;
            adapt_stream(socket.connect(address).await?)
        },
        super::sleep,
    )
    .await
}

/// Let Tokio resolve the hostname and try the returned addresses in order.
/// # Errors
/// Reports resolution/connection errors or expiration of the overall deadline.
pub async fn connect_host(host: String, port: u16) -> io::Result<TcpStream> {
    dial((host.as_str(), port)).await
}
async fn dial(address: impl tokio::net::ToSocketAddrs) -> io::Result<TcpStream> {
    let socket = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        tokio::net::TcpStream::connect(address),
    )
    .await
    .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "connection timed out"))??;
    adapt_stream(socket)
}

impl Ready for TcpListener {
    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        let _guard = self.runtime.enter();
        if self.accepted.is_some() {
            return Poll::Ready(());
        }
        match self.socket.poll_accept(cx) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(result) => {
                self.accepted =
                    Some(result.and_then(|(socket, address)| Ok((adapt_stream(socket)?, address))));
                Poll::Ready(())
            }
        }
    }
}

#[cfg(test)]
mod dial_tests {
    use super::*;
    #[test]
    fn tokio_tries_the_next_address_when_the_first_connection_fails() {
        super::super::block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let unavailable = tokio::net::TcpSocket::new_v6().unwrap();
            unavailable.bind("[::1]:0".parse().unwrap()).unwrap();
            let first = unavailable.local_addr().unwrap();
            let connected = dial(&[first, listener.local_addr().unwrap()][..])
                .await
                .unwrap();
            assert_eq!(
                connected.peer_addr().unwrap(),
                listener.local_addr().unwrap()
            );
        })
        .unwrap();
    }
}
