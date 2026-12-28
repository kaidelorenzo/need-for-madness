mod pairing;
use super::{ATTRIBUTES, Request, answer};
use crate::radio::Event;
use crate::radio::beacon::{Beacon, GAME};
use bluer::{
    Adapter, adv,
    gatt::local::{
        Application, ApplicationHandle, Characteristic, CharacteristicRead, CharacteristicWrite,
        CharacteristicWriteMethod, Service,
    },
};
use futures::{FutureExt, channel::oneshot};
use std::{io, time::Duration};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Format {
    Full,
    ServiceData,
    ServiceOnly,
}

impl Format {
    fn packet(self, beacon: &Beacon, title: &str) -> adv::Advertisement {
        let mut packet = adv::Advertisement {
            advertisement_type: adv::Type::Peripheral,
            // Scope LE discovery to the listed game.
            discoverable: beacon.listed.then_some(true),
            ..Default::default()
        };
        if self == Self::ServiceOnly {
            packet.service_uuids.insert(GAME);
        } else {
            packet.service_data.insert(GAME, beacon.encode().to_vec());
            if self == Self::Full {
                packet.local_name = Some(beacon.local_name(title));
            }
        }
        packet
    }

    fn fallback(self, error: &bluer::ErrorKind) -> Option<Self> {
        use bluer::ErrorKind::{Failed, InvalidArguments, InvalidLength, NotSupported};
        match (self, error) {
            (Self::Full, Failed | InvalidArguments | InvalidLength | NotSupported) => {
                Some(Self::ServiceData)
            }
            (Self::ServiceData, Failed | InvalidArguments | InvalidLength | NotSupported) => {
                Some(Self::ServiceOnly)
            }
            _ => None,
        }
    }
}

pub(in crate::radio::gatt) struct Server {
    adapter: Adapter,
    _application: ApplicationHandle,
    advertisement: Option<(adv::AdvertisementHandle, Beacon, String)>,
    watch: super::AdvertisingWatch,
    format: Format,
    requests: async_channel::Receiver<Request>,
}
impl Server {
    pub fn host_pairing(
        &self,
        events: async_channel::Sender<Event>,
    ) -> io::Result<async_channel::Sender<pairing::HostCommand>> {
        pairing::start(self.adapter.clone(), events)
    }

    pub async fn new() -> io::Result<Self> {
        let session = bluer::Session::new().await.map_err(io::Error::other)?;
        let adapter = session.default_adapter().await.map_err(io::Error::other)?;
        let (events, requests) = async_channel::bounded(256);
        let mut characteristics = Vec::new();
        for (uuid, read) in ATTRIBUTES {
            let mut characteristic = Characteristic {
                uuid,
                ..Default::default()
            };
            if read {
                let events = events.clone();
                characteristic.read = Some(CharacteristicRead {
                    read: true,
                    fun: Box::new(move |request| {
                        let events = events.clone();
                        async move {
                            let (reply, response) = oneshot::channel();
                            answer(
                                &events,
                                Request::Read {
                                    characteristic: uuid,
                                    client: request.device_address.to_string(),
                                    offset: usize::from(request.offset),
                                    reply,
                                },
                                response,
                            )
                            .await
                            .map_err(|_| bluer::gatt::local::ReqError::Failed)
                        }
                        .boxed()
                    }),
                    ..Default::default()
                });
            } else {
                let events = events.clone();
                characteristic.write = Some(CharacteristicWrite {
                    write: true,
                    encrypt_write: true,
                    method: CharacteristicWriteMethod::Fun(Box::new(move |value, request| {
                        let events = events.clone();
                        async move {
                            let (reply, response) = oneshot::channel();
                            answer(
                                &events,
                                Request::Write {
                                    characteristic: uuid,
                                    client: request.device_address.to_string(),
                                    offset: usize::from(request.offset),
                                    value,
                                    reply,
                                },
                                response,
                            )
                            .await
                            .map_err(|_| bluer::gatt::local::ReqError::Failed)
                        }
                        .boxed()
                    })),
                    ..Default::default()
                });
            }
            characteristics.push(characteristic);
        }
        let application = adapter
            .serve_gatt_application(Application {
                services: vec![Service {
                    uuid: super::super::GAME,
                    primary: true,
                    characteristics,
                    ..Default::default()
                }],
                ..Default::default()
            })
            .await
            .map_err(io::Error::other)?;
        Ok(Self {
            adapter,
            _application: application,
            advertisement: None,
            watch: super::AdvertisingWatch::default(),
            format: Format::Full,
            requests,
        })
    }
    pub async fn advertise(&mut self, announcement: Option<(Beacon, String)>) -> io::Result<()> {
        self.watch = super::AdvertisingWatch::default();
        self.publish(announcement, false).await
    }
    pub async fn check_advertising(&mut self, idle: bool) -> io::Result<()> {
        let Some((_, beacon, title)) = &self.advertisement else {
            return Ok(());
        };
        if !idle || !beacon.listed {
            return Ok(());
        }
        // BlueZ reports an adapter-wide count. Zero proves the beacon was
        // lost. A positive count alone cannot identify our advertisement.
        let active = crate::radio::wire::bounded_for(Duration::from_millis(500), async {
            self.adapter
                .active_advertising_instances()
                .await
                .map_err(io::Error::other)
        })
        .await
        .unwrap_or_else(|error| {
            tracing::warn!(%error, "Cannot verify BlueZ advertising");
            0
        });
        if self.watch.restart(active > 0, idle)? {
            tracing::warn!("Restarting idle Bluetooth lobby advertisement on BlueZ");
            self.publish(Some((beacon.clone(), title.clone())), true)
                .await?;
        }
        Ok(())
    }
    async fn publish(
        &mut self,
        announcement: Option<(Beacon, String)>,
        force: bool,
    ) -> io::Result<()> {
        let Some((beacon, title)) = announcement else {
            self.advertisement = None;
            return Ok(());
        };
        // The GATT presence value changes independently of the static UUID.
        let previous = self.advertisement.as_ref().map(|(_, b, _)| b.listed);
        if !force && self.format == Format::ServiceOnly && previous == Some(beacon.listed) {
            return Ok(());
        }
        let replacing = self.advertisement.take().is_some();
        let mut format = self.format;
        loop {
            let packet = format.packet(&beacon, &title);
            // BlueR unregisters on a background task. On a single-slot adapter
            // the previous beacon can still occupy the slot during replacement.
            let mut registration = self.adapter.advertise(packet.clone()).await;
            for delay in [25, 75, 150] {
                if !matches!(&registration, Err(e) if e.kind == bluer::ErrorKind::InProgress
                    || (replacing && matches!(e.kind, bluer::ErrorKind::Failed | bluer::ErrorKind::NotPermitted)))
                {
                    break;
                }
                nfm_runtime::sleep(Duration::from_millis(delay)).await;
                registration = self.adapter.advertise(packet.clone()).await;
            }
            match registration {
                Ok(handle) => {
                    self.advertisement = Some((handle, beacon, title));
                    self.format = format;
                    return Ok(());
                }
                Err(error) => {
                    let Some(next) = format.fallback(&error.kind) else {
                        return Err(io::Error::other(format!(
                            "BlueZ {} ({format:?}): {error}",
                            self.adapter.name()
                        )));
                    };
                    tracing::debug!(%error, ?next, "Retrying with a smaller Bluetooth advertisement");
                    format = next;
                }
            }
        }
    }
    pub async fn next(&mut self) -> Option<Request> {
        self.requests.recv().await.ok()
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.requests.close();
        while self.requests.try_recv().is_ok() {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hidden() -> Beacon {
        Beacon {
            id: 1,
            protocol: 0,
            listed: false,
            racing: false,
            players: 1,
            capacity: 8,
            bootstrap: false,
        }
    }

    #[test]
    fn only_listed_games_request_discoverability_in_every_packet_format() {
        for format in [Format::Full, Format::ServiceData, Format::ServiceOnly] {
            let mut beacon = hidden();
            assert_eq!(format.packet(&beacon, "").discoverable, None);
            beacon.listed = true;
            assert_eq!(format.packet(&beacon, "").discoverable, Some(true));
        }
    }

    #[test]
    fn bluez_registration_failure_reduces_the_advertisement_to_the_game_uuid() {
        let beacon = hidden();
        let data = Format::Full.fallback(&bluer::ErrorKind::Failed).unwrap();
        let packet = data.packet(&beacon, "Test game");
        assert_eq!(packet.service_data[&GAME], beacon.encode());
        assert!(packet.local_name.is_none());
        let minimal = data.fallback(&bluer::ErrorKind::InvalidLength).unwrap();
        let packet = minimal.packet(&beacon, "Test game");
        assert!(packet.service_uuids.contains(&GAME));
        assert!(packet.local_name.is_none() && packet.service_data.is_empty());
        assert_eq!(minimal.fallback(&bluer::ErrorKind::Failed), None);
        assert_eq!(
            Format::Full.fallback(&bluer::ErrorKind::NotAuthorized),
            None
        );
    }

    #[test]
    #[ignore = "requires powered Bluetooth and registers temporary unlisted advertisements"]
    fn bluez_registers_compact_packets_during_discovery() {
        nfm_runtime::block_on(async {
            let adapter = bluest::Adapter::default().await.unwrap();
            let _scan = adapter.scan(&[]).await.unwrap();
            let mut server = Server::new().await.unwrap();
            for format in [Format::ServiceData, Format::ServiceOnly] {
                server.format = format;
                server
                    .advertise(Some((hidden(), String::new())))
                    .await
                    .unwrap();
                assert_eq!(server.format, format);
                server.advertise(None).await.unwrap();
                nfm_runtime::sleep(Duration::from_millis(100)).await;
            }
        })
        .unwrap();
    }
}
