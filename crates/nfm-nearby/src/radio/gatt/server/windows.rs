use super::{ATTRIBUTES, Request, answer};
use futures::channel::oneshot;
use std::io;
use windows::{
    Devices::Bluetooth::{
        BluetoothError,
        GenericAttributeProfile::{
            GattCharacteristicProperties, GattLocalCharacteristic,
            GattLocalCharacteristicParameters, GattProtectionLevel, GattReadRequestedEventArgs,
            GattServiceProvider, GattServiceProviderAdvertisingParameters,
            GattWriteRequestedEventArgs,
        },
    },
    Foundation::{Deferral, TypedEventHandler},
    Storage::Streams::{DataReader, DataWriter},
};

struct Complete(Deferral);
impl Drop for Complete {
    fn drop(&mut self) {
        let _ = self.0.Complete();
    }
}
struct Attribute {
    value: GattLocalCharacteristic,
    read: Option<i64>,
    write: Option<i64>,
}
impl Drop for Attribute {
    fn drop(&mut self) {
        if let Some(token) = self.read {
            let _ = self.value.RemoveReadRequested(token);
        }
        if let Some(token) = self.write {
            let _ = self.value.RemoveWriteRequested(token);
        }
    }
}
pub(in crate::radio::gatt) struct Server {
    provider: GattServiceProvider,
    attributes: Vec<Attribute>,
    requests: async_channel::Receiver<Request>,
}
impl Server {
    pub async fn new() -> io::Result<Self> {
        let result = GattServiceProvider::CreateAsync(windows::core::GUID::from_u128(
            super::super::GAME.as_u128(),
        ))
        .map_err(io::Error::other)?
        .await
        .map_err(io::Error::other)?;
        if result.Error().map_err(io::Error::other)? != BluetoothError::Success {
            return Err(io::Error::other("Bluetooth peripheral mode is unavailable"));
        }
        let provider = result.ServiceProvider().map_err(io::Error::other)?;
        let (events, requests) = async_channel::bounded(256);
        let mut server = Self {
            provider,
            attributes: Vec::new(),
            requests,
        };
        for (uuid, read) in ATTRIBUTES {
            let parameters = GattLocalCharacteristicParameters::new().map_err(io::Error::other)?;
            parameters
                .SetCharacteristicProperties(if read {
                    GattCharacteristicProperties::Read
                } else {
                    GattCharacteristicProperties::Write
                })
                .map_err(io::Error::other)?;
            if !read {
                parameters
                    .SetWriteProtectionLevel(GattProtectionLevel::EncryptionRequired)
                    .map_err(io::Error::other)?;
            }
            let result = server
                .provider
                .Service()
                .map_err(io::Error::other)?
                .CreateCharacteristicAsync(
                    windows::core::GUID::from_u128(uuid.as_u128()),
                    &parameters,
                )
                .map_err(io::Error::other)?
                .await
                .map_err(io::Error::other)?;
            if result.Error().map_err(io::Error::other)? != BluetoothError::Success {
                return Err(io::Error::other("Cannot publish Bluetooth attribute"));
            }
            let mut attribute = Attribute {
                value: result.Characteristic().map_err(io::Error::other)?,
                read: None,
                write: None,
            };
            if read {
                attribute.read = Some(
                    attribute
                        .value
                        .ReadRequested(&read_handler(events.clone(), uuid))
                        .map_err(io::Error::other)?,
                );
            } else {
                attribute.write = Some(
                    attribute
                        .value
                        .WriteRequested(&write_handler(events.clone(), uuid))
                        .map_err(io::Error::other)?,
                );
            }
            server.attributes.push(attribute);
        }
        Ok(server)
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
        self.provider.StopAdvertising().map_err(io::Error::other)?;
        if let Some((beacon, _)) = announcement {
            let parameters =
                GattServiceProviderAdvertisingParameters::new().map_err(io::Error::other)?;
            parameters
                .SetIsConnectable(true)
                .map_err(io::Error::other)?;
            parameters
                .SetIsDiscoverable(true)
                .map_err(io::Error::other)?;
            let writer = DataWriter::new().map_err(io::Error::other)?;
            writer
                .WriteBytes(&beacon.encode())
                .map_err(io::Error::other)?;
            parameters
                .SetServiceData(&writer.DetachBuffer().map_err(io::Error::other)?)
                .map_err(io::Error::other)?;
            self.provider
                .StartAdvertisingWithParameters(&parameters)
                .map_err(io::Error::other)?;
        }
        Ok(())
    }
    pub async fn next(&mut self) -> Option<Request> {
        self.requests.recv().await.ok()
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.provider.StopAdvertising();
        self.requests.close();
        while self.requests.try_recv().is_ok() {}
    }
}

fn read_handler(
    events: async_channel::Sender<Request>,
    uuid: uuid::Uuid,
) -> TypedEventHandler<GattLocalCharacteristic, GattReadRequestedEventArgs> {
    TypedEventHandler::<GattLocalCharacteristic, GattReadRequestedEventArgs>::new(move |_, args| {
        let Some(args) = args.as_ref() else {
            return Ok(());
        };
        let complete = Complete(args.GetDeferral()?);
        let args = args.clone();
        let events = events.clone();
        let _ = nfm_runtime::spawn(async move {
            let _complete = complete;
            let _ = super::super::super::wire::bounded(async {
                let request = args
                    .GetRequestAsync()
                    .map_err(io::Error::other)?
                    .await
                    .map_err(io::Error::other)?;
                let client = args
                    .Session()
                    .and_then(|s| s.DeviceId())
                    .and_then(|d| d.Id())
                    .map_err(io::Error::other)?
                    .to_string();
                let offset = usize::try_from(request.Offset().map_err(io::Error::other)?)
                    .map_err(io::Error::other)?;
                let (reply, response) = oneshot::channel();
                match answer(
                    &events,
                    Request::Read {
                        characteristic: uuid,
                        client,
                        offset,
                        reply,
                    },
                    response,
                )
                .await
                {
                    Ok(value) => {
                        let writer = DataWriter::new().map_err(io::Error::other)?;
                        writer.WriteBytes(&value).map_err(io::Error::other)?;
                        request
                            .RespondWithValue(&writer.DetachBuffer().map_err(io::Error::other)?)
                            .map_err(io::Error::other)?;
                    }
                    Err(_) => {
                        request
                            .RespondWithProtocolError(0x0e)
                            .map_err(io::Error::other)?;
                    }
                }
                Ok(())
            })
            .await;
        })
        .map(nfm_runtime::Task::forget);
        Ok(())
    })
}

fn write_handler(
    events: async_channel::Sender<Request>,
    uuid: uuid::Uuid,
) -> TypedEventHandler<GattLocalCharacteristic, GattWriteRequestedEventArgs> {
    TypedEventHandler::<GattLocalCharacteristic, GattWriteRequestedEventArgs>::new(
        move |_, args| {
            let Some(args) = args.as_ref() else {
                return Ok(());
            };
            let complete = Complete(args.GetDeferral()?);
            let args = args.clone();
            let events = events.clone();
            let _ = nfm_runtime::spawn(async move {
                let _complete = complete;
                let _ = super::super::super::wire::bounded(async {
                    let request = args
                        .GetRequestAsync()
                        .map_err(io::Error::other)?
                        .await
                        .map_err(io::Error::other)?;
                    let client = args
                        .Session()
                        .and_then(|s| s.DeviceId())
                        .and_then(|d| d.Id())
                        .map_err(io::Error::other)?
                        .to_string();
                    let offset = usize::try_from(request.Offset().map_err(io::Error::other)?)
                        .map_err(io::Error::other)?;
                    let value = {
                        let buffer = request.Value().map_err(io::Error::other)?;
                        if buffer.Length().map_err(io::Error::other)? > 512 {
                            request
                                .RespondWithProtocolError(0x0d)
                                .map_err(io::Error::other)?;
                            return Ok(());
                        }
                        let reader = DataReader::FromBuffer(&buffer).map_err(io::Error::other)?;
                        let mut value =
                            vec![0; buffer.Length().map_err(io::Error::other)? as usize];
                        reader.ReadBytes(&mut value).map_err(io::Error::other)?;
                        value
                    };
                    let (reply, response) = oneshot::channel();
                    if answer(
                        &events,
                        Request::Write {
                            characteristic: uuid,
                            client,
                            offset,
                            value,
                            reply,
                        },
                        response,
                    )
                    .await
                    .is_ok()
                    {
                        request.Respond().map_err(io::Error::other)?;
                    } else {
                        request
                            .RespondWithProtocolError(0x0e)
                            .map_err(io::Error::other)?;
                    }
                    Ok(())
                })
                .await;
            })
            .map(nfm_runtime::Task::forget);
            Ok(())
        },
    )
}
