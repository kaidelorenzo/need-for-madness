//! Borrow the station's existing supplicant object. No `NetworkManager` device
//! management writes, primary-interface disconnects or global P2P cancellation.
use super::{Control, P2P, Peer, ROOT, SERVICE, failure, proxy};
use std::{collections::BTreeMap, io};
use zbus::{Connection, OwnedObjectPath, OwnedVariant, Proxy, Variant};

type Config = BTreeMap<String, OwnedVariant>;
fn unsupported() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "A separate Wi-Fi Direct interface is unavailable. Keep Wi-Fi connected and try LAN instead.",
    )
}

async fn config(p2p: &Proxy<'_>) -> io::Result<Config> {
    p2p.get_property("P2PDeviceConfig").await.map_err(failure)
}
fn name(config: &Config) -> io::Result<&str> {
    config
        .get("DeviceName")
        .map_or(Ok(""), |v| <&str>::try_from(v).map_err(failure))
}
async fn set_name(p2p: &Proxy<'_>, value: &str) -> io::Result<()> {
    p2p.set_property(
        "P2PDeviceConfig",
        BTreeMap::from([("DeviceName", Variant::from(value))]),
    )
    .await
    .map_err(failure)
}

// The supplicant can reuse the station even with NoGroupIface=false on a
// nonconcurrent driver. Require a live, dedicated P2P management device on
// the station's own phy. Reject conflicts and unknown layouts before forming.
fn dedicated(inventory: &str, station: &str) -> bool {
    inventory.split("phy#").skip(1).any(|phy| {
        let mut selected = false;
        let mut managed = false;
        let mut p2p = false;
        for line in phy.lines().map(str::trim) {
            if let Some(interface) = line.strip_prefix("Interface ") {
                selected = interface == station;
            } else if line.starts_with("Unnamed/") {
                selected = false;
            } else if let Some(kind) = line.strip_prefix("type ") {
                match kind {
                    "managed" if selected && !managed => managed = true,
                    "P2P-device" if !p2p => p2p = true,
                    _ => return false,
                }
            }
        }
        managed && p2p
    })
}
pub(super) async fn inventory() -> io::Result<String> {
    let output = nfm_runtime::spawn_blocking(|| {
        std::process::Command::new("/usr/bin/iw")
            .env_clear()
            .env("LC_ALL", "C")
            .arg("dev")
            .output()
    })?
    .await??;
    if !output.status.success() {
        return Err(unsupported());
    }
    String::from_utf8(output.stdout).map_err(failure)
}

struct Changes {
    control: Control,
    station: String,
    renamed: Option<(String, String)>,
    group: Option<(OwnedObjectPath, OwnedObjectPath)>,
    _guard: futures::lock::OwnedMutexGuard<()>,
}
pub(super) struct Lease(Option<Changes>);
impl Lease {
    pub(super) async fn borrow(bus: Connection, station: &str) -> io::Result<(Control, Self)> {
        let guard = crate::wifi::ownership().lock_owned().await;
        let names = proxy(
            &bus,
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
        )
        .await?;
        let supplicant: String = names
            .call("GetNameOwner", &(SERVICE,))
            .await
            .map_err(failure)?;
        let root = proxy(&bus, &supplicant, ROOT, SERVICE).await?;
        let path: OwnedObjectPath = root
            .call("GetInterface", &(station,))
            .await
            .map_err(failure)?;
        let p2p = proxy(&bus, &supplicant, path.as_str(), P2P).await?;
        if p2p
            .get_property::<OwnedObjectPath>("Group")
            .await
            .map_err(failure)?
            .as_str()
            != "/"
        {
            return Err(io::Error::other("A Wi-Fi Direct group is already active"));
        }
        let control = Control {
            bus: bus.clone(),
            supplicant: supplicant.clone(),
            path: path.clone(),
        };
        Ok((
            control.clone(),
            Self(Some(Changes {
                control,
                station: station.into(),
                renamed: None,
                group: None,
                _guard: guard,
            })),
        ))
    }
    pub(super) async fn prepare(
        &mut self,
        inventory: &str,
        p2p: &Proxy<'_>,
        tag: Option<String>,
    ) -> io::Result<()> {
        let changes = self.0.as_mut().ok_or(io::ErrorKind::NotConnected)?;
        let current = config(p2p).await?;
        if !dedicated(inventory, &changes.station) || !allows_group(&current) {
            return Err(unsupported());
        }
        if let Some(tag) = tag {
            changes.renamed = Some((name(&current)?.to_owned(), tag.clone()));
            set_name(p2p, &tag).await?;
        }
        Ok(())
    }
    pub(super) async fn record_group(
        &mut self,
        properties: &Config,
        interface: &OwnedObjectPath,
        group: &OwnedObjectPath,
        ifname: &str,
        peer: Option<&Peer>,
    ) -> io::Result<()> {
        let changes = self.0.as_mut().ok_or(io::ErrorKind::NotConnected)?;
        let role = properties
            .get("role")
            .and_then(|v| <&str>::try_from(v).ok());
        if interface == &changes.control.path
            || ifname == changes.station
            || group.as_str() == "/"
            || role != Some(if peer.is_some() { "client" } else { "GO" })
            || properties
                .get("persistent")
                .and_then(|v| bool::try_from(v).ok())
                != Some(false)
        {
            return Err(unsupported());
        }
        let p2p = proxy(
            &changes.control.bus,
            &changes.control.supplicant,
            interface.as_str(),
            P2P,
        )
        .await?;
        if let Some(peer) = peer
            && p2p
                .get_property::<OwnedObjectPath>("PeerGO")
                .await
                .map_err(failure)?
                != peer.path
        {
            return Err(io::Error::other("Unexpected Wi-Fi Direct group owner"));
        }
        changes.group = Some((interface.clone(), group.clone()));
        Ok(())
    }
    pub(super) async fn close(mut self) {
        if let Some(changes) = self.0.take() {
            changes.close().await;
        }
    }
}
fn allows_group(config: &Config) -> bool {
    config
        .get("NoGroupIface")
        .and_then(|v| bool::try_from(v).ok())
        == Some(false)
}
impl Control {
    pub(super) async fn p2p(&self) -> io::Result<Proxy<'_>> {
        proxy(&self.bus, &self.supplicant, self.path.as_str(), P2P).await
    }
}
impl Changes {
    async fn disconnect(
        &self,
        interface: &OwnedObjectPath,
        expected: &OwnedObjectPath,
    ) -> io::Result<()> {
        let group = proxy(
            &self.control.bus,
            &self.control.supplicant,
            interface.as_str(),
            P2P,
        )
        .await?;
        if group
            .get_property::<OwnedObjectPath>("Group")
            .await
            .map_err(failure)?
            == *expected
        {
            let _: () = group.call("Disconnect", &()).await.map_err(failure)?;
        }
        Ok(())
    }
    async fn restore(&self, original: &str, tag: &str) -> io::Result<()> {
        let p2p = self.control.p2p().await?;
        if name(&config(&p2p).await?)? == tag {
            set_name(&p2p, original).await?;
        }
        Ok(())
    }
    async fn close(self) {
        if let Some((interface, group)) = &self.group
            && let Err(error) = self.disconnect(interface, group).await
        {
            tracing::warn!(%error,"Cannot release the Wi-Fi Direct group");
        }
        if let Some((original, tag)) = &self.renamed
            && let Err(error) = self.restore(original, tag).await
        {
            tracing::warn!(%error,"Cannot restore the Wi-Fi Direct device name");
        }
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(changes) = self.0.take()
            && (changes.group.is_some() || changes.renamed.is_some())
        {
            match nfm_runtime::spawn(changes.close()) {
                Ok(task) => task.forget(),
                Err(error) => tracing::warn!(%error,"Could not schedule Wi-Fi Direct cleanup"),
            }
        }
    }
}

#[test]
fn dedicated_device_must_share_the_station_radio_without_another_group() {
    let dev = "phy#0\n Unnamed/non-netdev interface\n type P2P-device\n";
    let sta = " Interface wlan0\n type managed\n";
    assert!(dedicated(&format!("{dev}{sta}"), "wlan0"));
    for layout in [
        format!("{dev}phy#1\n{sta}"),
        format!("phy#1\n{sta}"),
        format!("{dev}{sta} Interface p2p-wlan0-1\n type P2P-GO\n"),
    ] {
        assert!(!dedicated(&layout, "wlan0"));
    }
    assert!(!allows_group(&Config::new()));
    for disabled in [true, false] {
        assert_eq!(
            allows_group(&Config::from([("NoGroupIface".into(), disabled.into())])),
            !disabled
        );
    }
}
