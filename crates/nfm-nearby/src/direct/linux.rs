//! Wi-Fi Direct uses a separate group interface on the desktop. The
//! standalone virtual-radio diagnostic also supports exclusive ownership.
mod handoff;
mod shared;
#[cfg(test)]
mod tests;
use futures::{StreamExt, channel::oneshot};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io,
    net::{IpAddr, SocketAddr, SocketAddrV6},
    time::{Duration, Instant},
};
use zbus::{Connection, OwnedObjectPath, OwnedVariant, Proxy, Variant};
const SERVICE: &str = "fi.w1.wpa_supplicant1";
const ROOT: &str = "/fi/w1/wpa_supplicant1";
const INTERFACE: &str = "fi.w1.wpa_supplicant1.Interface";
const P2P: &str = "fi.w1.wpa_supplicant1.Interface.P2PDevice";
const PEER: &str = "fi.w1.wpa_supplicant1.Peer";
const GROUP: &str = "fi.w1.wpa_supplicant1.Group";
fn failure(error: impl std::error::Error + Send + Sync + 'static) -> io::Error {
    io::Error::other(error)
}
async fn proxy<'a>(
    bus: &'a Connection,
    destination: &'a str,
    path: &'a str,
    interface: &'a str,
) -> io::Result<Proxy<'a>> {
    zbus::proxy::Builder::new(bus)
        .destination(destination)
        .path(path)
        .interface(interface)
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await
        .map_err(failure)
}
async fn bounded<T>(future: impl Future<Output = io::Result<T>>) -> io::Result<T> {
    futures::pin_mut!(future);
    match futures::future::select(
        future,
        Box::pin(nfm_runtime::sleep(Duration::from_secs(45))),
    )
    .await
    {
        futures::future::Either::Left((result, _)) => result,
        futures::future::Either::Right(_) => Err(io::ErrorKind::TimedOut.into()),
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectMode {
    #[default]
    Negotiate,
    JoinExisting,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    path: OwnedObjectPath,
    name: String,
    address: String,
}
impl Peer {
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
    #[must_use]
    pub fn address(&self) -> &str {
        &self.address
    }
}
#[derive(Clone)]
struct Control {
    bus: Connection,
    supplicant: String,
    path: OwnedObjectPath,
}
enum Lease {
    Diagnostic(handoff::Owner),
    Shared(shared::Lease),
}
pub struct Radio {
    control: Control,
    lease: Lease,
}
impl Radio {
    /// Exclusive handoff for the isolated radio diagnostic.
    /// # Errors
    /// Reports unsupported hardware, permission denial or an already-owned radio.
    pub async fn open(interface: &str) -> io::Result<Self> {
        Self::on(Connection::system().await.map_err(failure)?, interface).await
    }
    async fn on(bus: Connection, interface: &str) -> io::Result<Self> {
        let owner = handoff::Owner::claim(bus, interface.to_owned()).await?;
        let control = Control {
            bus: owner.bus.clone(),
            supplicant: owner.supplicant.clone(),
            path: owner.path.clone().ok_or(io::ErrorKind::NotConnected)?,
        };
        Ok(Self {
            control,
            lease: Lease::Diagnostic(owner),
        })
    }
    /// Borrow a running supplicant interface without detaching its Wi-Fi station.
    /// # Errors
    /// Reports an unavailable interface or conflicting group.
    pub async fn open_shared(interface: &str) -> io::Result<Self> {
        Self::shared(Connection::system().await.map_err(failure)?, interface).await
    }
    async fn shared(bus: Connection, interface: &str) -> io::Result<Self> {
        let (control, lease) = shared::Lease::borrow(bus, interface).await?;
        Ok(Self {
            control,
            lease: Lease::Shared(lease),
        })
    }
    /// Start a bounded native search.
    ///
    /// # Errors
    /// Reports a disconnected owner or denied native discovery.
    pub async fn find(&self) -> io::Result<()> {
        let options: BTreeMap<&str, Variant<'_>> =
            [("Timeout", Variant::from(10_i32))].into_iter().collect();
        self.control
            .p2p()
            .await?
            .call("Find", &(options,))
            .await
            .map_err(|e| io::Error::other(format!("Native Wi-Fi Direct Find: {e}")))
    }
    /// # Errors
    /// Reports native discovery failure or malformed supplicant peer data.
    pub async fn peers(&self) -> io::Result<Vec<Peer>> {
        let owner = &self.control;
        let paths: Vec<OwnedObjectPath> = self
            .control
            .p2p()
            .await?
            .get_property("Peers")
            .await
            .map_err(failure)?;
        let mut peers = Vec::new();
        for path in paths.into_iter().take(crate::radio::MAX_DISCOVERED) {
            let peer = proxy(&owner.bus, &owner.supplicant, path.as_str(), PEER).await?;
            let bytes: Vec<u8> = peer.get_property("DeviceAddress").await.map_err(failure)?;
            if bytes.len() != 6 || bytes.iter().all(|b| *b == 0) || bytes[0] & 1 != 0 {
                continue;
            }
            let address = bytes
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join(":");
            let name: String = peer.get_property("DeviceName").await.map_err(failure)?;
            drop(peer);
            peers.push(Peer {
                path,
                name,
                address,
            });
        }
        Ok(peers)
    }
    /// Form an autonomous owner group; participants can then join it explicitly.
    /// # Errors
    /// Reports unsupported group creation, native failure or a setup timeout.
    pub async fn host(self) -> io::Result<Group> {
        self.form(None, ConnectMode::Negotiate, None).await
    }
    /// # Errors
    /// Reports stale peers, rejected WPS or failed formation/joining.
    pub async fn connect(self, peer: Peer, mode: ConnectMode) -> io::Result<Group> {
        self.form(Some(peer), mode, None).await
    }
    async fn form(
        self,
        peer: Option<Peer>,
        mode: ConnectMode,
        tag: Option<String>,
    ) -> io::Result<Group> {
        let inventory = match &self.lease {
            Lease::Shared(_) => shared::inventory().await?,
            Lease::Diagnostic(_) => String::new(),
        };
        let (deliver, receive) = oneshot::channel();
        // Retain ownership until the native mutating RPC has completed. A
        // canceled caller drops the completed Group and releases its radio.
        nfm_runtime::spawn(async move {
            let result = self.form_inner(peer, mode, &inventory, tag).await;
            let _ = deliver.send(result);
        })?
        .forget();
        receive.await.map_err(failure)?
    }
    async fn form_inner(
        mut self,
        peer: Option<Peer>,
        mode: ConnectMode,
        inventory: &str,
        tag: Option<String>,
    ) -> io::Result<Group> {
        let p2p = self.control.p2p().await?;
        if let Lease::Shared(lease) = &mut self.lease {
            lease.prepare(inventory, &p2p, tag).await?;
        }
        let mut started = p2p.receive_signal("GroupStarted").await.map_err(failure)?;
        let mut options: BTreeMap<&str, Variant<'_>> =
            [("persistent", Variant::from(false))].into_iter().collect();
        if let Some(peer) = &peer {
            // Peer paths are transient; revalidate the observed device address.
            let native = proxy(
                &self.control.bus,
                &self.control.supplicant,
                peer.path.as_str(),
                PEER,
            )
            .await?;
            let address: Vec<u8> = native
                .get_property("DeviceAddress")
                .await
                .map_err(failure)?;
            let current = address
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join(":");
            if current != peer.address {
                return Err(io::ErrorKind::NotFound.into());
            }
            options.insert("peer", Variant::from(peer.path.clone()));
            options.insert("wps_method", Variant::from("pbc"));
            options.insert("join", Variant::from(mode == ConnectMode::JoinExisting));
            let _: String = p2p.call("Connect", &(options,)).await.map_err(failure)?;
        } else {
            let _: () = p2p.call("GroupAdd", &(options,)).await.map_err(failure)?;
        }
        let properties: BTreeMap<String, OwnedVariant> = bounded(async {
            let signal = started.next().await.ok_or(io::ErrorKind::UnexpectedEof)?;
            signal.body().deserialize().map_err(failure)
        })
        .await?;
        let group: OwnedObjectPath = OwnedObjectPath::try_from(
            properties
                .get("group_object")
                .ok_or(io::ErrorKind::InvalidData)?
                .try_clone()
                .map_err(failure)?,
        )
        .map_err(failure)?;
        let interface: OwnedObjectPath = OwnedObjectPath::try_from(
            properties
                .get("interface_object")
                .ok_or(io::ErrorKind::InvalidData)?
                .try_clone()
                .map_err(failure)?,
        )
        .map_err(failure)?;
        let native = proxy(
            &self.control.bus,
            &self.control.supplicant,
            interface.as_str(),
            INTERFACE,
        )
        .await?;
        let name: String = native.get_property("Ifname").await.map_err(failure)?;
        drop(native);
        drop(started);
        drop(p2p);
        if let Lease::Shared(lease) = &mut self.lease {
            lease
                .record_group(&properties, &interface, &group, &name, peer.as_ref())
                .await?;
        }
        Ok(Group {
            radio: self,
            path: group,
            interface,
            name,
        })
    }
    /// Release only resources belonging to this session.
    pub async fn close(self) {
        match self.lease {
            Lease::Diagnostic(owner) => owner.close().await,
            Lease::Shared(lease) => lease.close().await,
        }
    }
}
/// The selected Wi-Fi group, not the game-room authority or roster.
pub struct Group {
    radio: Radio,
    path: OwnedObjectPath,
    interface: OwnedObjectPath,
    name: String,
}
impl Group {
    #[must_use]
    pub fn interface(&self) -> &str {
        &self.name
    }
    /// Subscribe before opening enrollment so a quick completion is not lost.
    /// # Errors
    /// Reports a lost group or denied native event subscription.
    pub async fn enrollment(&self) -> io::Result<Enrollment> {
        let owner = &self.radio.control;
        let interface = proxy(
            &owner.bus,
            &owner.supplicant,
            self.interface.as_str(),
            INTERFACE,
        )
        .await?;
        Ok(Enrollment {
            events: interface
                .receive_signal("StaAuthorized")
                .await
                .map_err(failure)?,
        })
    }
    /// Open native push-button enrollment for the next participant.
    /// # Errors
    /// Reports denied WPS or a group that is no longer active.
    pub async fn admit(&self) -> io::Result<()> {
        let wps = proxy(
            &self.radio.control.bus,
            &self.radio.control.supplicant,
            self.interface.as_str(),
            "fi.w1.wpa_supplicant1.Interface.WPS",
        )
        .await?;
        let options: BTreeMap<&str, Variant<'_>> = [
            ("Role", Variant::from("registrar")),
            ("Type", Variant::from("pbc")),
        ]
        .into_iter()
        .collect();
        let _: BTreeMap<String, OwnedVariant> =
            wps.call("Start", &(options,)).await.map_err(failure)?;
        Ok(())
    }
    /// # Errors
    /// Reports a lost group or inaccessible supplicant properties.
    pub async fn members(&self) -> io::Result<usize> {
        let group = proxy(
            &self.radio.control.bus,
            &self.radio.control.supplicant,
            self.path.as_str(),
            GROUP,
        )
        .await?;
        let members: Vec<OwnedObjectPath> = group.get_property("Members").await.map_err(failure)?;
        Ok(members.len())
    }
    /// Return a kernel-assigned link-local endpoint with its required IPv6 scope.
    /// No IPv4/DHCP service is invented or silently substituted.
    /// # Errors
    /// Reports a lost interface or disabled/unavailable IPv6 addressing.
    pub async fn endpoint(&self, port: u16) -> io::Result<SocketAddr> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            for interface in if_addrs::get_if_addrs()? {
                if interface.name != self.name {
                    continue;
                }
                if let IpAddr::V6(address) = interface.ip()
                    && address.is_unicast_link_local()
                    && let Some(index) = interface.index
                {
                    let candidate = SocketAddr::V6(SocketAddrV6::new(address, 0, 0, index));
                    if let Ok(socket) = nfm_runtime::UdpSocket::bind(candidate) {
                        drop(socket);
                        return Ok(SocketAddr::V6(SocketAddrV6::new(address, port, 0, index)));
                    }
                }
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::AddrNotAvailable,
                    "Wi-Fi Direct interface has no usable IPv6 link-local address",
                ));
            }
            nfm_runtime::sleep(Duration::from_millis(25)).await;
        }
    }
    /// Release the group and its radio, then restore ordinary Wi-Fi.
    pub async fn close(self) {
        self.radio.close().await;
    }
}
/// Completed station authorizations, rather than provisional group membership.
pub struct Enrollment {
    events: zbus::proxy::SignalStream<'static>,
}
impl Enrollment {
    /// Wait until a participant has completed WPS and key exchange. The caller
    /// can then reopen enrollment without interrupting the current registration.
    /// # Errors
    /// Reports daemon loss or a malformed native authorization event.
    pub async fn next(&mut self) -> io::Result<()> {
        let event = self
            .events
            .next()
            .await
            .ok_or(io::ErrorKind::UnexpectedEof)?;
        let _station: String = event.body().deserialize().map_err(failure)?;
        Ok(())
    }
}

mod desktop;
pub use desktop::Session;
#[cfg(any(test, feature = "wifi-direct-helper"))]
pub mod broker;
