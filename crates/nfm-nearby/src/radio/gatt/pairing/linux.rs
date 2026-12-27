//! A private `BlueZ` agent for one outgoing Pair call. Never replace the desktop agent.
use super::{PairingOptions, PairingPrompt};
use bluer::{
    Adapter, Address, ErrorKind,
    agent::{Agent, ReqError},
};
use std::{error::Error as _, io};

pub(super) fn security_rejection(error: &bluest::Error) -> bool {
    // bluest folds both NotPermitted and NotAuthorized into NotAuthorized.
    // Only the latter or an explicit ATT security error warrants pairing.
    error
        .source()
        .and_then(|cause| cause.downcast_ref::<bluer::Error>())
        .is_some_and(|cause| rejected(&cause.kind, &cause.message))
}

fn rejected(kind: &ErrorKind, message: &str) -> bool {
    *kind == ErrorKind::NotAuthorized
        || (*kind == ErrorKind::Failed
            && matches!(
                message.to_ascii_lowercase().as_str(),
                "operation failed with att error: 0x05" | "operation failed with att error: 0x0f"
            ))
}

pub(in crate::radio::gatt) struct TemporaryBond(Adapter, Address);
impl Drop for TemporaryBond {
    fn drop(&mut self) {
        let adapter = self.0.clone();
        let address = self.1;
        match nfm_runtime::spawn(async move {
            if let Err(error) = adapter.remove_device(address).await {
                tracing::warn!(%error, "BlueZ could not remove the temporary pairing");
            }
        }) {
            Ok(task) => task.forget(),
            Err(error) => tracing::warn!(%error, "Could not schedule Bluetooth pairing cleanup"),
        }
    }
}

fn comparison(passkey: u32) -> Result<PairingPrompt, ReqError> {
    if passkey > 999_999 {
        return Err(ReqError::Rejected);
    }
    Ok(PairingPrompt::Compare(format!("{passkey:06}")))
}

pub(in crate::radio::gatt) async fn pair(
    device: &bluest::Device,
    options: PairingOptions,
) -> io::Result<Option<TemporaryBond>> {
    let address = device
        .id()
        .to_string()
        .parse::<Address>()
        .map_err(io::Error::other)?;
    let session = bluer::Session::new().await.map_err(io::Error::other)?;
    let adapter = session.default_adapter().await.map_err(io::Error::other)?;
    let peer = adapter.device(address).map_err(io::Error::other)?;
    if peer.is_paired().await.map_err(io::Error::other)? {
        return Ok(None);
    }
    options.confirm(PairingPrompt::Confirm).await?;
    let keep = options.keep;
    let name = adapter.name().to_owned();
    let authorized = name.clone();
    let options = std::sync::Arc::new(options);
    let agent = Agent {
        request_default: false,
        request_authorization: Some(Box::new(move |request| {
            let selected = request.adapter == authorized && request.device == address;
            Box::pin(async move { selected.then_some(()).ok_or(ReqError::Rejected) })
        })),
        request_confirmation: Some(Box::new(move |request| {
            let options = options.clone();
            let selected = request.adapter == name && request.device == address;
            Box::pin(async move {
                if !selected {
                    return Err(ReqError::Rejected);
                }
                options
                    .confirm(comparison(request.passkey)?)
                    .await
                    .map_err(|_| ReqError::Rejected)
            })
        })),
        ..Default::default()
    };
    let _registration = session
        .register_agent(agent)
        .await
        .map_err(io::Error::other)?;
    // Pairing may have completed in the desktop dialog while the menu was open.
    if peer.is_paired().await.map_err(io::Error::other)? {
        return Ok(None);
    }
    match peer.pair().await {
        Ok(()) => Ok((!keep).then(|| TemporaryBond(adapter, address))),
        Err(error) if error.kind == ErrorKind::AlreadyExists => Ok(None),
        Err(error) => Err(io::Error::other(format!(
            "Bluetooth pairing failed: {error}"
        ))),
    }
}

#[test]
fn bluez_codes_preserve_leading_zeroes() {
    assert!(matches!(comparison(123), Ok(PairingPrompt::Compare(pin)) if pin == "000123"));
    assert!(comparison(1_000_000).is_err());
}

#[test]
fn only_security_rejections_can_prompt_a_bluez_join() {
    assert!(rejected(&ErrorKind::NotAuthorized, ""));
    assert!(!rejected(&ErrorKind::NotPermitted, ""));
    for code in ["0x05", "0x0F", "0x0e", "0x03"] {
        assert_eq!(
            rejected(
                &ErrorKind::Failed,
                &format!("Operation failed with ATT error: {code}")
            ),
            matches!(code, "0x05" | "0x0F")
        );
    }
}
