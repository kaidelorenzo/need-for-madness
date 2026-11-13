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
        adapter.set_powered(true).await.map_err(io::Error::other)?;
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
        self.advertisement = None;
        if let Some((beacon, title)) = announcement {
            self.advertisement = Some(
                self.adapter
                    .advertise(adv::Advertisement {
                        advertisement_type: adv::Type::Peripheral,
                        service_uuids: [super::super::GAME].into_iter().collect(),
                        local_name: Some(beacon.local_name(&title)),
                        ..Default::default()
                    })
                    .await
                    .map_err(io::Error::other)?,
            );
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
