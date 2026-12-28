//! System-bus authority boundary. No caller-supplied interface names, native
//! object paths, network credentials or arbitrary supplicant options.
use super::{
    ConnectMode, Group, Radio,
    desktop::{NAME, PATH, parse, tag},
    failure, proxy,
};
use futures::{
    FutureExt, StreamExt,
    lock::{Mutex, MutexGuard},
};
use std::{
    collections::BTreeMap,
    io,
    sync::Arc,
    time::{Duration, Instant},
};
use zbus::{Connection, OwnedObjectPath, Variant, fdo, message::Header};

const ACTION: &str = "org.needformadness.wifi-direct.acquire";
const NM: &str = "org.freedesktop.NetworkManager";
const DBUS: &str = "org.freedesktop.DBus";
fn failed(error: impl std::fmt::Display) -> fdo::Error {
    fdo::Error::Failed(error.to_string())
}
fn denied() -> fdo::Error {
    fdo::Error::AccessDenied("Wi-Fi Direct permission required".into())
}
fn caller(header: &Header<'_>) -> fdo::Result<String> {
    header.sender().map(ToString::to_string).ok_or_else(denied)
}
async fn authorize(bus: &Connection, owner: &str) -> fdo::Result<()> {
    let authority = proxy(
        bus,
        "org.freedesktop.PolicyKit1",
        "/org/freedesktop/PolicyKit1/Authority",
        "org.freedesktop.PolicyKit1.Authority",
    )
    .await
    .map_err(failed)?;
    let properties = BTreeMap::from([("name", Variant::from(owner))]);
    let subject = ("system-bus-name", properties);
    let (allowed, _, _): (bool, bool, BTreeMap<String, String>) = authority
        .call(
            "CheckAuthorization",
            &(subject, ACTION, BTreeMap::<String, String>::new(), 1u32, ""),
        )
        .await
        .map_err(failed)?;
    if !allowed {
        return Err(denied());
    }
    Ok(())
}
async fn alive(bus: &Connection, owner: &str) -> bool {
    let Ok(daemon) = proxy(bus, DBUS, "/org/freedesktop/DBus", DBUS).await else {
        return false;
    };
    daemon
        .call("NameHasOwner", &(owner,))
        .await
        .unwrap_or(false)
}
async fn disconnected(bus: &Connection, owner: &str) {
    // Subscribe before checking liveness. A client may disappear during
    // authorization or while the radio is being handed off.
    let Ok(client) = proxy(bus, owner, PATH, NAME).await else {
        return;
    };
    let Ok(mut changes) = client.receive_owner_changed().await else {
        return;
    };
    if alive(bus, owner).await {
        let _ = changes.next().await;
    }
}
async fn adapter(bus: &Connection) -> io::Result<String> {
    let manager = proxy(bus, NM, "/org/freedesktop/NetworkManager", NM).await?;
    let devices: Vec<OwnedObjectPath> = manager.call("GetDevices", &()).await.map_err(failure)?;
    let mut found = None;
    for path in devices {
        let device = proxy(
            bus,
            NM,
            path.as_str(),
            "org.freedesktop.NetworkManager.Device",
        )
        .await?;
        if device
            .get_property::<u32>("DeviceType")
            .await
            .map_err(failure)?
            == 2
            && device
                .get_property::<bool>("Managed")
                .await
                .map_err(failure)?
        {
            if found.is_some() {
                return Err(io::Error::other(
                    "Multiple managed Wi-Fi radios. Wi-Fi Direct needs a single managed adapter.",
                ));
            }
            found = Some(device.get_property("Interface").await.map_err(failure)?);
        }
    }
    found.ok_or_else(|| io::Error::other("No managed Wi-Fi adapter available"))
}

enum State {
    Ready(Radio, Option<Instant>),
    Hosting(Group),
    Joined(Group),
}
struct Lease {
    owner: String,
    protocol: u8,
    id: u64,
    state: State,
}
impl Lease {
    async fn close(self) {
        match self.state {
            State::Ready(r, _) => r.close().await,
            State::Hosting(g) | State::Joined(g) => g.close().await,
        }
    }
}
#[derive(Clone, Default)]
pub(super) struct Broker(Arc<Mutex<Option<Lease>>>);
impl Broker {
    fn lock(&self) -> fdo::Result<MutexGuard<'_, Option<Lease>>> {
        self.0
            .try_lock()
            .ok_or_else(|| failed("Wi-Fi Direct is busy"))
    }
    fn owned(&self, header: &Header<'_>) -> fdo::Result<MutexGuard<'_, Option<Lease>>> {
        let sender = caller(header)?;
        let guard = self.lock()?;
        if guard.as_ref().is_none_or(|lease| lease.owner != sender) {
            return Err(denied());
        }
        Ok(guard)
    }
    async fn watch(&self, bus: Connection, owner: String) {
        disconnected(&bus, &owner).await;
        let mut slot = self.0.lock().await;
        if let Some(lease) = slot.take_if(|lease| lease.owner == owner) {
            lease.close().await;
        }
    }
}
#[zbus::interface(name = "org.needformadness.WifiDirect1")]
impl Broker {
    async fn acquire(
        &self,
        protocol: u8,
        id: u64,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> fdo::Result<()> {
        let owner = caller(&header)?;
        let mut slot = self.lock()?;
        if slot.is_some() {
            return Err(failed("Another Wi-Fi Direct session is active"));
        }
        authorize(bus, &owner).await?;
        let interface = adapter(bus).await.map_err(failed)?;
        if !alive(bus, &owner).await {
            return Err(denied());
        }
        let radio = Radio::on(bus.clone(), &interface).await.map_err(failed)?;
        let broker = self.clone();
        let connection = bus.clone();
        let name = owner.clone();
        nfm_runtime::spawn(async move { broker.watch(connection, name).await })
            .map_err(failed)?
            .forget();
        *slot = Some(Lease {
            owner,
            protocol,
            id,
            state: State::Ready(radio, None),
        });
        Ok(())
    }
    async fn games(
        &self,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<Vec<(String, String)>> {
        let mut slot = self.owned(&header)?;
        let lease = slot.as_mut().ok_or_else(denied)?;
        if lease.id != 0 {
            return Err(denied());
        }
        let State::Ready(radio, started) = &mut lease.state else {
            return Err(denied());
        };
        if started.is_none_or(|time| time.elapsed() >= Duration::from_secs(10)) {
            radio.find().await.map_err(failed)?;
            *started = Some(Instant::now());
        }
        Ok(radio
            .peers()
            .await
            .map_err(failed)?
            .into_iter()
            .filter(|peer| parse(peer.name(), lease.protocol).is_some())
            .map(|p| (p.address, p.name))
            .collect())
    }
    async fn host(
        &self,
        port: u16,
        players: u8,
        capacity: u8,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<String> {
        let mut slot = self.owned(&header)?;
        let Some(Lease {
            state: State::Ready(radio, None),
            owner,
            id,
            protocol,
        }) = slot.take()
        else {
            return Err(denied());
        };
        if id == 0 {
            return Err(denied());
        }
        let name = tag(protocol, id, port, players, capacity);
        parse(&name, protocol).ok_or_else(denied)?;
        radio
            .p2p()
            .await
            .map_err(failed)?
            .set_property(
                "P2PDeviceConfig",
                BTreeMap::from([("DeviceName", Variant::from(name.as_str()))]),
            )
            .await
            .map_err(failed)?;
        let group = radio.host().await.map_err(failed)?;
        let local = group.endpoint(0).await.map_err(failed)?;
        *slot = Some(Lease {
            owner,
            id,
            protocol,
            state: State::Hosting(group),
        });
        Ok(local.to_string())
    }
    async fn join(
        &self,
        address: &str,
        target: u64,
        #[zbus(header)] header: Header<'_>,
    ) -> fdo::Result<String> {
        let mut slot = self.owned(&header)?;
        let Some(Lease {
            state: State::Ready(radio, Some(_)),
            owner,
            id,
            protocol,
        }) = slot.take()
        else {
            return Err(denied());
        };
        let peer = radio
            .peers()
            .await
            .map_err(failed)?
            .into_iter()
            .find(|p| {
                p.address() == address
                    && parse(p.name(), protocol).is_some_and(|game| game.id == target)
            })
            .ok_or_else(|| failed("This Wi-Fi Direct game is no longer available"))?;
        let group = radio
            .connect(peer, ConnectMode::JoinExisting)
            .await
            .map_err(failed)?;
        let local = group.endpoint(0).await.map_err(failed)?;
        *slot = Some(Lease {
            owner,
            id,
            protocol,
            state: State::Joined(group),
        });
        Ok(local.to_string())
    }
    async fn admit(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] bus: &Connection,
    ) -> fdo::Result<()> {
        let slot = self.owned(&header)?;
        let Some(Lease {
            state: State::Hosting(group),
            owner,
            ..
        }) = slot.as_ref()
        else {
            return Err(denied());
        };
        let mut enrollment = group.enrollment().await.map_err(failed)?;
        group.admit().await.map_err(failed)?;
        let result = futures::select! {
            result=super::bounded(enrollment.next()).fuse()=>result.map_err(failed),
            ()=disconnected(bus,owner).fuse()=>Err(denied()),
        };
        if result.is_err() {
            let adapter = group.radio.owner().map_err(failed)?;
            let wps = proxy(
                bus,
                &adapter.supplicant,
                group.interface.as_str(),
                "fi.w1.wpa_supplicant1.Interface.WPS",
            )
            .await
            .map_err(failed)?;
            let _: () = wps.call("Cancel", &()).await.map_err(failed)?;
        }
        result
    }
}

/// Run on the system bus under D-Bus activation.
/// # Errors
/// Reports a missing bus or conflicting service owner.
pub async fn serve() -> io::Result<()> {
    let bus = zbus::connection::Builder::system()
        .serve_at(PATH, Broker::default())
        .name(NAME)
        .build()
        .await
        .map_err(failure)?;
    bus.closed().await;
    Err(io::ErrorKind::ConnectionAborted.into())
}
