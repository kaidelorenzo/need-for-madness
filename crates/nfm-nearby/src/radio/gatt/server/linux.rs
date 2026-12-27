use super::{ATTRIBUTES, Request, answer};
use bluer::{
    Adapter, adv,
    gatt::local::{
        Application, ApplicationHandle, Characteristic, CharacteristicRead, CharacteristicWrite,
        CharacteristicWriteMethod, Service,
    },
};
use futures::{FutureExt, channel::oneshot};
use std::io;
pub(in crate::radio::gatt) struct Server {
    adapter: Adapter,
    _application: ApplicationHandle,
    advertisement: Option<adv::AdvertisementHandle>,
    requests: async_channel::Receiver<Request>,
}
impl Server {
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
            requests,
        })
    }
    pub async fn advertise(
        &mut self,
        announcement: Option<(super::super::super::beacon::Beacon, String)>,
    ) -> io::Result<()> {
        let replacing = self.advertisement.take().is_some();
        if let Some((beacon, title)) = announcement {
            let packet = adv::Advertisement {
                advertisement_type: adv::Type::Peripheral,
                // 3 bytes of flags + 2 field bytes + 16 UUID + 9 beacon = 30.
                // The name is optional metadata in the scan response.
                service_data: [(super::super::GAME, beacon.encode().to_vec())].into(),
                local_name: Some(beacon.local_name(&title)),
                ..Default::default()
            };
            // BlueR unregisters on a background task. On a single-slot adapter
            // the previous beacon can still occupy the slot during replacement.
            let mut registration = self.adapter.advertise(packet.clone()).await;
            for delay in [25, 75, 150] {
                if !replacing
                    || !matches!(&registration, Err(e) if matches!(e.kind, bluer::ErrorKind::NotPermitted | bluer::ErrorKind::InProgress))
                {
                    break;
                }
                nfm_runtime::sleep(std::time::Duration::from_millis(delay)).await;
                registration = self.adapter.advertise(packet.clone()).await;
            }
            self.advertisement = Some(registration.map_err(io::Error::other)?);
        }
        Ok(())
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
