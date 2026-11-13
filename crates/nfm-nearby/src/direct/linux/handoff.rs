//! Exclusive ownership of one physical Wi-Fi interface. `NetworkManager` keeps
//! managing other interfaces and regains this one only after our supplicant
//! interface has been removed. Mutating setup finishes even if its caller cancels.
use super::{P2P, ROOT, SERVICE, failure, proxy};
use futures::channel::oneshot;
use std::{
    collections::BTreeMap,
    io,
    time::{Duration, Instant},
};
use zbus::{Connection, OwnedObjectPath, Variant};
const NM: &str = "org.freedesktop.NetworkManager";
const NM_ROOT: &str = "/org/freedesktop/NetworkManager";
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
pub(super) struct Owner {
    pub bus: Connection,
    pub interface: String,
    pub supplicant: String,
    manager: String,
    pub path: Option<OwnedObjectPath>,
    device: OwnedObjectPath,
    previous: Option<OwnedObjectPath>,
    released_nm: bool,
    ownership: Option<futures::lock::OwnedMutexGuard<()>>,
}
impl Owner {
    pub async fn claim(bus: Connection, interface: String) -> io::Result<Self> {
        let (deliver, result) = oneshot::channel();
        nfm_runtime::spawn(async move {
            let owner = Self::acquire(bus, interface).await;
            // Sending to a canceled caller drops the owner and restores the radio.
            let _ = deliver.send(owner);
        })?
        .forget();
        result.await.map_err(failure)?
    }
    #[allow(
        clippy::too_many_lines,
        reason = "Keep the ownership transaction and its cleanup guard together"
    )]
    async fn acquire(bus: Connection, interface: String) -> io::Result<Self> {
        validate_interface(&interface)?;
        let ownership = crate::wifi::ownership().lock_owned().await;
        // Pin daemon identities: object paths can be reused after a restart.
        let names = proxy(
            &bus,
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
        )
        .await?;
        let manager: String = names.call("GetNameOwner", &(NM,)).await.map_err(failure)?;
        let supplicant: String = names
            .call("GetNameOwner", &(SERVICE,))
            .await
            .map_err(failure)?;
        drop(names);
        let nm = proxy(&bus, &manager, NM_ROOT, NM).await?;
        let device: OwnedObjectPath = nm
            .call("GetDeviceByIpIface", &(&interface,))
            .await
            .map_err(failure)?;
        let properties = proxy(&bus, &manager, device.as_str(), DEVICE).await?;
        if properties
            .get_property::<u32>("DeviceType")
            .await
            .map_err(failure)?
            != 2
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Selected interface is not Wi-Fi",
            ));
        }
        let was_managed: bool = properties.get_property("Managed").await.map_err(failure)?;
        if !was_managed {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "Selected Wi-Fi radio is already owned outside NetworkManager",
            ));
        }
        let active: OwnedObjectPath = properties
            .get_property("ActiveConnection")
            .await
            .map_err(failure)?;
        let previous = if active.as_str() == "/" {
            None
        } else {
            Some(
                proxy(
                    &bus,
                    &manager,
                    active.as_str(),
                    "org.freedesktop.NetworkManager.Connection.Active",
                )
                .await?
                .get_property("Connection")
                .await
                .map_err(failure)?,
            )
        };
        drop(properties);
        drop(nm);
        let mut owner = Self {
            bus,
            interface,
            supplicant,
            manager,
            path: None,
            device,
            previous,
            released_nm: true,
            ownership: Some(ownership),
        };
        owner.set_managed(false).await?;
        let root = proxy(&owner.bus, &owner.supplicant, ROOT, SERVICE).await?;
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let old: Result<OwnedObjectPath, _> =
                root.call("GetInterface", &(&owner.interface,)).await;
            match old {
                Ok(_) if Instant::now() < deadline => {
                    nfm_runtime::sleep(Duration::from_millis(25)).await;
                }
                Ok(_) => {
                    return Err(io::Error::new(
                        io::ErrorKind::WouldBlock,
                        "Previous supplicant interface did not release the Wi-Fi radio",
                    ));
                }
                Err(zbus::Error::MethodError(name, _, _))
                    if name.as_str() == "fi.w1.wpa_supplicant1.InterfaceUnknown" =>
                {
                    break;
                }
                Err(error) => return Err(failure(error)),
            }
        }
        let settings: BTreeMap<&str, Variant<'_>> = [
            ("Ifname", Variant::from(owner.interface.as_str())),
            ("Driver", Variant::from("nl80211")),
        ]
        .into_iter()
        .collect();
        owner.path = Some(
            root.call("CreateInterface", &(settings,))
                .await
                .map_err(failure)?,
        );
        drop(root);
        Ok(owner)
    }
    async fn set_managed(&self, managed: bool) -> io::Result<()> {
        let properties = proxy(
            &self.bus,
            &self.manager,
            self.device.as_str(),
            "org.freedesktop.DBus.Properties",
        )
        .await?;
        let _: Option<()> = properties
            .call_with_flags(
                "Set",
                zbus::proxy::MethodFlags::ALLOW_INTERACTIVE_AUTH,
                &(DEVICE, "Managed", Variant::from(managed)),
            )
            .await
            .map_err(failure)?;
        Ok(())
    }
    pub async fn close(mut self) {
        self.cleanup().await;
    }
    async fn cleanup(&mut self) {
        if !self.released_nm {
            return;
        }
        self.released_nm = false;
        let Ok(device) = proxy(&self.bus, &self.manager, self.device.as_str(), DEVICE).await else {
            return;
        };
        // An external management change takes precedence over our old snapshot.
        if device.get_property::<bool>("Managed").await.unwrap_or(true) {
            return;
        }
        if let Some(owned) = self.path.take() {
            let Ok(root) = proxy(&self.bus, &self.supplicant, ROOT, SERVICE).await else {
                return;
            };
            let current: Result<OwnedObjectPath, _> =
                root.call("GetInterface", &(&self.interface,)).await;
            match &current {
                Ok(path) if path != &owned => return,
                Err(zbus::Error::MethodError(name, _, _))
                    if name.as_str() == "fi.w1.wpa_supplicant1.InterfaceUnknown" => {}
                Err(error) => {
                    tracing::warn!(%error, "Cannot establish ownership during Wi-Fi Direct teardown");
                    return;
                }
                Ok(_) => {}
            }
            if current.is_ok() {
                if let Ok(p2p) = proxy(&self.bus, &self.supplicant, owned.as_str(), P2P).await {
                    let _: Result<(), _> = p2p.call("Cancel", &()).await;
                    let _: Result<(), _> = p2p.call("Disconnect", &()).await;
                }
                let removed: Result<(), _> = root.call("RemoveInterface", &(&owned,)).await;
                if removed.is_err() {
                    tracing::warn!(
                        "Could not release the owned Wi-Fi Direct interface; leaving NetworkManager detached"
                    );
                    return;
                }
            }
        }
        if self.set_managed(true).await.is_err() {
            return;
        }
        if let Some(previous) = self.previous.take()
            && device
                .get_property::<OwnedObjectPath>("ActiveConnection")
                .await
                .is_ok_and(|p| p.as_str() == "/")
            && let Ok(manager) = proxy(&self.bus, &self.manager, NM_ROOT, NM).await
        {
            let _: Result<OwnedObjectPath, _> = manager
                .call(
                    "ActivateConnection",
                    &(
                        &previous,
                        &self.device,
                        OwnedObjectPath::try_from("/").unwrap(),
                    ),
                )
                .await;
        }
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        if !self.released_nm {
            return;
        }
        self.released_nm = false;
        let owner = Self {
            bus: self.bus.clone(),
            interface: self.interface.clone(),
            supplicant: self.supplicant.clone(),
            manager: self.manager.clone(),
            path: self.path.take(),
            device: self.device.clone(),
            previous: self.previous.take(),
            released_nm: true,
            ownership: self.ownership.take(),
        };
        // claim() already initialized the executor. Keep the ownership guard
        // until native teardown and restoration have both finished.
        if let Ok(task) = nfm_runtime::spawn(owner.close()) {
            task.forget();
        }
    }
}

fn validate_interface(interface: &str) -> io::Result<()> {
    if interface.is_empty()
        || interface.len() > 15
        || !interface
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(())
}
