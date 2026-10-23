use futures::stream::unfold;
use nfm_io::{DatagramIo, DatagramPort, ListenerPort, StreamPort};
use std::{
    io,
    net::{SocketAddr, ToSocketAddrs},
    ops::Deref,
    task::{Context, Poll},
};
use tokio_util::compat::TokioAsyncReadCompatExt;
pub struct TcpListener(ListenerPort);
impl TcpListener {
    /// # Errors
    /// Reports bind or reactor-registration failure.
    pub fn bind(address: impl ToSocketAddrs) -> io::Result<Self> {
        let raw = std::net::TcpListener::bind(address)?;
        raw.set_nonblocking(true)?;
        let address = raw.local_addr()?;
        let listener = {
            let _guard = super::runtime()?.enter();
            tokio::net::TcpListener::from_std(raw)?
        };
        let connections = unfold(listener, |listener| async move {
            let accepted = match listener.accept().await {
                Ok((stream, address)) => adapt_stream(stream).map(|stream| (stream, address)),
                Err(error) => Err(error),
            };
            Some((accepted, listener))
        });
        let (port, run) = nfm_io::accept(address, connections);
        super::spawn(run)?.detach();
        Ok(Self(port))
    }
    /// # Errors
    /// Retains the socket-style address interface used by protocol owners.
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        Ok(self.0.local_addr())
    }
}
impl Deref for TcpListener {
    type Target = ListenerPort;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
fn adapt_stream(stream: tokio::net::TcpStream) -> io::Result<StreamPort> {
    stream.set_nodelay(true)?;
    let address = stream.local_addr()?;
    let (port, run) = nfm_io::connection(stream.compat(), address);
    super::spawn(run)?.detach();
    Ok(port)
}
/// Adopt an already reserved native socket; no reads or writes use std I/O.
/// # Errors
/// Reports nonblocking or reactor registration failures.
pub fn stream(stream: std::net::TcpStream) -> io::Result<StreamPort> {
    stream.set_nonblocking(true)?;
    let socket = {
        let _guard = super::runtime()?.enter();
        tokio::net::TcpStream::from_std(stream)?
    };
    adapt_stream(socket)
}
/// # Errors
/// Reports connection failure or the bounded reconnect deadline expiring.
pub async fn connect(address: SocketAddr, retry: bool) -> io::Result<StreamPort> {
    nfm_io::connect(
        address,
        retry,
        |address| async move { adapt_stream(tokio::net::TcpStream::connect(address).await?) },
        super::sleep,
    )
    .await
}

#[derive(Clone)]
pub struct UdpSocket(std::sync::Arc<DatagramPort>);
impl UdpSocket {
    /// # Errors
    /// Reports bind or reactor registration failures.
    pub fn bind(address: impl ToSocketAddrs) -> io::Result<Self> {
        Self::from_std(std::net::UdpSocket::bind(address)?)
    }
    /// # Errors
    /// Reports nonblocking or reactor registration failures.
    pub fn from_std(socket: std::net::UdpSocket) -> io::Result<Self> {
        socket.set_nonblocking(true)?;
        let address = socket.local_addr()?;
        let socket = {
            let _guard = super::runtime()?.enter();
            tokio::net::UdpSocket::from_std(socket)?
        };
        let (port, run) = nfm_io::datagrams(Udp(socket), address, 2048);
        super::spawn(run)?.detach();
        Ok(Self(std::sync::Arc::new(port)))
    }
    /// # Errors
    /// Retains the socket-style address interface used by protocol owners.
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        Ok(self.0.local_addr())
    }
}
impl Deref for UdpSocket {
    type Target = DatagramPort;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
struct Udp(tokio::net::UdpSocket);
impl DatagramIo for Udp {
    fn poll_receive(
        &self,
        cx: &mut Context<'_>,
        buffer: &mut [u8],
    ) -> Poll<io::Result<(usize, SocketAddr)>> {
        let mut read = tokio::io::ReadBuf::new(buffer);
        self.0
            .poll_recv_from(cx, &mut read)
            .map(|result| result.map(|source| (read.filled().len(), source)))
    }
    fn poll_send(
        &self,
        cx: &mut Context<'_>,
        buffer: &[u8],
        target: SocketAddr,
    ) -> Poll<io::Result<usize>> {
        self.0.poll_send_to(cx, buffer, target)
    }
}
