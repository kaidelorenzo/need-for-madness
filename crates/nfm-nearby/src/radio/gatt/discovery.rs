use super::{Adapter, Beacon, Device, GAME, PRESENCE, game_service, wire};
use bluest::AdvertisementData;
#[cfg(not(target_os = "android"))]
use bluest::DeviceId;
#[cfg(target_os = "android")]
type DeviceId = String;
use futures::{FutureExt, StreamExt, future::LocalBoxFuture, stream::FuturesUnordered};
use std::{collections::BTreeSet, io, time::Duration};

// bluest excludes connected BlueZ devices from scan results. A public presence
// read can leave the link connected even after the browser has been reopened.
// Feed matching services into the same bounded, deduplicated presence probes.
#[cfg(target_os = "linux")]
pub(super) fn connected_games(
    adapter: &Adapter,
) -> impl futures::Stream<Item = super::AdvertisingDevice> {
    futures::stream::unfold(false, move |delay| async move {
        if delay {
            nfm_runtime::sleep(Duration::from_secs(4)).await;
        }
        let devices = wire::bounded(async {
            adapter
                .connected_devices_with_services(&[GAME])
                .await
                .map_err(io::Error::other)
        })
        .await
        .unwrap_or_else(|error| {
            tracing::debug!(%error, "Could not enumerate connected Bluetooth games");
            Vec::new()
        });
        Some((futures::stream::iter(devices), true))
    })
    .flatten()
    .map(|device| super::AdvertisingDevice {
        device,
        rssi: None,
        adv_data: AdvertisementData {
            services: vec![GAME],
            service_data: std::collections::HashMap::new(),
            local_name: None,
            manufacturer_data: None,
            tx_power_level: None,
            is_connectable: true,
        },
    })
}

#[test]
fn only_probe_game_uuid_without_a_beacon() {
    let mut data = AdvertisementData {
        services: vec![],
        service_data: std::collections::HashMap::new(),
        local_name: None,
        manufacturer_data: None,
        tx_power_level: None,
        is_connectable: true,
    };
    assert!(!needs_probe(&data));
    data.services.push(GAME);
    assert!(needs_probe(&data));
    data.local_name = Some("NFMB-old".into());
    assert!(!needs_probe(&data));
    data.local_name = None;
    data.service_data.insert(GAME, vec![0]);
    assert!(!needs_probe(&data));
}

pub(super) fn needs_probe(data: &AdvertisementData) -> bool {
    data.services.contains(&GAME)
        && !data.service_data.contains_key(&GAME)
        && !data
            .service_data
            .contains_key(&uuid::Uuid::from_u128(GAME.as_u128().swap_bytes()))
        && !data
            .local_name
            .as_deref()
            .is_some_and(|name| name.starts_with("NFMB-"))
}

// Windows can fit the service UUID but omit its optional service data. BlueZ
// stops yielding scan results once connected, so refresh successful reads.
type Probe = LocalBoxFuture<'static, (Device, u8, Option<(Beacon, super::Characteristic)>)>;
#[derive(Default)]
pub(super) struct Probes {
    active: BTreeSet<DeviceId>,
    reads: FuturesUnordered<Probe>,
}
impl Probes {
    pub fn start(&mut self, adapter: &Adapter, device: Device, protocol: u8) {
        if self.active.len() < super::MAX_PEERS && self.active.insert(device.id()) {
            let adapter = adapter.clone();
            self.schedule(device.clone(), protocol, async move {
                game_service(&adapter, &device)
                    .await?
                    .discover_characteristics_with_uuid(PRESENCE)
                    .await
                    .map_err(io::Error::other)?
                    .into_iter()
                    .next()
                    .ok_or_else(|| io::ErrorKind::NotFound.into())
            });
        }
    }
    fn schedule(
        &self,
        device: Device,
        protocol: u8,
        lookup: impl Future<Output = io::Result<super::Characteristic>> + 'static,
    ) {
        self.reads.push(
            async move {
                let result = wire::bounded(async {
                    let attribute = lookup.await?;
                    let bytes = attribute.read().await.map_err(io::Error::other)?;
                    Ok((Beacon::decode(&bytes, GAME, protocol)?, attribute))
                })
                .await;
                if let Err(error) = &result {
                    tracing::debug!(%error, "Bluetooth presence read failed");
                    nfm_runtime::sleep(Duration::from_secs(2)).await;
                }
                (device, protocol, result.ok())
            }
            .boxed_local(),
        );
    }
    pub async fn next(&mut self) -> Option<(Beacon, Device)> {
        if self.reads.is_empty() {
            return futures::future::pending().await;
        }
        let (device, protocol, result) = self.reads.next().await?;
        if let Some((beacon, attribute)) = result {
            self.schedule(device.clone(), protocol, async move {
                nfm_runtime::sleep(Duration::from_secs(2)).await;
                Ok(attribute)
            });
            Some((beacon, device))
        } else {
            self.active.remove(&device.id());
            None
        }
    }
}

// An inbound OPEN can arrive without a scan result. Resolve only the
// connected writer using its BlueZ address or Windows device ID.
pub(super) async fn resolve(
    adapter: &Adapter,
    device: Option<Device>,
    client: Option<&str>,
) -> io::Result<Device> {
    if let Some(device) = device {
        // Pairing can replace a private advertiser address with a different
        // device identity. Reply to the encrypted writer on desktop hosts.
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        let matches = client.is_none_or(|id| device.id().to_string().eq_ignore_ascii_case(id));
        #[cfg(not(any(target_os = "windows", target_os = "linux")))]
        let matches = true;
        if matches {
            return Ok(device);
        }
        tracing::info!("Bluetooth writer differs from scan result, resolving the connected writer");
    }
    let client = client.ok_or(io::ErrorKind::NotConnected)?;
    // Windows can deliver the write before its connected-device list updates.
    #[cfg(target_os = "windows")]
    if let Ok(id) = super::windows_scan::device_id(client.as_ref())
        && let Ok(device) = adapter.open_device(&id).await
    {
        return Ok(device);
    }
    #[cfg(target_os = "android")]
    {
        let _ = adapter;
        Ok(Device(client.to_owned()))
    }
    #[cfg(target_os = "linux")]
    {
        bluez_writer(adapter, client).await
    }
    #[cfg(not(any(target_os = "android", target_os = "linux")))]
    adapter
        .connected_devices()
        .await
        .map_err(io::Error::other)?
        .into_iter()
        .find(|device| device.id().to_string().eq_ignore_ascii_case(client))
        .ok_or_else(|| io::Error::other("Bluetooth return connection unavailable"))
}

// BlueZ can keep a private address in a device's D-Bus path while its
// Address property changes to the identity address during pairing. bluest
// uses the path for device IDs. Keep that handle for subsequent GATT I/O.
#[cfg(target_os = "linux")]
async fn bluez_writer(adapter: &Adapter, client: &str) -> io::Result<Device> {
    let writer = client.parse::<bluer::Address>().map_err(io::Error::other)?;
    let session = bluer::Session::new().await.map_err(io::Error::other)?;
    let bluez = session.default_adapter().await.map_err(io::Error::other)?;
    for delay in [0, 100, 300, 600] {
        if delay != 0 {
            nfm_runtime::sleep(Duration::from_millis(delay)).await;
        }
        let devices = adapter
            .connected_devices()
            .await
            .map_err(io::Error::other)?;
        if let Some(device) = devices
            .iter()
            .find(|d| d.id().to_string().eq_ignore_ascii_case(client))
        {
            return Ok(device.clone());
        }
        for device in devices {
            let path = device
                .id()
                .to_string()
                .parse::<bluer::Address>()
                .map_err(io::Error::other)?;
            let peer = bluez.device(path).map_err(io::Error::other)?;
            if peer
                .remote_address()
                .await
                .is_ok_and(|address| address == writer)
            {
                tracing::info!("Resolved Bluetooth writer by BlueZ identity address");
                return Ok(device);
            }
        }
    }
    Err(io::Error::other("Bluetooth return connection unavailable"))
}
