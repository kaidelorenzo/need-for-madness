//! `NetworkManager` owns temporary Wi-Fi/P2P links and IP configuration. A dedicated D-Bus connection
//! binds each volatile profile's lifetime to this operation, never a saved profile.
pub mod p2p;
use crate::bootstrap::Credentials;
use std::{
    collections::BTreeMap,
    io,
    net::{IpAddr, SocketAddr},
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};
use zbus::{Connection, OwnedObjectPath, OwnedVariant, Proxy, Variant};
const SERVICE: &str = "org.freedesktop.NetworkManager";
const ROOT: &str = "/org/freedesktop/NetworkManager";
const WIFI_DEVICE: u32 = 2;
const P2P_DEVICE: u32 = 30;
type Settings = BTreeMap<String, BTreeMap<String, Variant<'static>>>;
fn failure(error: impl std::error::Error + Send + Sync + 'static) -> io::Error {
    io::Error::other(error)
}
async fn proxy<'a>(
    bus: &'a Connection,
    path: &'a str,
    interface: &'a str,
) -> io::Result<Proxy<'a>> {
    zbus::proxy::Builder::new(bus)
        .destination(SERVICE)
        .path(path)
        .interface(interface)
        .cache_properties(zbus::proxy::CacheProperties::No)
        .build()
        .await
        .map_err(failure)
}
enum Target {
    Wireless { host: bool },
    P2p(OwnedObjectPath),
}
fn ownership() -> Arc<futures::lock::Mutex<()>> {
    static SETUP: OnceLock<Arc<futures::lock::Mutex<()>>> = OnceLock::new();
    SETUP
        .get_or_init(|| Arc::new(futures::lock::Mutex::new(())))
        .clone()
}
struct Owner {
    bus: Connection,
    device: OwnedObjectPath,
    active: Option<OwnedObjectPath>,
    previous: Option<OwnedObjectPath>,
    activation_timeout: Duration,
    _ownership: futures::lock::OwnedMutexGuard<()>,
}
/// Dropping a lease schedules native deactivation/restoration on the I/O executor.
pub struct Lease {
    owner: Option<Owner>,
}
impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(owner) = self.owner.take()
            && let Ok(task) = nfm_runtime::spawn(async move {
                owner.close().await;
            })
        {
            task.forget();
        }
    }
}
impl Owner {
    async fn new(bus: Connection, target: Target) -> io::Result<Self> {
        let ownership = ownership().lock_owned().await;
        let manager = proxy(&bus, ROOT, SERVICE).await?;
        let devices: Vec<OwnedObjectPath> =
            manager.call("GetDevices", &()).await.map_err(failure)?;
        let expected_type = match &target {
            Target::Wireless { .. } => WIFI_DEVICE,
            Target::P2p(_) => P2P_DEVICE,
        };
        let mut chosen = None;
        for path in devices {
            let device =
                proxy(&bus, path.as_str(), "org.freedesktop.NetworkManager.Device").await?;
            if device
                .get_property::<u32>("DeviceType")
                .await
                .map_err(failure)?
                != expected_type
            {
                continue;
            }
            if matches!(&target, Target::P2p(selected) if selected != &path) {
                continue;
            }
            if matches!(target, Target::Wireless { host: true }) {
                let wifi = proxy(
                    &bus,
                    path.as_str(),
                    "org.freedesktop.NetworkManager.Device.Wireless",
                )
                .await?;
                if wifi
                    .get_property::<u32>("WirelessCapabilities")
                    .await
                    .map_err(failure)?
                    & 0x40
                    == 0
                {
                    continue;
                }
            }
            chosen = Some(path);
            break;
        }
        let device = chosen.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::Unsupported,
                "No compatible Wi-Fi adapter is available",
            )
        })?;
        let device_proxy = proxy(
            &bus,
            device.as_str(),
            "org.freedesktop.NetworkManager.Device",
        )
        .await?;
        let previous_active: OwnedObjectPath = device_proxy
            .get_property("ActiveConnection")
            .await
            .map_err(failure)?;
        let previous = if previous_active.as_str() == "/" {
            None
        } else {
            proxy(
                &bus,
                previous_active.as_str(),
                "org.freedesktop.NetworkManager.Connection.Active",
            )
            .await?
            .get_property::<OwnedObjectPath>("Connection")
            .await
            .ok()
        };
        drop(device_proxy);
        drop(manager);
        Ok(Self {
            bus,
            device,
            active: None,
            previous,
            activation_timeout: match target {
                Target::Wireless { .. } => Duration::from_secs(20),
                Target::P2p(_) => Duration::from_secs(90),
            },
            _ownership: ownership,
        })
    }

    async fn close(self) {
        self.restore().await;
        let _ = self.bus.close().await;
    }
    async fn restore(&self) {
        let Ok(device) = proxy(
            &self.bus,
            self.device.as_str(),
            "org.freedesktop.NetworkManager.Device",
        )
        .await
        else {
            return;
        };
        let current: Result<OwnedObjectPath, _> = device.get_property("ActiveConnection").await;
        // Respect a user/OS connection change that happened after our activation.
        if current.ok().as_ref() != self.active.as_ref() {
            return;
        }
        let Ok(manager) = proxy(&self.bus, ROOT, SERVICE).await else {
            return;
        };
        if let Some(previous) = &self.previous {
            // Native activation replaces our connection in one operation; don't
            // insert a separate deactivation/restoration race between them.
            let restored: Result<Option<OwnedObjectPath>, _> = manager
                .call_with_flags(
                    "ActivateConnection",
                    zbus::proxy::MethodFlags::ALLOW_INTERACTIVE_AUTH,
                    &(
                        previous,
                        &self.device,
                        OwnedObjectPath::try_from("/").unwrap(),
                    ),
                )
                .await;
            if let Ok(Some(active)) = restored {
                let _ = wait_active(&self.bus, &active, self.activation_timeout).await;
            }
        } else if let Some(active) = &self.active {
            let _: Result<Option<()>, _> = manager
                .call_with_flags(
                    "DeactivateConnection",
                    zbus::proxy::MethodFlags::ALLOW_INTERACTIVE_AUTH,
                    &(active,),
                )
                .await;
        }
        // Closing our unique bus owner also cancels activation still in flight.
    }
}
impl Lease {
    /// Finish the cleanup attempt before exiting a process. Restoration remains
    /// best effort and respects an externally changed connection.
    pub async fn close(mut self) {
        if let Some(owner) = self.owner.take() {
            owner.close().await;
        }
    }
    async fn activate(credentials: &Credentials, host: bool) -> io::Result<Self> {
        Self::activate_on(
            Connection::system().await.map_err(failure)?,
            credentials,
            host,
        )
        .await
    }
    async fn activate_on(
        bus: Connection,
        credentials: &Credentials,
        host: bool,
    ) -> io::Result<Self> {
        let settings = settings(credentials, host)?;
        Self::activate_profile(bus, Target::Wireless { host }, settings).await
    }
    async fn activate_profile(
        bus: Connection,
        target: Target,
        settings: Settings,
    ) -> io::Result<Self> {
        let owner = Owner::new(bus, target).await?;
        let (reply, result) = futures::channel::oneshot::channel();
        let (_lifetime, canceled) = futures::channel::oneshot::channel::<()>();
        // Finish the activation RPC even if the caller cancels. Only its reply
        // identifies the exact active connection to deactivate and restore.
        nfm_runtime::spawn(async move {
            let mut lease = Self { owner: Some(owner) };
            let activating = async {
                let owner = lease.owner.as_mut().unwrap();
                let manager = proxy(&owner.bus, ROOT, SERVICE).await?;
                let options: BTreeMap<&str, Variant<'_>> = [
                    ("persist", Variant::from("volatile")),
                    ("bind-activation", Variant::from("dbus-client")),
                ]
                .into_iter()
                .collect();
                let (_, active, _): (
                    OwnedObjectPath,
                    OwnedObjectPath,
                    BTreeMap<String, OwnedVariant>,
                ) = manager
                    .call_with_flags(
                        "AddAndActivateConnection2",
                        zbus::proxy::MethodFlags::ALLOW_INTERACTIVE_AUTH,
                        &(
                            settings,
                            &owner.device,
                            OwnedObjectPath::try_from("/").unwrap(),
                            options,
                        ),
                    )
                    .await
                    .map_err(failure)?
                    .ok_or(io::ErrorKind::InvalidData)?;
                owner.active = Some(active);
                drop(manager);
                let ready = lease.wait_ready();
                futures::pin_mut!(ready, canceled);
                match futures::future::select(ready, canceled).await {
                    futures::future::Either::Left((result, _)) => result,
                    futures::future::Either::Right(_) => Err(io::ErrorKind::Interrupted.into()),
                }
            }
            .await;
            // A canceled receiver drops the returned lease on this I/O task.
            let _ = reply.send(activating.map(|()| lease));
        })?
        .forget();
        result.await.map_err(failure)?
    }

    async fn wait_ready(&self) -> io::Result<()> {
        let owner = self.owner.as_ref().unwrap();
        wait_active(
            &owner.bus,
            owner.active.as_ref().unwrap(),
            owner.activation_timeout,
        )
        .await
    }
    /// # Errors
    /// Reports denied association, incompatible hardware or activation failure.
    pub async fn join(credentials: &Credentials) -> io::Result<Self> {
        Self::activate(credentials, false).await
    }
    /// # Errors
    /// Reports denied hotspot creation, incompatible hardware or address setup failure.
    pub async fn host(id: u64, port: u16) -> io::Result<(Self, Credentials, SocketAddr)> {
        let mut entropy = [0; 16];
        getrandom::fill(&mut entropy).map_err(failure)?;
        let password = hex::encode(entropy);
        let credentials = Credentials {
            ssid: format!("NFM-{id:012x}"),
            password,
        };
        let lease = Self::activate(&credentials, true).await?;
        let address = lease.local_address().await?;
        Ok((lease, credentials, SocketAddr::new(address, port)))
    }
    /// The local address is not an assumed remote game endpoint.
    /// # Errors
    /// Reports an inactive connection or missing native IP configuration.
    pub async fn local_address(&self) -> io::Result<IpAddr> {
        let owner = self.owner.as_ref().ok_or(io::ErrorKind::NotConnected)?;
        let active = proxy(
            &owner.bus,
            owner
                .active
                .as_ref()
                .ok_or(io::ErrorKind::NotConnected)?
                .as_str(),
            "org.freedesktop.NetworkManager.Connection.Active",
        )
        .await?;
        let path: OwnedObjectPath = active.get_property("Ip4Config").await.map_err(failure)?;
        let config = proxy(
            &owner.bus,
            path.as_str(),
            "org.freedesktop.NetworkManager.IP4Config",
        )
        .await?;
        let addresses: Vec<BTreeMap<String, OwnedVariant>> =
            config.get_property("AddressData").await.map_err(failure)?;
        addresses
            .iter()
            .filter_map(|row| row.get("address"))
            .filter_map(|v| <&str>::try_from(v).ok())
            .filter_map(|s| s.parse::<IpAddr>().ok())
            .find(|ip| !ip.is_unspecified())
            .ok_or_else(|| io::Error::other("Hotspot has no usable IPv4 address"))
    }
}
async fn wait_active(
    bus: &Connection,
    path: &OwnedObjectPath,
    timeout: Duration,
) -> io::Result<()> {
    let active = proxy(
        bus,
        path.as_str(),
        "org.freedesktop.NetworkManager.Connection.Active",
    )
    .await?;
    let until = Instant::now() + timeout;
    loop {
        match active.get_property::<u32>("State").await.map_err(failure)? {
            2 => return Ok(()),
            3 | 4 => return Err(io::Error::other("Wi-Fi activation failed")),
            _ => {}
        }
        if Instant::now() >= until {
            return Err(io::ErrorKind::TimedOut.into());
        }
        nfm_runtime::sleep(Duration::from_millis(100)).await;
    }
}
fn section(pairs: Vec<(&str, Variant<'static>)>) -> BTreeMap<String, Variant<'static>> {
    pairs.into_iter().map(|(k, v)| (k.into(), v)).collect()
}
fn profile(kind: &'static str, name: &'static str, ipv4: &'static str) -> io::Result<Settings> {
    let mut entropy = [0; 16];
    getrandom::fill(&mut entropy).map_err(failure)?;
    let uuid = uuid::Builder::from_random_bytes(entropy)
        .into_uuid()
        .to_string();
    Ok([
        (
            "connection".into(),
            section(vec![
                ("id", Variant::from(name)),
                ("uuid", Variant::from(uuid)),
                ("type", Variant::from(kind)),
                ("autoconnect", Variant::from(false)),
            ]),
        ),
        (
            "ipv4".into(),
            section(vec![("method", Variant::from(ipv4))]),
        ),
        (
            "ipv6".into(),
            section(vec![("method", Variant::from("disabled"))]),
        ),
    ]
    .into_iter()
    .collect())
}
fn settings(credentials: &Credentials, host: bool) -> io::Result<Settings> {
    credentials.validate()?;
    let mut profile = profile(
        "802-11-wireless",
        "Need for Madness temporary Wi-Fi",
        if host { "shared" } else { "auto" },
    )?;
    profile.insert(
        "802-11-wireless".into(),
        section(vec![
            ("ssid", Variant::from(credentials.ssid.as_bytes().to_vec())),
            (
                "mode",
                Variant::from(if host { "ap" } else { "infrastructure" }),
            ),
        ]),
    );
    profile.insert(
        "802-11-wireless-security".into(),
        section(vec![
            ("key-mgmt", Variant::from("wpa-psk")),
            ("proto", Variant::from(vec!["rsn"])),
            ("psk", Variant::from(credentials.password.clone())),
        ]),
    );
    Ok(profile)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn temporary_profiles_use_the_native_settings_signature_and_do_not_autoconnect() {
        use zbus::zvariant::Type;
        let credentials = Credentials {
            ssid: "NFM test".into(),
            password: "temporary-password".into(),
        };
        assert_eq!(Settings::SIGNATURE.to_string(), "a{sa{sv}}");
        for host in [false, true] {
            let profile = settings(&credentials, host).unwrap();
            assert!(!bool::try_from(&profile["connection"]["autoconnect"]).unwrap());
            assert_eq!(
                <&str>::try_from(&profile["ipv4"]["method"]).unwrap(),
                if host { "shared" } else { "auto" }
            );
        }
    }
}

#[cfg(test)]
#[path = "wifi_tests.rs"]
mod lifecycle_tests;
