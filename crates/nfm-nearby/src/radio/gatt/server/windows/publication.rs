//! Windows publishes a GATT server and optionally advertises its UUID over the air.
use crate::radio::wire;
use std::{io, time::Duration};
use windows::{
    Devices::Bluetooth::{
        BluetoothAdapter, BluetoothError as Error,
        GenericAttributeProfile::{
            GattServiceProvider as Provider, GattServiceProviderAdvertisementStatus as Status,
            GattServiceProviderAdvertisementStatusChangedEventArgs as Changed,
            GattServiceProviderAdvertisingParameters as Parameters,
        },
    },
    Foundation::TypedEventHandler,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Mode {
    Discoverable,
    ServiceOnly,
}

impl Mode {
    fn covers(self, listed: Option<bool>) -> bool {
        listed.is_some_and(|public| !public || self == Self::Discoverable)
    }
}

pub(super) async fn update(
    provider: &Provider,
    current: &mut Option<Mode>,
    listed: Option<bool>,
) -> io::Result<()> {
    if let Some(mode) = *current {
        // Room changes update public PRESENCE without replacing the UUID.
        let status = provider.AdvertisementStatus().map_err(io::Error::other)?;
        if mode.covers(listed) && active(status) {
            return Ok(());
        }
        if active(status) {
            provider.StopAdvertising().map_err(io::Error::other)?;
        }
        *current = None;
    }
    let Some(listed) = listed else { return Ok(()) };
    let result = match peripheral_support().await {
        Some(false) => Err(failure(Error::NotSupported)),
        _ => start(provider, Mode::Discoverable).await,
    };
    match result {
        Ok(()) => *current = Some(Mode::Discoverable),
        Err(error) if !listed => {
            // Keep the reverse GATT path available on a connection we initiate.
            // Linux and Windows hosts can identify the writer of OPEN.
            tracing::warn!(%error, "Trying the Bluetooth service without a discovery beacon");
            start(provider, Mode::ServiceOnly).await?;
            *current = Some(Mode::ServiceOnly);
        }
        Err(error) => return Err(error),
    }
    Ok(())
}

async fn peripheral_support() -> Option<bool> {
    BluetoothAdapter::GetDefaultAsync()
        .ok()?
        .await
        .ok()?
        .IsPeripheralRoleSupported()
        .ok()
}

fn active(status: Status) -> bool {
    matches!(
        status,
        Status::Started | Status::StartedWithoutAllAdvertisementData
    )
}

async fn start(provider: &Provider, mode: Mode) -> io::Result<()> {
    let parameters = Parameters::new().map_err(io::Error::other)?;
    parameters
        .SetIsConnectable(mode == Mode::Discoverable)
        .map_err(io::Error::other)?;
    parameters
        .SetIsDiscoverable(mode == Mode::Discoverable)
        .map_err(io::Error::other)?;
    // AdvertisementStatus alone loses the reason Windows aborted the request.
    let (tx, rx) = async_channel::bounded(1);
    let token = provider
        .AdvertisementStatusChanged(&TypedEventHandler::<Provider, Changed>::new(
            move |_, args| {
                if let Some(args) = args.as_ref() {
                    let status = args.Status()?;
                    if active(status) || status == Status::Aborted {
                        let _ = tx.force_send((status, args.Error().unwrap_or(Error::OtherError)));
                    }
                }
                Ok(())
            },
        ))
        .map_err(io::Error::other)?;
    let result = async {
        provider
            .StartAdvertisingWithParameters(&parameters)
            .map_err(io::Error::other)?;
        if active(provider.AdvertisementStatus().map_err(io::Error::other)?) {
            return Ok(());
        }
        let (status, error) = rx.recv().await.map_err(io::Error::other)?;
        if active(status) {
            Ok(())
        } else {
            Err(failure(error))
        }
    };
    let result = wire::bounded_for(Duration::from_secs(3), result).await;
    let _ = provider.RemoveAdvertisementStatusChanged(token);
    if result.is_err() {
        let _ = provider.StopAdvertising();
    }
    result
}

pub(super) fn failure(error: Error) -> io::Error {
    use io::ErrorKind;
    let (kind, message) = match error {
        Error::NotSupported | Error::TransportNotSupported => (
            ErrorKind::Unsupported,
            "Windows reports no Bluetooth LE peripheral support. Try another adapter or host on another device.",
        ),
        Error::ResourceInUse => (
            ErrorKind::ResourceBusy,
            "Windows Bluetooth advertising is busy. Close other Bluetooth hosts and retry.",
        ),
        Error::DisabledByPolicy => (
            ErrorKind::PermissionDenied,
            "Windows policy blocks Bluetooth advertising.",
        ),
        Error::ConsentRequired => (
            ErrorKind::PermissionDenied,
            "Allow Bluetooth access for the game in Windows settings.",
        ),
        Error::DisabledByUser | Error::RadioNotAvailable => (
            ErrorKind::NotConnected,
            "Turn on Bluetooth in Windows and check the adapter.",
        ),
        _ => (
            ErrorKind::Other,
            "Windows could not start Bluetooth advertising. Try restarting Bluetooth.",
        ),
    };
    io::Error::new(kind, format!("{message} (BluetoothError {})", error.0))
}

#[test]
fn service_only_browsers_must_upgrade_before_hosting() {
    assert!(Mode::ServiceOnly.covers(Some(false)));
    assert!(!Mode::ServiceOnly.covers(Some(true)));
    assert!(Mode::Discoverable.covers(Some(true)));
    assert!(!Mode::Discoverable.covers(None));
    assert!(!Mode::ServiceOnly.covers(None));
}

#[test]
fn only_started_advertisements_are_active() {
    for status in [Status::Created, Status::Stopped, Status::Aborted] {
        assert!(!active(status));
    }
    assert!(active(Status::Started));
    assert!(active(Status::StartedWithoutAllAdvertisementData));
}

#[test]
fn windows_reports_distinct_publication_failures() {
    for (error, kind) in [
        (Error::NotSupported, io::ErrorKind::Unsupported),
        (Error::ResourceInUse, io::ErrorKind::ResourceBusy),
        (Error::ConsentRequired, io::ErrorKind::PermissionDenied),
        (Error::DisabledByPolicy, io::ErrorKind::PermissionDenied),
    ] {
        assert_eq!(failure(error).kind(), kind);
    }
}
