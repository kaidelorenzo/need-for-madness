use super::{ATTRIBUTES, Request};
use corebluetooth::{
    AdvertisementData, AttError, AttributePermissions, BluetoothUuid, CharacteristicProperties,
    MutableCharacteristic, MutableService, PeripheralManager, PeripheralManagerState,
    async_api::{PeripheralManagerEvent, PeripheralManagerEventStream},
};
use futures::{
    FutureExt, StreamExt, channel::oneshot, future::LocalBoxFuture, stream::FuturesUnordered,
};
use std::{io, rc::Rc};
pub(in crate::radio::gatt) struct Server {
    manager: Rc<PeripheralManager>,
    events: PeripheralManagerEventStream,
    replies: FuturesUnordered<LocalBoxFuture<'static, ()>>,
}
impl Server {
    pub async fn new() -> io::Result<Self> {
        let manager = Rc::new(PeripheralManager::new().map_err(io::Error::other)?);
        let events = PeripheralManagerEventStream::subscribe(&manager, 256);
        super::super::super::wire::bounded(async {
            loop {
                match manager.state() {
                    PeripheralManagerState::PoweredOn => return Ok(()),
                    PeripheralManagerState::Unknown | PeripheralManagerState::Resetting => {
                        let _ = events.next().await;
                    }
                    state => {
                        return Err(io::Error::other(format!(
                            "Bluetooth unavailable: {state:?}"
                        )));
                    }
                }
            }
        })
        .await?;
        let mut service = MutableService::new(
            &BluetoothUuid::from_string(&super::super::GAME.to_string())
                .map_err(io::Error::other)?,
            true,
        )
        .map_err(io::Error::other)?;
        let characteristics = ATTRIBUTES
            .into_iter()
            .map(|(uuid, read)| {
                MutableCharacteristic::new(
                    &BluetoothUuid::from_string(&uuid.to_string()).map_err(io::Error::other)?,
                    if read {
                        CharacteristicProperties::READ
                    } else {
                        CharacteristicProperties::WRITE
                    },
                    None,
                    if read {
                        AttributePermissions::READABLE
                    } else {
                        AttributePermissions::WRITE_ENCRYPTION_REQUIRED
                    },
                )
                .map_err(io::Error::other)
            })
            .collect::<io::Result<Vec<_>>>()?;
        service
            .set_characteristics(&characteristics.iter().collect::<Vec<_>>())
            .map_err(io::Error::other)?;
        manager.add_service(&service).map_err(io::Error::other)?;
        super::super::super::wire::bounded(async {
            loop {
                if let Some(PeripheralManagerEvent::DidAddService { error, .. }) =
                    events.next().await
                {
                    return error.map_or(Ok(()), |e| {
                        Err(io::Error::other(format!(
                            "Cannot publish Bluetooth service: {e:?}"
                        )))
                    });
                }
            }
        })
        .await?;
        Ok(Self {
            manager,
            events,
            replies: FuturesUnordered::new(),
        })
    }
    #[allow(
        clippy::unused_async,
        clippy::unused_async_trait_impl,
        reason = "All native servers expose the same async operation; BlueZ requires awaiting it"
    )]
    pub async fn advertise(
        &mut self,
        announcement: Option<(super::super::super::beacon::Beacon, String)>,
    ) -> io::Result<()> {
        self.manager.stop_advertising();
        if let Some((beacon, title)) = announcement {
            self.manager
                .start_advertising(
                    &AdvertisementData::new()
                        .with_local_name(beacon.local_name(&title))
                        .with_service_uuid(
                            BluetoothUuid::from_string(&super::super::GAME.to_string())
                                .map_err(io::Error::other)?,
                        ),
                )
                .map_err(io::Error::other)?;
        }
        Ok(())
    }
    pub async fn next(&mut self) -> Option<Request> {
        loop {
            let done = async {
                if self.replies.is_empty() {
                    futures::future::pending::<()>().await;
                } else {
                    self.replies.next().await;
                }
            }
            .fuse();
            futures::pin_mut!(done);
            let event = futures::select! { () = done => continue, event = self.events.next().fuse() => event? };
            let mut request = match event {
                PeripheralManagerEvent::DidReceiveReadRequest { request } => request,
                PeripheralManagerEvent::DidReceiveWriteRequests { requests } => {
                    // Only acknowledged writes are exposed; one ATT value per request.
                    if requests.len() != 1 {
                        if let Some(first) = requests.first() {
                            let _ = self
                                .manager
                                .respond_to_request(first, AttError::RequestNotSupported);
                        }
                        continue;
                    }
                    for request in requests {
                        let (reply, response) = oneshot::channel();
                        let message = self.writing(request, reply, response);
                        if let Some(message) = message {
                            return Some(message);
                        }
                    }
                    continue;
                }
                PeripheralManagerEvent::DidStartAdvertising { error: Some(error) } => {
                    tracing::warn!(?error, "Bluetooth advertisement failed");
                    return None;
                }
                _ => continue,
            };
            let characteristic = uuid::Uuid::parse_str(&request.characteristic().uuid()).ok()?;
            let client = request.central().identifier();
            let offset = request.offset();
            let (reply, response) = oneshot::channel::<io::Result<Vec<u8>>>();
            let manager = self.manager.clone();
            self.replies.push(
                async move {
                    match response.await {
                        Ok(Ok(value)) => {
                            request.set_value(Some(&value));
                            let _ = manager.respond_to_request(&request, AttError::Success);
                        }
                        _ => {
                            let _ = manager.respond_to_request(&request, AttError::UnlikelyError);
                        }
                    }
                }
                .boxed_local(),
            );
            return Some(Request::Read {
                characteristic,
                client,
                offset,
                reply,
            });
        }
    }
    fn writing(
        &mut self,
        request: corebluetooth::AttRequest,
        reply: oneshot::Sender<io::Result<()>>,
        response: oneshot::Receiver<io::Result<()>>,
    ) -> Option<Request> {
        let characteristic = uuid::Uuid::parse_str(&request.characteristic().uuid()).ok()?;
        let client = request.central().identifier();
        let offset = request.offset();
        let value = request.value().ok().flatten().unwrap_or_default();
        let manager = self.manager.clone();
        self.replies.push(
            async move {
                let result = if matches!(response.await, Ok(Ok(()))) {
                    AttError::Success
                } else {
                    AttError::UnlikelyError
                };
                let _ = manager.respond_to_request(&request, result);
            }
            .boxed_local(),
        );
        Some(Request::Write {
            characteristic,
            client,
            offset,
            value,
            reply,
        })
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.manager.stop_advertising();
        self.manager.remove_all_services();
    }
}
