use super::{PairingOptions, PairingPrompt, PairingRequest};
use futures::FutureExt;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::{future::IntoFuture, io};
use windows::{
    Devices::Bluetooth::BluetoothLEDevice,
    Devices::Enumeration::{
        DeviceInformationCustomPairing, DeviceInformationPairing, DevicePairingKinds as Kind,
        DevicePairingProtectionLevel, DevicePairingRequestedEventArgs, DevicePairingResult,
        DevicePairingResultStatus as Status, DeviceUnpairingResultStatus as Removed,
    },
    Foundation::{Deferral, TypedEventHandler},
    core::HSTRING,
};
use windows_future::IAsyncOperation;
mod classic;

struct Request(DevicePairingRequestedEventArgs, Deferral);
impl Drop for Request {
    fn drop(&mut self) {
        let _ = self.1.Complete();
    }
}

struct Registration {
    custom: DeviceInformationCustomPairing,
    token: i64,
    operation: Option<IAsyncOperation<DevicePairingResult>>,
}
impl Drop for Registration {
    fn drop(&mut self) {
        let _ = self.custom.RemovePairingRequested(self.token);
        if let Some(op) = &self.operation {
            let _ = op.Cancel();
        }
    }
}

// Keep the bond alive for the lifetime of the actual byte stream, including
// lobby handoff. Never remove a bond Windows reported as already paired.
pub(in crate::radio::gatt) struct TemporaryBond {
    le: DeviceInformationPairing,
    classic: Option<DeviceInformationPairing>,
}

impl TemporaryBond {
    async fn new(
        pairing: DeviceInformationPairing,
        info: &windows::Devices::Enumeration::DeviceInformation,
        before: Option<&classic::Snapshot>,
    ) -> Self {
        let mut bond = Self {
            le: pairing,
            classic: None,
        };
        if let Some(before) = before {
            bond.classic = super::best_effort(before.companion(info)).await.flatten();
        }
        tracing::info!(
            classic = bond.classic.is_some(),
            "Tracking temporary Windows Bluetooth pairing"
        );
        bond
    }
}

impl Drop for TemporaryBond {
    fn drop(&mut self) {
        let le = self.le.clone();
        let classic = self.classic.take();
        let pending = crate::radio::shutdown::Pending::new();
        match nfm_runtime::spawn(async move {
            let _pending = pending;
            unpair(&le, "LE").await;
            if let Some(classic) = classic {
                unpair(&classic, "Classic").await;
            }
        }) {
            Ok(task) => task.forget(),
            Err(error) => tracing::warn!(%error, "Could not observe Bluetooth pairing cleanup"),
        }
    }
}

async fn unpair(pairing: &DeviceInformationPairing, transport: &'static str) {
    let result = async { pairing.UnpairAsync()?.await?.Status() }.await;
    match result {
        Ok(Removed::Unpaired | Removed::AlreadyUnpaired) => {
            tracing::info!(transport, "Windows cleared the temporary Bluetooth pairing");
        }
        Ok(status) => tracing::warn!(transport, ?status, "Bluetooth pairing cleanup failed"),
        Err(error) => tracing::warn!(transport, %error, "Bluetooth pairing cleanup failed"),
    }
}

pub(in crate::radio::gatt) struct HostPairings {
    le: std::collections::BTreeSet<String>,
    classic: Option<classic::Snapshot>,
}

impl HostPairings {
    pub(super) async fn snapshot() -> io::Result<Self> {
        use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationKind};
        let selector =
            BluetoothLEDevice::GetDeviceSelectorFromPairingState(true).map_err(io::Error::other)?;
        let devices = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
            &selector,
            None,
            DeviceInformationKind::AssociationEndpoint,
        )
        .map_err(io::Error::other)?
        .await
        .map_err(io::Error::other)?;
        let mut paired = std::collections::BTreeSet::new();
        for index in 0..devices.Size().map_err(io::Error::other)? {
            let id = devices
                .GetAt(index)
                .and_then(|info| info.Id())
                .map_err(io::Error::other)?;
            paired.insert(id.to_string().to_ascii_lowercase());
        }
        Ok(Self {
            le: paired,
            classic: super::best_effort(classic::Snapshot::capture()).await,
        })
    }

    pub(super) async fn guest(&self, device: &bluest::Device) -> io::Result<Option<TemporaryBond>> {
        let info = endpoint(device).await?;
        let id = info
            .Id()
            .map_err(io::Error::other)?
            .to_string()
            .to_ascii_lowercase();
        let pairing = info.Pairing().map_err(io::Error::other)?;
        if !super::newly_paired(
            &self.le,
            &[id, device.id().to_string().to_ascii_lowercase()],
            pairing.IsPaired().map_err(io::Error::other)?,
        ) {
            return Ok(None);
        }
        Ok(Some(
            TemporaryBond::new(pairing, &info, self.classic.as_ref()).await,
        ))
    }
}

async fn endpoint(
    device: &bluest::Device,
) -> io::Result<windows::Devices::Enumeration::DeviceInformation> {
    let native = BluetoothLEDevice::FromIdAsync(&HSTRING::from(device.id().to_string()))
        .map_err(io::Error::other)?
        .await
        .map_err(io::Error::other)?;
    native.DeviceInformation().map_err(io::Error::other)
}

fn temporary(status: Status, keep: bool) -> io::Result<bool> {
    match status {
        Status::Paired => Ok(!keep),
        Status::AlreadyPaired => Ok(false),
        Status::PairingCanceled | Status::RejectedByHandler => Err(io::Error::other(
            "Pairing declined. Choose Join to try again.",
        )),
        Status::ConnectionRejected | Status::NotReadyToPair | Status::AuthenticationNotAllowed => {
            tracing::warn!(?status, "Bluetooth pairing unavailable");
            Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Open Bluetooth settings on the host, allow new pairings and retry Join.",
            ))
        }
        Status::RemoteDeviceHasAssociation | Status::AuthenticationFailure => {
            Err(io::Error::other(
                "Bluetooth authentication failed. Check for an old pairing on both devices before retrying.",
            ))
        }
        Status::RequiredHandlerNotRegistered | Status::InvalidCeremonyData => Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "These devices cannot pair by confirmation alone. Pair them before joining.",
        )),
        Status::AuthenticationTimeout => Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "Pairing timed out. Confirm on both computers and retry Join.",
        )),
        _ => {
            tracing::warn!(?status, "Windows Bluetooth pairing failed");
            Err(io::Error::other(
                "Pairing failed. Make sure the host accepts Bluetooth pairing and retry Join.",
            ))
        }
    }
}

pub(in crate::radio::gatt) async fn pair(
    device: &bluest::Device,
    options: PairingOptions,
) -> io::Result<Option<TemporaryBond>> {
    let info = endpoint(device).await?;
    let pairing = info.Pairing().map_err(io::Error::other)?;
    if pairing.IsPaired().map_err(io::Error::other)? {
        tracing::info!("Preserving an existing Windows Bluetooth pairing");
        return Ok(None);
    }
    let before = if options.keep {
        None
    } else {
        super::best_effort(classic::Snapshot::capture()).await
    };
    let custom = pairing.Custom().map_err(io::Error::other)?;
    let kinds = Kind::ConfirmOnly | Kind::ConfirmPinMatch;
    let mut outcome = attempt(custom.clone(), kinds, &options.prompts).await?;
    if retry_confirmation(outcome) {
        if options.prompts.is_closed() {
            return Err(io::ErrorKind::ConnectionAborted.into());
        }
        tracing::info!("Windows pairing failed before a prompt, retrying with confirmation only");
        outcome = attempt(custom, Kind::ConfirmOnly, &options.prompts).await?;
    }
    if retry_confirmation(outcome) {
        tracing::warn!(
            "Windows Bluetooth pairing failed before requesting consent on both attempts"
        );
        return Err(io::Error::other(
            "Windows couldn't start pairing. Allow pairing on the host or pair the devices in Bluetooth settings before joining.",
        ));
    }
    let remove = temporary(outcome.status, options.keep)?;
    tracing::info!(status = ?outcome.status, remove, "Windows Bluetooth pairing completed");
    if !remove {
        return Ok(None);
    }
    Ok(Some(
        TemporaryBond::new(pairing, &info, before.as_ref()).await,
    ))
}

#[derive(Clone, Copy)]
struct Outcome {
    status: Status,
    requested: bool,
}

// Windows can fail while enumerating pairing methods. Never retry after
// a challenge, a cancellation or an explicit authentication failure.
fn retry_confirmation(outcome: Outcome) -> bool {
    outcome.status == Status::Failed && !outcome.requested
}

async fn attempt(
    custom: DeviceInformationCustomPairing,
    kinds: Kind,
    prompts: &async_channel::Sender<PairingRequest>,
) -> io::Result<Outcome> {
    let requested = Arc::new(AtomicBool::new(false));
    let callback_requested = requested.clone();
    let (tx, rx) = async_channel::bounded(1);
    let token = custom
        .PairingRequested(&TypedEventHandler::<
            DeviceInformationCustomPairing,
            DevicePairingRequestedEventArgs,
        >::new(move |_, args| {
            if let Some(args) = args.as_ref() {
                callback_requested.store(true, Ordering::Relaxed);
                let request = Request(args.clone(), args.GetDeferral()?);
                if tx.try_send(request).is_err() {
                    tracing::debug!("Declined late or overlapping Bluetooth pairing request");
                }
            }
            Ok(())
        }))
        .map_err(io::Error::other)?;
    let mut registration = Registration {
        custom,
        token,
        operation: None,
    };
    let op = registration
        .custom
        .PairWithProtectionLevelAsync(kinds, DevicePairingProtectionLevel::Encryption)
        .map_err(io::Error::other)?;
    registration.operation = Some(op.clone());
    let finished = op.into_future().fuse();
    let interaction = interact(rx, prompts).fuse();
    futures::pin_mut!(finished, interaction);
    let result = futures::select! {
        result = finished => result.map_err(io::Error::other)?,
        result = interaction => return Err(result),
    };
    registration.operation = None;
    let status = result.Status().map_err(io::Error::other)?;
    Ok(Outcome {
        status,
        requested: requested.load(Ordering::Relaxed),
    })
}

async fn interact(
    rx: async_channel::Receiver<Request>,
    prompts: &async_channel::Sender<PairingRequest>,
) -> io::Error {
    while let Ok(request) = rx.recv().await {
        if let Err(error) = respond(request, prompts).await {
            return error;
        }
    }
    io::ErrorKind::ConnectionAborted.into()
}

async fn respond(
    request: Request,
    prompts: &async_channel::Sender<PairingRequest>,
) -> io::Result<()> {
    let pin = || {
        request
            .0
            .Pin()
            .map(|s| s.to_string())
            .map_err(io::Error::other)
    };
    let prompt = match request.0.PairingKind().map_err(io::Error::other)? {
        Kind::ConfirmOnly => PairingPrompt::Confirm,
        Kind::ConfirmPinMatch => PairingPrompt::Compare(pin()?),
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "This device needs a different pairing method. Pair it before joining.",
            ));
        }
    };
    let (prompt, response) = PairingRequest::channel(prompt);
    prompts
        .try_send(prompt)
        .map_err(|_| io::ErrorKind::ConnectionAborted)?;
    response
        .await
        .map_err(|_| io::ErrorKind::ConnectionAborted)?;
    request.0.Accept().map_err(io::Error::other)
}

#[test]
fn only_generic_failure_before_a_challenge_allows_another_method() {
    let retry = |status, requested| retry_confirmation(Outcome { status, requested });
    assert!(retry(Status::Failed, false));
    assert!(!retry(Status::Failed, true));
    for status in [
        Status::PairingCanceled,
        Status::AuthenticationFailure,
        Status::ConnectionRejected,
        Status::RejectedByHandler,
        Status::Paired,
    ] {
        assert!(!retry(status, false));
    }
}

#[test]
fn pairing_refusal_and_stale_association_offer_different_recovery() {
    assert_eq!(
        temporary(Status::AuthenticationNotAllowed, false)
            .unwrap_err()
            .kind(),
        io::ErrorKind::PermissionDenied
    );
    assert!(
        temporary(Status::RemoteDeviceHasAssociation, false)
            .unwrap_err()
            .to_string()
            .contains("old pairing")
    );
}

#[test]
fn cleanup_requires_a_new_successful_pairing_and_no_opt_out() {
    assert!(temporary(Status::Paired, false).unwrap());
    assert!(!temporary(Status::Paired, true).unwrap());
    for keep in [false, true] {
        assert!(!temporary(Status::AlreadyPaired, keep).unwrap());
        assert!(temporary(Status::PairingCanceled, keep).is_err());
        assert!(temporary(Status::AuthenticationFailure, keep).is_err());
    }
}
