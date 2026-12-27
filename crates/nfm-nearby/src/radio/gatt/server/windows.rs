use super::{ATTRIBUTES, Request, answer};
use futures::channel::oneshot;
use std::io;
use windows::{
    Devices::Bluetooth::{
        BluetoothError,
        GenericAttributeProfile::{
            GattCharacteristicProperties, GattLocalCharacteristic,
            GattLocalCharacteristicParameters, GattProtectionLevel, GattReadRequestedEventArgs,
            GattServiceProvider, GattServiceProviderAdvertisementStatus as Status,
            GattServiceProviderAdvertisingParameters, GattWriteRequestedEventArgs,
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
    advertised: bool,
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
            advertised: false,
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
            if read {
                parameters
                    .SetReadProtectionLevel(GattProtectionLevel::Plain)
                    .map_err(io::Error::other)?;
            } else {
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
    pub async fn advertise(
        &mut self,
        announcement: Option<(super::super::super::beacon::Beacon, String)>,
    ) -> io::Result<()> {
        // Advertising the 128-bit service UUID and a second copy in a service
        // data section exceeds a legacy packet. Keep the UUID stable and let
        // browsers read current room details from public PRESENCE.
        if announcement.is_none() {
            if self.advertised {
                self.provider.StopAdvertising().map_err(io::Error::other)?;
                self.advertised = false;
            }
            return Ok(());
        }
        if self.advertised
            && started(
                self.provider
                    .AdvertisementStatus()
                    .map_err(io::Error::other)?,
            )?
        {
            return Ok(());
        }
        let parameters =
            GattServiceProviderAdvertisingParameters::new().map_err(io::Error::other)?;
        parameters
            .SetIsConnectable(true)
            .map_err(io::Error::other)?;
        parameters
            .SetIsDiscoverable(true)
            .map_err(io::Error::other)?;
        self.provider
            .StartAdvertisingWithParameters(&parameters)
            .map_err(io::Error::other)?;
        self.advertised = true;
        super::super::wire::bounded_for(std::time::Duration::from_secs(3), async {
            while !started(
                self.provider
                    .AdvertisementStatus()
                    .map_err(io::Error::other)?,
            )? {
                nfm_runtime::sleep(std::time::Duration::from_millis(50)).await;
            }
            Ok(())
        })
        .await
    }
    pub async fn next(&mut self) -> Option<Request> {
        self.requests.recv().await.ok()
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        if self.advertised {
            let _ = self.provider.StopAdvertising();
        }
        self.requests.close();
        while self.requests.try_recv().is_ok() {}
    }
}

fn started(status: Status) -> io::Result<bool> {
    match status {
        Status::Started | Status::StartedWithoutAllAdvertisementData => Ok(true),
        Status::Created | Status::Stopped => Ok(false),
        _ => Err(io::Error::other(
            "Windows stopped Bluetooth advertising. Check peripheral support and close other Bluetooth hosts.",
        )),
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
                let client = if uuid == super::super::PRESENCE {
                    String::new()
                } else {
                    args.Session()
                        .and_then(|s| s.DeviceId())
                        .and_then(|d| d.Id())
                        .map_err(io::Error::other)?
                        .to_string()
                };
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

#[test]
fn advertising_must_start_before_windows_reports_success() {
    for pending in [Status::Created, Status::Stopped] {
        assert!(!started(pending).unwrap());
    }
    assert!(started(Status::Started).unwrap());
    assert!(started(Status::StartedWithoutAllAdvertisementData).unwrap());
    assert!(started(Status::Aborted).is_err());
}
