//! One IP endpoint for a device-created network. A host can configure its
//! lobby before the OS assigns the group address. Publish both sockets together
//! so no wildcard listener (even a temporary one) is needed.
use futures::task::AtomicWaker;
use nfm_runtime::{TcpListener, UdpSocket};
use std::{
    io,
    net::SocketAddr,
    sync::{Arc, Mutex, OnceLock},
    task::{Context, Poll},
};

#[derive(Clone)]
pub struct Wifi(Arc<State>);
struct State {
    requested: SocketAddr,
    sockets: OnceLock<Sockets>,
    ready: AtomicWaker,
}
struct Sockets {
    local: SocketAddr,
    udp: UdpSocket,
    tcp: Mutex<TcpListener>,
}

impl Wifi {
    /// # Errors
    /// Reports failure to reserve the guest's race and standby lobby sockets.
    pub fn client(local: SocketAddr) -> io::Result<Self> {
        let link = Self::pending(0);
        link.activate(local)?;
        Ok(link)
    }

    #[must_use]
    pub fn pending(port: u16) -> Self {
        Self(Arc::new(State {
            requested: SocketAddr::from(([0; 4], port)),
            sockets: OnceLock::new(),
            ready: AtomicWaker::new(),
        }))
    }

    /// # Errors
    /// Reports unavailable addresses, occupied ports or a changed group address.
    pub fn activate(&self, mut address: SocketAddr) -> io::Result<()> {
        if address.ip().is_unspecified() || address.ip().is_multicast() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if self.0.sockets.get().is_some() {
            let bound = self.address()?;
            address.set_port(bound.port());
            return if bound == address {
                Ok(())
            } else {
                Err(io::Error::other("Wi-Fi group address changed"))
            };
        }
        address.set_port(self.0.requested.port());
        let sockets = crate::control::bind_host(address, |udp| {
            let tcp = Mutex::new(TcpListener::bind(udp.local_addr()?)?);
            Ok(Sockets {
                local: udp.local_addr()?,
                udp,
                tcp,
            })
        })
        .map_err(|e| match e {
            crate::Error::Io(error) => error,
            other => io::Error::other(other),
        })?;
        self.0
            .sockets
            .set(sockets)
            .map_err(|_| io::ErrorKind::AlreadyExists)?;
        self.0.ready.wake();
        Ok(())
    }

    /// # Errors
    /// Reports failure to inspect the bound Wi-Fi socket.
    pub fn address(&self) -> io::Result<SocketAddr> {
        self.0
            .sockets
            .get()
            .map_or(Ok(self.0.requested), |s| s.udp.local_addr())
    }

    pub(crate) fn route_address(&self) -> io::Result<SocketAddr> {
        self.address().map(|a| scoped(a, 0))
    }
    pub(super) fn destination(&self, address: SocketAddr) -> io::Result<SocketAddr> {
        let local = self.0.sockets.get().ok_or(io::ErrorKind::WouldBlock)?.local;
        if let SocketAddr::V6(v6) = local
            && v6.ip().is_unicast_link_local()
        {
            if !matches!(address, SocketAddr::V6(peer) if peer.ip().is_unicast_link_local()) {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            return Ok(scoped(address, v6.scope_id()));
        }
        Ok(address)
    }

    pub(super) fn udp(&self) -> io::Result<&UdpSocket> {
        self.0
            .sockets
            .get()
            .map(|s| &s.udp)
            .ok_or(io::ErrorKind::WouldBlock.into())
    }

    pub(super) fn listener(&self) -> io::Result<std::sync::MutexGuard<'_, TcpListener>> {
        self.0
            .sockets
            .get()
            .ok_or(io::ErrorKind::WouldBlock)?
            .tcp
            .lock()
            .map_err(|_| io::Error::other("Wi-Fi listener unavailable"))
    }

    pub(super) fn poll_listener(&self, cx: &mut Context<'_>) -> Poll<()> {
        use nfm_io::Ready as _;
        if self.0.sockets.get().is_none() {
            self.0.ready.register(cx.waker());
        }
        self.listener()
            .map_or(Poll::Pending, |mut tcp| tcp.poll_ready(cx))
    }
}

// IPv6 zone indexes belong to one machine. A device-created network has
// exactly one interface, so routes shared in its lobby use a neutral zone.
pub(super) fn scoped(mut address: SocketAddr, scope: u32) -> SocketAddr {
    if let SocketAddr::V6(v6) = &mut address
        && v6.ip().is_unicast_link_local()
    {
        v6.set_scope_id(scope);
    }
    address
}

#[test]
fn link_local_peer_routes_are_identical_across_wifi_adapters() {
    let first = "[fe80::4%3]:7000".parse().unwrap();
    let second = "[fe80::4%17]:7000".parse().unwrap();
    assert_eq!(scoped(first, 0), scoped(second, 0));
    assert_eq!(scoped(scoped(first, 0), 17), second);
    let ipv4 = "192.168.0.10:7000".parse().unwrap();
    assert_eq!(scoped(ipv4, 17), ipv4);
}
