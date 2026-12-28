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

#[derive(Default)]
pub(super) struct Watch {
    last: Option<Status>,
    retried: bool,
}

impl Watch {
    fn observe(&mut self, status: Status, idle: bool) -> bool {
        let previous = self.last.replace(status);
        if previous != Some(status) {
            if status == Status::StartedWithoutAllAdvertisementData {
                tracing::warn!(
                    "Windows omitted Bluetooth advertisement data. The lobby may be invisible"
                );
            } else if active(status) {
                tracing::info!("Windows Bluetooth lobby advertising started");
            } else {
                tracing::warn!(
                    status = status.0,
                    "Windows Bluetooth lobby advertising stopped"
                );
            }
        }
        // Give transient status changes a tick to settle. Never stall an
        // existing stream or repeat a failed restart every second.
        if idle && !self.retried && !active(status) && previous.is_some_and(|s| !active(s)) {
            self.retried = true;
            return true;
        }
        false
    }

    pub(super) async fn check(
        &mut self,
        provider: &Provider,
        current: &mut Option<Mode>,
        idle: bool,
    ) -> io::Result<()> {
        let status = match provider.AdvertisementStatus() {
            Ok(status) => status,
            Err(error) if !idle => {
                if self.last.take().is_some() {
                    tracing::warn!(%error, "Cannot check advertising during an active Bluetooth session");
                }
                return Ok(());
            }
            Err(error) => return Err(io::Error::other(error)),
        };
        if self.observe(status, idle) {
            tracing::info!("Restarting stopped Windows Bluetooth advertisement");
            update(provider, current, Some(true)).await?;
        }
        Ok(())
    }
}

#[test]
fn only_restart_a_persistently_stopped_idle_lobby_once() {
    let mut watch = Watch::default();
    assert!(!watch.observe(Status::Aborted, true));
    assert!(!watch.observe(Status::Started, true));
    assert!(!watch.observe(Status::StartedWithoutAllAdvertisementData, true));
    assert!(!watch.observe(Status::Stopped, true));
    assert!(!watch.observe(Status::Stopped, false));
    assert!(watch.observe(Status::Stopped, true));
    assert!(!watch.observe(Status::Stopped, true));
}

pub(super) async fn update(
    provider: &Provider,
    current: &mut Option<Mode>,
    listed: Option<bool>,
) -> io::Result<()> {
    if let Some(mode) = *current {
        // Room changes update public PRESENCE without replacing the UUID.
        let running = mode == Mode::ServiceOnly
            || active(provider.AdvertisementStatus().map_err(io::Error::other)?);
        if mode.covers(listed) && running {
            return Ok(());
        }
        if running {
            provider.StopAdvertising().map_err(io::Error::other)?;
        }
        *current = None;
    }
    let Some(listed) = listed else { return Ok(()) };
    let result = match peripheral_support().await {
        Some(false) => Err(failure(Error::NotSupported)),
        _ => start_discovery(provider).await,
    };
    match result {
        Ok(()) => *current = Some(Mode::Discoverable),
        Err(error) if !listed => {
            // Keep the reverse GATT path available on a connection we initiate.
            // Linux and Windows hosts can identify the writer of OPEN.
            tracing::warn!(%error, "Trying the Bluetooth service without a discovery beacon");
            // The parameterless overload publishes the service without a
            // radio beacon. Windows need not emit an advertising status.
            provider.StartAdvertising().map_err(io::Error::other)?;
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

fn terminal(status: Status, error: Error) -> bool {
    // Windows can report Aborted/Success synchronously during startup,
    // followed by Started. Stopping on that first event cancels publication.
    active(status) || (status == Status::Aborted && error != Error::Success)
}

async fn start_discovery(provider: &Provider) -> io::Result<()> {
    let parameters = Parameters::new().map_err(io::Error::other)?;
    parameters
        .SetIsConnectable(true)
        .map_err(io::Error::other)?;
    parameters
        .SetIsDiscoverable(true)
        .map_err(io::Error::other)?;
    // AdvertisementStatus alone loses the reason Windows aborted the request.
    let (tx, rx) = async_channel::bounded(1);
    let token = provider
        .AdvertisementStatusChanged(&TypedEventHandler::<Provider, Changed>::new(
            move |_, args| {
                if let Some(args) = args.as_ref() {
                    let status = args.Status()?;
                    let error = args.Error().unwrap_or(Error::OtherError);
                    if terminal(status, error) {
                        let _ = tx.force_send((status, error));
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

#[test]
fn startup_waits_for_a_definitive_status() {
    assert!(!terminal(Status::Aborted, Error::Success));
    assert!(!terminal(Status::Stopped, Error::Success));
    assert!(terminal(Status::Started, Error::Success));
    assert!(terminal(
        Status::StartedWithoutAllAdvertisementData,
        Error::Success
    ));
    assert!(terminal(Status::Aborted, Error::ResourceInUse));
}

#[test]
#[ignore = "requires a powered Windows adapter and temporarily advertises an unlisted game service"]
fn windows_publication_probe() {
    nfm_runtime::block_on(async {
        let mut server = super::Server::new().await.unwrap();
        let adapter = bluest::Adapter::default().await.unwrap();
        let _scan = super::super::super::windows_scan::scan(&adapter).unwrap();
        update(&server.provider, &mut server.publication, Some(false))
            .await
            .unwrap();
        assert_eq!(server.publication, Some(Mode::Discoverable));
        // Exercise the browser-to-host transition without serving a room.
        update(&server.provider, &mut server.publication, Some(true))
            .await
            .unwrap();
        nfm_runtime::sleep(Duration::from_secs(1)).await;
        assert_eq!(
            server.provider.AdvertisementStatus().unwrap(),
            Status::Started
        );
        update(&server.provider, &mut server.publication, None)
            .await
            .unwrap();
    })
    .unwrap();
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
