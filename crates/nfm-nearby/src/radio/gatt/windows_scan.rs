//! Filter before opening `WinRT` devices. bluest 0.7 queues every raw packet
//! ahead of a serial device lookup, including unrelated Bluetooth traffic.
use super::{Adapter, AdvertisingDevice, GAME};
use bluest::{AdvertisementData, DeviceId};
use futures::{Stream, StreamExt};
use std::io;
use windows::{
    Devices::Bluetooth::{
        Advertisement::{
            BluetoothLEAdvertisementReceivedEventArgs, BluetoothLEAdvertisementWatcher,
            BluetoothLEScanningMode,
        },
        BluetoothLEDevice,
    },
    Foundation::TypedEventHandler,
    Storage::Streams::DataReader,
};

struct Watcher(BluetoothLEAdvertisementWatcher);
impl Drop for Watcher {
    fn drop(&mut self) {
        let _ = self.0.Stop();
    }
}

fn packet(
    event: &BluetoothLEAdvertisementReceivedEventArgs,
) -> windows::core::Result<Option<AdvertisementData>> {
    let adv = event.Advertisement()?;
    let name = adv.LocalName()?.to_string();
    let mut data = AdvertisementData {
        local_name: name.starts_with("NFMB-").then_some(name),
        manufacturer_data: None,
        services: Vec::new(),
        service_data: std::collections::HashMap::new(),
        tx_power_level: None,
        is_connectable: true,
    };
    if adv
        .ServiceUuids()?
        .into_iter()
        .any(|uuid| uuid.to_u128() == GAME.as_u128())
    {
        data.services.push(GAME);
    }
    // AD type 0x21 carries a little-endian 128-bit UUID and service data.
    for section in adv.GetSectionsByType(0x21)? {
        let buffer = section.Data()?;
        if buffer.Length()? == 25 {
            let mut bytes = [0; 25];
            DataReader::FromBuffer(&buffer)?.ReadBytes(&mut bytes)?;
            if let Some(payload) = game_payload(&bytes) {
                data.service_data.insert(GAME, payload.to_vec());
            }
        }
    }
    Ok(
        (data.local_name.is_some() || !data.services.is_empty() || !data.service_data.is_empty())
            .then_some(data),
    )
}

fn game_payload(section: &[u8; 25]) -> Option<&[u8]> {
    section.strip_prefix(&GAME.as_u128().to_le_bytes())
}

#[test]
fn raw_service_data_matches_only_the_little_endian_game_uuid() {
    let mut section = [42; 25];
    section[..16].copy_from_slice(&GAME.as_u128().to_le_bytes());
    assert_eq!(game_payload(&section), Some([42; 9].as_slice()));
    section[..16].reverse();
    assert_eq!(game_payload(&section), None);
}

pub(super) fn scan(
    adapter: &Adapter,
) -> windows::core::Result<impl Stream<Item = AdvertisingDevice> + '_> {
    let watcher = Watcher(BluetoothLEAdvertisementWatcher::new()?);
    watcher.0.SetScanningMode(BluetoothLEScanningMode::Active)?;
    watcher.0.SetAllowExtendedAdvertisements(true)?;
    let (tx, rx) = async_channel::bounded(super::MAX_DISCOVERED);
    let stop = tx.clone();
    watcher.0.Stopped(&TypedEventHandler::new(move |_, _| {
        stop.close();
        Ok(())
    }))?;
    watcher.0.Received(&TypedEventHandler::<
        BluetoothLEAdvertisementWatcher,
        BluetoothLEAdvertisementReceivedEventArgs,
    >::new(move |_, event| {
        if let Some(event) = event.as_ref()
            && let Some(data) = packet(event)?
        {
            // Only disposable discovery snapshots can be replaced here.
            let _ = tx.force_send((
                event.BluetoothAddress()?,
                event.BluetoothAddressType()?,
                data,
            ));
        }
        Ok(())
    }))?;
    watcher.0.Start()?;
    Ok(rx
        .then(move |(address, kind, adv_data)| {
            let _keep_alive = &watcher;
            async move {
                let result = super::wire::bounded(async {
                    let native =
                        BluetoothLEDevice::FromBluetoothAddressWithBluetoothAddressTypeAsync(
                            address, kind,
                        )
                        .map_err(io::Error::other)?
                        .await
                        .map_err(io::Error::other)?;
                    let id = native.DeviceId().map_err(io::Error::other)?.to_os_string();
                    adapter
                        .open_device(&device_id(&id)?)
                        .await
                        .map_err(io::Error::other)
                })
                .await;
                match result {
                    Ok(device) => Some(AdvertisingDevice {
                        device,
                        adv_data,
                        rssi: None,
                    }),
                    Err(error) => {
                        tracing::debug!(%error, "Cannot open Bluetooth advertiser");
                        None
                    }
                }
            }
        })
        .filter_map(futures::future::ready))
}

// bluest exposes the Windows OsString identifier through its serde feature.
pub(super) fn device_id(id: &std::ffi::OsStr) -> io::Result<DeviceId> {
    postcard::from_bytes(&postcard::to_allocvec(id).map_err(io::Error::other)?)
        .map_err(io::Error::other)
}

#[test]
fn winrt_identifier_round_trips_through_bluest() {
    let id = "BluetoothLE#sample";
    assert_eq!(device_id(id.as_ref()).unwrap().to_string(), id);
}
