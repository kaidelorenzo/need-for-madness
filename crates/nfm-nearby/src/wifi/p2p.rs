//! `NetworkManager` device discovery and negotiated Wi-Fi Direct connections.
//! This is physical peer discovery, not discovery of game lobbies. `NetworkManager`
//! owns negotiation, addressing and DHCP on either side of the resulting group.
use super::{Lease, Settings, Target, failure, profile, proxy, section};
use serde::{Deserialize, Serialize};
use std::io;
use zbus::{Connection, OwnedObjectPath, Variant};
const DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const P2P: &str = "org.freedesktop.NetworkManager.Device.WifiP2P";
const PEER: &str = "org.freedesktop.NetworkManager.WifiP2PPeer";

/// Connection intent is independent of logical lobby ownership. Negotiation may
/// make either peer the radio owner; joining must retain an existing group.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectMode {
    #[default]
    Negotiate,
    JoinExisting,
}
impl ConnectMode {
    /// Capabilities of this adapter, not a guess based on the peer's name or IP.
    /// # Errors
    /// The current NM profile API cannot request native existing-group joining.
    pub fn require_supported(self) -> io::Result<()> {
        match self {
            Self::Negotiate => Ok(()),
            Self::JoinExisting => Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "NetworkManager does not expose existing Wi-Fi Direct group joining",
            )),
        }
    }
}

/// Native device identity; constructing a peer requires observing it through NM.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    device: OwnedObjectPath,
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
    /// Both ends participate in native negotiation; radio group ownership is
    /// independent of game hosting. Existing-group enrollment is separate.
    /// # Errors
    /// Reports stale discovery, denied activation or failed group formation.
    pub async fn connect(&self, mode: ConnectMode) -> io::Result<Lease> {
        mode.require_supported()?;
        self.connect_on(Connection::system().await.map_err(failure)?, mode)
            .await
    }
    pub(super) async fn connect_on(&self, bus: Connection, mode: ConnectMode) -> io::Result<Lease> {
        mode.require_supported()?;
        let peer = proxy(&bus, self.path.as_str(), PEER).await?;
        let current: String = peer.get_property("HwAddress").await.map_err(failure)?;
        if mac(&current)?.ne(&self.address) {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "Wi-Fi Direct peer changed since discovery",
            ));
        }
        Lease::activate_profile(
            bus.clone(),
            Target::P2p(self.device.clone()),
            settings(&self.address)?,
        )
        .await
    }
}

/// Native discovery is shared by NM applications. Each Find is bounded to ten
/// seconds; dropping this reader does not call global `StopFind` and cancel a
/// different application's scan or `NetworkManager`'s activation search.
pub struct Discovery {
    bus: Connection,
    devices: Vec<OwnedObjectPath>,
}
impl Discovery {
    /// # Errors
    /// Reports unavailable P2P hardware, the system service or discovery permission.
    pub async fn new() -> io::Result<Self> {
        Self::on(Connection::system().await.map_err(failure)?).await
    }
    pub(super) async fn on(bus: Connection) -> io::Result<Self> {
        let manager = proxy(&bus, super::ROOT, super::SERVICE).await?;
        let devices: Vec<OwnedObjectPath> =
            manager.call("GetDevices", &()).await.map_err(failure)?;
        let mut supported = Vec::new();
        for path in devices {
            let device = proxy(&bus, path.as_str(), DEVICE).await?;
            if device
                .get_property::<u32>("DeviceType")
                .await
                .map_err(failure)?
                == super::P2P_DEVICE
            {
                supported.push(path);
            }
        }
        if supported.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "NetworkManager reports no Wi-Fi Direct device",
            ));
        }
        drop(manager);
        let discovery = Self {
            bus,
            devices: supported,
        };
        discovery.refresh().await?;
        Ok(discovery)
    }
    /// # Errors
    /// Reports denied or unavailable discovery. Known active connections and
    /// our in-flight activations are left in charge of their own searches.
    pub async fn refresh(&self) -> io::Result<()> {
        let _ownership = super::ownership().try_lock_owned().ok_or_else(|| {
            io::Error::new(io::ErrorKind::WouldBlock, "Wi-Fi setup is already in use")
        })?;
        for device in &self.devices {
            let state: u32 = proxy(&self.bus, device.as_str(), DEVICE)
                .await?
                .get_property("State")
                .await
                .map_err(failure)?;
            // PREPARE through ACTIVATED: StartFind can replace NM's own search.
            if (40..=100).contains(&state) {
                return Err(io::Error::new(
                    io::ErrorKind::WouldBlock,
                    "NetworkManager is using the Wi-Fi Direct device",
                ));
            }
            let p2p = proxy(&self.bus, device.as_str(), P2P).await?;
            let options = [("timeout", Variant::from(10_i32))]
                .into_iter()
                .collect::<std::collections::BTreeMap<_, _>>();
            let _: Option<()> = p2p
                .call_with_flags(
                    "StartFind",
                    zbus::proxy::MethodFlags::ALLOW_INTERACTIVE_AUTH,
                    &(options,),
                )
                .await
                .map_err(failure)?;
        }
        Ok(())
    }
    /// Cached native peers; callers can poll while the bounded scan is running.
    /// # Errors
    /// Reports service/device loss. A peer disappearing during lookup is skipped.
    pub async fn peers(&self) -> io::Result<Vec<Peer>> {
        let mut peers = Vec::new();
        for device in &self.devices {
            let p2p = proxy(&self.bus, device.as_str(), P2P).await?;
            let paths: Vec<OwnedObjectPath> = p2p.get_property("Peers").await.map_err(failure)?;
            for path in paths.into_iter().take(crate::radio::MAX_DISCOVERED) {
                let peer = proxy(&self.bus, path.as_str(), PEER).await?;
                let Ok(address) = peer.get_property::<String>("HwAddress").await else {
                    continue;
                };
                let Ok(address) = mac(&address) else { continue };
                let name = peer
                    .get_property::<String>("Name")
                    .await
                    .unwrap_or_default()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(64)
                    .collect::<String>();
                peers.push(Peer {
                    device: device.clone(),
                    path: path.clone(),
                    name: if name.trim().is_empty() {
                        address.clone()
                    } else {
                        name
                    },
                    address,
                });
            }
        }
        Ok(peers)
    }
}
fn mac(value: &str) -> io::Result<String> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidData);
    if value.len() != 17
        || value
            .as_bytes()
            .chunks(3)
            .any(|part| part.len() < 2 || part.get(2).is_some_and(|c| *c != b':'))
    {
        return Err(invalid());
    }
    let bytes = hex::decode(value.replace(':', "")).map_err(|_| invalid())?;
    if bytes.len() != 6 || bytes[0] & 1 != 0 || bytes.iter().all(|b| *b == 0) {
        return Err(invalid());
    }
    Ok(value.to_ascii_uppercase())
}
fn settings(peer: &str) -> io::Result<Settings> {
    let mut profile = profile(
        "wifi-p2p",
        "Need for Madness temporary Wi-Fi Direct",
        "auto",
    )?;
    profile.insert(
        "wifi-p2p".into(),
        section(vec![
            ("peer", Variant::from(mac(peer)?)),
            ("wps-method", Variant::from(2_u32)),
        ]),
    );
    Ok(profile)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn joining_is_rejected_before_accessing_any_system_service() {
        let peer = Peer {
            device: OwnedObjectPath::try_from("/nfm/test_missing_device").unwrap(),
            path: OwnedObjectPath::try_from("/nfm/test_missing_peer").unwrap(),
            name: "Test".into(),
            address: "02:00:00:00:00:01".into(),
        };
        let result = nfm_runtime::block_on(peer.connect(ConnectMode::JoinExisting)).unwrap();
        assert!(matches!(result, Err(error) if error.kind() == io::ErrorKind::Unsupported));
    }
    #[test]
    fn negotiation_delegates_radio_role_and_ip_to_networkmanager() {
        let profile = settings("02:ab:00:01:02:03").unwrap();
        assert_eq!(
            <&str>::try_from(&profile["wifi-p2p"]["peer"]).unwrap(),
            "02:AB:00:01:02:03"
        );
        assert_eq!(
            <&str>::try_from(&profile["ipv4"]["method"]).unwrap(),
            "auto"
        );
        assert!(!profile.contains_key("802-11-wireless-security"));
        for bad in [
            "00:00:00:00:00:00",
            "ff:ff:ff:ff:ff:ff",
            "02:00:00:00:00:GG",
            "02:00:00:00:00:00extra",
        ] {
            assert!(settings(bad).is_err());
        }
    }
}
