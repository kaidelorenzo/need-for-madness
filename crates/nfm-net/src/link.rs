//! Transport adapters for ordinary IP and native nearby services.
mod wifi;
use crate::NativeAddress;
use nfm_io::Ready;
use serde::{Deserialize, Serialize};
use std::{
    fmt,
    io::{self, Read, Write},
    net::SocketAddr,
    task::{Context, Poll},
};
pub use wifi::Wifi;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Route {
    Ip(#[serde(with = "crate::protocol::socket_address")] SocketAddr),
    Nearby(NativeAddress),
}
impl Route {
    #[must_use]
    pub fn port(self) -> u16 {
        match self {
            Self::Ip(a) => a.port(),
            Self::Nearby(a) => a.port,
        }
    }
    #[must_use]
    pub fn with_port(mut self, port: u16) -> Self {
        match &mut self {
            Self::Ip(a) => a.set_port(port),
            Self::Nearby(a) => a.port = port,
        }
        self
    }
    /// # Errors
    /// Native peers are not IP socket addresses.
    pub fn socket(self) -> io::Result<SocketAddr> {
        match self {
            Self::Ip(a) => Ok(a),
            Self::Nearby(_) => Err(io::ErrorKind::Unsupported.into()),
        }
    }
    #[must_use]
    pub fn reachable(self) -> bool {
        match self {
            Self::Ip(a) => crate::config::reachable(a),
            Self::Nearby(a) => a.node != 0 && a.port != 0,
        }
    }
    #[must_use]
    pub fn is_unspecified(self) -> bool {
        match self {
            Self::Ip(a) => a.ip().is_unspecified(),
            Self::Nearby(a) => a.node == 0,
        }
    }
    #[must_use]
    pub fn same_family(self, other: Self) -> bool {
        match (self, other) {
            (Self::Ip(a), Self::Ip(b)) => a.is_ipv4() == b.is_ipv4(),
            (Self::Nearby(_), Self::Nearby(_)) => true,
            _ => false,
        }
    }
    #[must_use]
    pub fn native(self) -> bool {
        matches!(self, Self::Nearby(_))
    }
    /// # Errors
    /// Rejects an endpoint claiming a different physical transport.
    pub fn observed(self, source: Self) -> io::Result<Self> {
        match (self, source) {
            (Self::Ip(mut claimed), Self::Ip(source)) => {
                claimed.set_ip(source.ip());
                Ok(Self::Ip(claimed))
            }
            (Self::Nearby(claimed), Self::Nearby(source)) => Ok(Self::Nearby(NativeAddress {
                node: source.node,
                port: claimed.port,
            })),
            _ => Err(io::ErrorKind::InvalidInput.into()),
        }
    }
}
impl From<SocketAddr> for Route {
    fn from(a: SocketAddr) -> Self {
        Self::Ip(a)
    }
}
impl From<NativeAddress> for Route {
    fn from(a: NativeAddress) -> Self {
        Self::Nearby(a)
    }
}
impl PartialEq<SocketAddr> for Route {
    fn eq(&self, other: &SocketAddr) -> bool {
        *self == Self::Ip(*other)
    }
}
impl PartialEq<Route> for SocketAddr {
    fn eq(&self, other: &Route) -> bool {
        other == self
    }
}
impl fmt::Display for Route {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ip(a) => a.fmt(f),
            Self::Nearby(a) => a.fmt(f),
        }
    }
}
#[derive(Clone, Default)]
pub enum Network {
    #[default]
    Ip,
    Wifi(Wifi),
    #[cfg(feature = "nearby")]
    Nearby(crate::nearby::Hub),
}
impl Network {
    pub(crate) fn uses_relay(&self) -> bool {
        match self {
            #[cfg(feature = "nearby")]
            Self::Nearby(hub) => hub.uses_relay(),
            Self::Ip | Self::Wifi(_) => false,
        }
    }
    /// Choose a local ephemeral bind of the destination's transport.
    /// # Errors
    /// Rejects a destination belonging to a different transport.
    pub fn unspecified(&self, destination: Route) -> io::Result<Route> {
        match (self, destination) {
            (Self::Ip, Route::Ip(a)) => Ok(Route::Ip(crate::config::unspecified(a))),
            (Self::Wifi(link), Route::Ip(_)) => Ok(link.route_address()?.into()),
            #[cfg(feature = "nearby")]
            (Self::Nearby(hub), Route::Nearby(_)) => Ok(Route::Nearby(NativeAddress {
                node: hub.id(),
                port: 0,
            })),
            _ => Err(io::ErrorKind::InvalidInput.into()),
        }
    }
    /// # Errors
    /// Reports invalid transport selection, occupied ports or native link failure.
    pub fn bind(&self, address: Route) -> io::Result<Datagram> {
        match (self, address) {
            (Self::Wifi(link), Route::Ip(address))
                if wifi::scoped(address, 0) == link.route_address()? =>
            {
                Ok(Datagram(DatagramInner::Wifi(link.clone())))
            }
            (Self::Ip, Route::Ip(address)) => Ok(Datagram(DatagramInner::Ip(
                nfm_runtime::UdpSocket::bind(address)?,
            ))),
            #[cfg(feature = "nearby")]
            (Self::Nearby(hub), Route::Nearby(address)) if address.node == hub.id() => {
                Ok(Datagram(DatagramInner::Nearby(hub.bind(address.port)?)))
            }
            _ => Err(io::ErrorKind::InvalidInput.into()),
        }
    }
    /// # Errors
    /// Reports invalid transport selection or failure to bind a control listener.
    pub fn listen(&self, address: Route) -> io::Result<Listener> {
        match (self, address) {
            (Self::Wifi(link), Route::Ip(address))
                if wifi::scoped(address, 0) == link.route_address()? =>
            {
                Ok(Listener(ListenerInner::Wifi(link.clone())))
            }
            (Self::Ip, Route::Ip(address)) => Ok(Listener(ListenerInner::Ip(
                nfm_runtime::TcpListener::bind(address)?,
            ))),
            #[cfg(feature = "nearby")]
            (Self::Nearby(hub), Route::Nearby(address)) if address.node == hub.id() => {
                Ok(Listener(ListenerInner::Nearby(hub.listen(address.port)?)))
            }
            _ => Err(io::ErrorKind::InvalidInput.into()),
        }
    }
    /// # Errors
    /// Reports failure to connect using the selected transport.
    pub async fn connect(&self, address: Route, retry: bool) -> io::Result<Stream> {
        match (self, address) {
            (Self::Wifi(link), Route::Ip(address)) => {
                let local = link.address()?;
                let stream =
                    nfm_runtime::connect_from(local, link.destination(address)?, retry).await?;
                Ok(Stream(StreamInner::Wifi(stream, link.clone())))
            }
            (Self::Ip, Route::Ip(address)) => {
                Ok(nfm_runtime::connect(address, retry).await?.into())
            }
            #[cfg(feature = "nearby")]
            (Self::Nearby(hub), Route::Nearby(address)) => {
                Ok(Stream(StreamInner::Nearby(hub.connect(address).await?)))
            }
            _ => Err(io::ErrorKind::InvalidInput.into()),
        }
    }
}
pub struct Stream(StreamInner);
enum StreamInner {
    Wifi(nfm_runtime::TcpStream, Wifi),
    Ip(nfm_runtime::TcpStream),
    #[cfg(feature = "nearby")]
    Nearby(crate::nearby::Stream),
}
impl From<nfm_runtime::TcpStream> for Stream {
    fn from(stream: nfm_runtime::TcpStream) -> Self {
        Self(StreamInner::Ip(stream))
    }
}
#[cfg(feature = "nearby")]
impl From<crate::nearby::Stream> for Stream {
    fn from(stream: crate::nearby::Stream) -> Self {
        Self(StreamInner::Nearby(stream))
    }
}
impl Stream {
    #[must_use]
    pub fn network(&self) -> Network {
        match &self.0 {
            StreamInner::Ip(_) => Network::Ip,
            StreamInner::Wifi(_, link) => Network::Wifi(link.clone()),
            #[cfg(feature = "nearby")]
            StreamInner::Nearby(s) => Network::Nearby(s.hub()),
        }
    }
    /// # Errors
    /// Reports an uninspectable IP endpoint.
    pub fn local_addr(&self) -> io::Result<Route> {
        match &self.0 {
            StreamInner::Ip(s) => s.local_addr().map(Route::Ip),
            StreamInner::Wifi(s, _) => s
                .local_addr()
                .map(|address| Route::Ip(wifi::scoped(address, 0))),
            #[cfg(feature = "nearby")]
            StreamInner::Nearby(s) => Ok(Route::Nearby(s.local_addr())),
        }
    }
    /// # Errors
    /// Reports an uninspectable IP endpoint.
    pub fn peer_addr(&self) -> io::Result<Route> {
        match &self.0 {
            StreamInner::Ip(s) => s.peer_addr().map(Route::Ip),
            StreamInner::Wifi(s, _) => s
                .peer_addr()
                .map(|address| Route::Ip(wifi::scoped(address, 0))),
            #[cfg(feature = "nearby")]
            StreamInner::Nearby(s) => Ok(Route::Nearby(s.peer_addr())),
        }
    }
    /// # Errors
    /// Dedicated-server connections require an IP stream.
    pub fn into_ip(self) -> io::Result<nfm_runtime::TcpStream> {
        match self.0 {
            StreamInner::Ip(s) => Ok(s),
            StreamInner::Wifi(..) => Err(io::ErrorKind::Unsupported.into()),
            #[cfg(feature = "nearby")]
            StreamInner::Nearby(_) => Err(io::ErrorKind::Unsupported.into()),
        }
    }
}
impl Read for Stream {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        match &mut self.0 {
            StreamInner::Ip(s) | StreamInner::Wifi(s, _) => s.read(bytes),
            #[cfg(feature = "nearby")]
            StreamInner::Nearby(s) => s.read(bytes),
        }
    }
}
impl Write for Stream {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        match &mut self.0 {
            StreamInner::Ip(s) | StreamInner::Wifi(s, _) => s.write(bytes),
            #[cfg(feature = "nearby")]
            StreamInner::Nearby(s) => s.write(bytes),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match &mut self.0 {
            StreamInner::Ip(s) | StreamInner::Wifi(s, _) => s.flush(),
            #[cfg(feature = "nearby")]
            StreamInner::Nearby(s) => s.flush(),
        }
    }
}
impl Ready for Stream {
    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        match &mut self.0 {
            StreamInner::Ip(s) | StreamInner::Wifi(s, _) => s.poll_ready(cx),
            #[cfg(feature = "nearby")]
            StreamInner::Nearby(s) => s.poll_ready(cx),
        }
    }
}
pub struct Listener(ListenerInner);
enum ListenerInner {
    Wifi(Wifi),
    Ip(nfm_runtime::TcpListener),
    #[cfg(feature = "nearby")]
    Nearby(crate::nearby::Listener),
}
impl Listener {
    /// # Errors
    /// Reports failure to bind an ordinary IP listener.
    pub fn bind(address: SocketAddr) -> io::Result<Self> {
        Network::Ip.listen(address.into())
    }
    #[must_use]
    pub fn network(&self) -> Network {
        match &self.0 {
            ListenerInner::Ip(_) => Network::Ip,
            ListenerInner::Wifi(link) => Network::Wifi(link.clone()),
            #[cfg(feature = "nearby")]
            ListenerInner::Nearby(s) => Network::Nearby(s.hub()),
        }
    }
    /// # Errors
    /// Reports endpoint inspection failure.
    pub fn local_addr(&self) -> io::Result<Route> {
        match &self.0 {
            ListenerInner::Wifi(link) => link.route_address().map(Route::Ip),
            ListenerInner::Ip(s) => s.local_addr().map(Route::Ip),
            #[cfg(feature = "nearby")]
            ListenerInner::Nearby(s) => Ok(Route::Nearby(s.local_addr())),
        }
    }
    /// # Errors
    /// Returns `WouldBlock` if there is no incoming control stream.
    pub fn accept(&mut self) -> io::Result<(Stream, Route)> {
        match &mut self.0 {
            ListenerInner::Wifi(link) => link.listener()?.accept().map(|(s, a)| {
                (
                    Stream(StreamInner::Wifi(s, link.clone())),
                    wifi::scoped(a, 0).into(),
                )
            }),
            ListenerInner::Ip(s) => s.accept().map(|(s, a)| (s.into(), a.into())),
            #[cfg(feature = "nearby")]
            ListenerInner::Nearby(s) => s
                .accept()
                .map(|(s, a)| (Stream(StreamInner::Nearby(s)), a.into())),
        }
    }
}
impl Ready for Listener {
    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        match &mut self.0 {
            ListenerInner::Ip(s) => s.poll_ready(cx),
            ListenerInner::Wifi(link) => link.poll_listener(cx),
            #[cfg(feature = "nearby")]
            ListenerInner::Nearby(s) => s.poll_ready(cx),
        }
    }
}
#[derive(Clone)]
pub struct Datagram(DatagramInner);
#[derive(Clone)]
enum DatagramInner {
    Wifi(Wifi),
    Ip(nfm_runtime::UdpSocket),
    #[cfg(feature = "nearby")]
    Nearby(crate::nearby::Datagram),
}
impl From<nfm_runtime::UdpSocket> for Datagram {
    fn from(socket: nfm_runtime::UdpSocket) -> Self {
        Self(DatagramInner::Ip(socket))
    }
}
impl Datagram {
    #[must_use]
    pub fn network(&self) -> Network {
        match &self.0 {
            DatagramInner::Ip(_) => Network::Ip,
            DatagramInner::Wifi(link) => Network::Wifi(link.clone()),
            #[cfg(feature = "nearby")]
            DatagramInner::Nearby(s) => Network::Nearby(s.hub()),
        }
    }
    /// # Errors
    /// Reports endpoint inspection failure.
    pub fn local_addr(&self) -> io::Result<Route> {
        match &self.0 {
            DatagramInner::Wifi(link) => link.route_address().map(Route::Ip),
            DatagramInner::Ip(s) => s.local_addr().map(Route::Ip),
            #[cfg(feature = "nearby")]
            DatagramInner::Nearby(s) => Ok(Route::Nearby(s.local_addr())),
        }
    }
    /// # Errors
    /// Native endpoints cannot be used as dedicated-server IP sockets.
    pub fn into_ip(self) -> io::Result<nfm_runtime::UdpSocket> {
        match self.0 {
            DatagramInner::Wifi(_) => Err(io::ErrorKind::Unsupported.into()),
            DatagramInner::Ip(s) => Ok(s),
            #[cfg(feature = "nearby")]
            DatagramInner::Nearby(_) => Err(io::ErrorKind::Unsupported.into()),
        }
    }
    /// # Errors
    /// Returns `WouldBlock` if no datagram is available.
    pub fn recv_from(&self, bytes: &mut [u8]) -> io::Result<(usize, Route)> {
        match &self.0 {
            DatagramInner::Wifi(link) => link
                .udp()?
                .recv_from(bytes)
                .map(|(n, a)| (n, wifi::scoped(a, 0).into())),
            DatagramInner::Ip(s) => s.recv_from(bytes).map(|(n, a)| (n, a.into())),
            #[cfg(feature = "nearby")]
            DatagramInner::Nearby(s) => s.recv_from(bytes).map(|(n, a)| (n, a.into())),
        }
    }
    /// # Errors
    /// Reports congestion, failure or a destination of the wrong transport.
    pub fn send_to(&self, bytes: &[u8], address: Route) -> io::Result<usize> {
        match (&self.0, address) {
            (DatagramInner::Wifi(link), Route::Ip(a)) => {
                link.udp()?.send_to(bytes, link.destination(a)?)
            }
            (DatagramInner::Ip(s), Route::Ip(a)) => s.send_to(bytes, a),
            #[cfg(feature = "nearby")]
            (DatagramInner::Nearby(s), Route::Nearby(a)) => s.send_to(bytes, a),
            _ => Err(io::ErrorKind::InvalidInput.into()),
        }
    }
    pub fn discard_received(&self) {
        match &self.0 {
            DatagramInner::Wifi(link) => {
                if let Ok(s) = link.udp() {
                    s.discard_received();
                }
            }
            DatagramInner::Ip(s) => s.discard_received(),
            #[cfg(feature = "nearby")]
            DatagramInner::Nearby(s) => s.discard_received(),
        }
    }
}
impl Ready for Datagram {
    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        match &mut self.0 {
            DatagramInner::Wifi(link) => link
                .udp()
                .map_or(Poll::Pending, |s| s.clone().poll_ready(cx)),
            DatagramInner::Ip(s) => s.poll_ready(cx),
            #[cfg(feature = "nearby")]
            DatagramInner::Nearby(s) => s.poll_ready(cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wire_routes_preserve_native_identity_and_ipv6_interface_information() {
        for route in [
            Route::Ip("127.0.0.1:7000".parse().unwrap()),
            Route::Ip(SocketAddr::V6(std::net::SocketAddrV6::new(
                "fe80::1234".parse().unwrap(),
                7000,
                23,
                9,
            ))),
            Route::Nearby(NativeAddress {
                node: 42,
                port: 7000,
            }),
        ] {
            let bytes = postcard::to_allocvec(&route).unwrap();
            assert_eq!(postcard::from_bytes::<Route>(&bytes).unwrap(), route);
        }
    }
}
