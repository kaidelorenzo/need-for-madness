//! A private agent for outbound joins and a temporary default agent for host consent.
use super::{PairingOptions, PairingPrompt, PairingRequest};
use async_channel::Sender;
use bluer::{
    Adapter, Address, ErrorKind,
    agent::{Agent, ReqError},
};
use std::io;

impl super::WriteFailure for bluer::Error {
    fn needs_pairing(&self) -> bool {
        rejected(&self.kind, &self.message)
    }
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
        let pending = crate::radio::shutdown::Pending::new();
        match nfm_runtime::spawn(async move {
            let _pending = pending;
            match adapter.remove_device(address).await {
                Ok(()) => tracing::info!("BlueZ removed the temporary Bluetooth pairing"),
                Err(error) => {
                    tracing::warn!(%error, "BlueZ could not remove the temporary pairing");
                }
            }
        }) {
            Ok(task) => task.forget(),
            Err(error) => tracing::warn!(%error, "Could not schedule Bluetooth pairing cleanup"),
        }
    }
}

pub(in crate::radio::gatt) struct HostPairings {
    adapter: Adapter,
    paired: std::collections::BTreeSet<Address>,
}

impl HostPairings {
    pub(super) async fn snapshot() -> io::Result<Self> {
        let session = bluer::Session::new().await.map_err(io::Error::other)?;
        let adapter = session.default_adapter().await.map_err(io::Error::other)?;
        let mut paired = std::collections::BTreeSet::new();
        for address in adapter.device_addresses().await.map_err(io::Error::other)? {
            let peer = adapter.device(address).map_err(io::Error::other)?;
            if peer.is_paired().await.map_err(io::Error::other)? {
                paired.insert(address);
                paired.insert(peer.remote_address().await.map_err(io::Error::other)?);
            }
        }
        Ok(Self { adapter, paired })
    }

    pub(super) async fn guest(&self, device: &bluest::Device) -> io::Result<Option<TemporaryBond>> {
        let address = device
            .id()
            .to_string()
            .parse::<Address>()
            .map_err(io::Error::other)?;
        let peer = self.adapter.device(address).map_err(io::Error::other)?;
        // The D-Bus path can still use the private address after identity resolution.
        let identity = peer.remote_address().await.map_err(io::Error::other)?;
        Ok(super::newly_paired(
            &self.paired,
            &[address, identity],
            peer.is_paired().await.map_err(io::Error::other)?,
        )
        .then(|| TemporaryBond(self.adapter.clone(), address)))
    }
}

fn comparison(passkey: u32) -> Result<PairingPrompt, ReqError> {
    if passkey > 999_999 {
        return Err(ReqError::Rejected);
    }
    Ok(PairingPrompt::Compare(format!("{passkey:06}")))
}

pub(in crate::radio::gatt) struct HostAgent {
    _registration: bluer::agent::AgentHandle,
    prompts: Sender<PairingRequest>,
}

impl HostAgent {
    pub(in crate::radio::gatt) fn closed(&self) -> bool {
        self.prompts.is_closed()
    }
}

impl Drop for HostAgent {
    fn drop(&mut self) {
        self.prompts.close();
    }
}

async fn ask_host(
    selected: bool,
    prompts: Sender<PairingRequest>,
    prompt: PairingPrompt,
) -> Result<(), ReqError> {
    if !selected {
        return Err(ReqError::Rejected);
    }
    tracing::info!("Requesting Bluetooth pairing confirmation in the host lobby");
    let (request, approval) = PairingRequest::channel(prompt);
    prompts.try_send(request).map_err(|_| ReqError::Rejected)?;
    let result = futures::future::select(approval, Box::pin(prompts.closed())).await;
    match result {
        futures::future::Either::Left((Ok(()), _)) if !prompts.is_closed() => Ok(()),
        _ => Err(ReqError::Rejected),
    }
}

#[test]
fn host_confirmation_is_explicit_and_scoped_to_the_active_window() {
    use futures::FutureExt;
    futures::executor::block_on(async {
        let (tx, rx) = async_channel::bounded(1);
        let prompt = comparison(42).unwrap();
        assert!(ask_host(false, tx.clone(), prompt.clone()).await.is_err());
        assert!(rx.is_empty());
        for approve in [true, false] {
            let mut request = Box::pin(ask_host(true, tx.clone(), prompt.clone()));
            assert!(request.as_mut().now_or_never().is_none());
            let ui = rx.try_recv().unwrap();
            assert!(ui.prompt == prompt);
            if approve {
                ui.approve();
            } else {
                drop(ui);
            }
            assert_eq!(request.await.is_ok(), approve);
        }
        let mut pending = Box::pin(ask_host(true, tx.clone(), prompt));
        assert!(pending.as_mut().now_or_never().is_none());
        let ui = rx.try_recv().unwrap();
        tx.close();
        ui.approve();
        assert!(pending.await.is_err());
    });
}

pub(in crate::radio::gatt) async fn host_agent(
    adapter: &Adapter,
    prompts: Sender<PairingRequest>,
) -> bluer::Result<HostAgent> {
    // Incoming pairing precedes encrypted OPEN, so there is no game peer ID
    // yet. Require explicit approval for each request on this adapter.
    let name = adapter.name().to_owned();
    let authorized = name.clone();
    let codes = prompts.clone();
    let requests = prompts.clone();
    let agent = Agent {
        request_default: true,
        request_confirmation: Some(Box::new(move |request| {
            let selected = request.adapter == name;
            let codes = codes.clone();
            Box::pin(async move { ask_host(selected, codes, comparison(request.passkey)?).await })
        })),
        request_authorization: Some(Box::new(move |request| {
            Box::pin(ask_host(
                request.adapter == authorized,
                requests.clone(),
                PairingPrompt::Incoming(request.device.to_string()),
            ))
        })),
        ..Default::default()
    };
    let session = bluer::Session::new().await?;
    let registration = session.register_agent(agent).await?;
    Ok(HostAgent {
        _registration: registration,
        prompts,
    })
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
