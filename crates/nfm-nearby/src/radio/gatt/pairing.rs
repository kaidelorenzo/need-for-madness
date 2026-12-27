//! Only a selected outgoing join can request pairing and retry a rejected OPEN.
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "windows")]
mod windows;
use bluest::error::{AttError, ErrorKind};
use futures::channel::oneshot;
#[cfg(target_os = "linux")]
pub(super) use linux::{TemporaryBond, pair};
use std::io;
#[cfg(target_os = "windows")]
pub(super) use windows::{TemporaryBond, pair};

#[derive(Debug)]
pub struct PairingOptions {
    pub prompts: async_channel::Sender<PairingRequest>,
    pub keep: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub enum PairingPrompt {
    Compare(String),
    Confirm,
    RetryEncryptedWrite,
}

pub struct PairingRequest {
    pub prompt: PairingPrompt,
    reply: oneshot::Sender<()>,
}

impl PairingRequest {
    pub fn channel(prompt: PairingPrompt) -> (Self, oneshot::Receiver<()>) {
        let (reply, response) = oneshot::channel();
        (Self { prompt, reply }, response)
    }

    #[must_use]
    pub fn expired(&self) -> bool {
        self.reply.is_canceled()
    }

    /// Dropping the request declines pairing.
    pub fn approve(self) {
        let _ = self.reply.send(());
    }
}

fn needs_pairing(error: &bluest::Error) -> bool {
    #[cfg(target_os = "linux")]
    if linux::security_rejection(error) {
        return true;
    }
    matches!(
        error.kind(),
        ErrorKind::Protocol(
            AttError::INSUFFICIENT_ENCRYPTION | AttError::INSUFFICIENT_AUTHENTICATION
        )
    )
}

fn pairing_error(error: &bluest::Error) -> io::Error {
    tracing::warn!(%error, "Bluetooth encryption unavailable");
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "Bluetooth encryption failed. Check the pairing on both devices and retry Join.",
    )
}

pub(super) async fn open<W, P, T, A>(
    options: Option<A>,
    mut write: impl FnMut() -> W,
    pair: impl FnOnce(A) -> P,
) -> io::Result<Option<T>>
where
    W: Future<Output = bluest::Result<()>>,
    P: Future<Output = io::Result<Option<T>>>,
{
    let mut result = write().await;
    // An ATT security rejection means the peer did not process OPEN.
    // Never replay an ambiguous failure or pair on an incoming request.
    let mut bond = None;
    if let Some(options) = options
        && result.as_ref().is_err_and(needs_pairing)
    {
        bond = pair(options).await?;
        result = write().await;
    }
    result.map(|()| bond).map_err(|error| {
        if needs_pairing(&error) {
            pairing_error(&error)
        } else {
            io::Error::other(format!("opening encrypted link: {error}"))
        }
    })
}

#[cfg(not(target_os = "windows"))]
impl PairingOptions {
    async fn confirm(&self, prompt: PairingPrompt) -> io::Result<()> {
        let (request, response) = PairingRequest::channel(prompt);
        self.prompts
            .try_send(request)
            .map_err(|_| io::ErrorKind::ConnectionAborted)?;
        response
            .await
            .map_err(|_| io::Error::other("Bluetooth pairing canceled."))
    }
}

#[cfg(any(target_vendor = "apple", target_os = "android"))]
pub(super) type TemporaryBond = std::convert::Infallible;

// CoreBluetooth requests pairing during encrypted access. It has no explicit
// pair or forget operation. Only retry after the user agrees to another write.
#[cfg(target_vendor = "apple")]
pub(super) async fn pair(
    _: &bluest::Device,
    options: PairingOptions,
) -> io::Result<Option<TemporaryBond>> {
    options.confirm(PairingPrompt::RetryEncryptedWrite).await?;
    Ok(None)
}

#[cfg(target_os = "android")]
pub(super) async fn pair(
    device: &super::Device,
    options: PairingOptions,
) -> io::Result<Option<TemporaryBond>> {
    options.confirm(PairingPrompt::Confirm).await?;
    device.bond().await?;
    Ok(None)
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, future::ready};

    fn attempt(
        outgoing: bool,
        writes: impl IntoIterator<Item = Result<(), ErrorKind>>,
        pairing: Result<(), ErrorKind>,
    ) -> (io::Result<()>, Vec<&'static str>) {
        let calls = RefCell::new(Vec::new());
        let mut writes = writes.into_iter();
        let result = futures::executor::block_on(open(
            outgoing.then_some(()),
            || {
                calls.borrow_mut().push("open");
                ready(writes.next().unwrap().map_err(Into::into))
            },
            |()| {
                calls.borrow_mut().push("pair");
                ready(
                    pairing
                        .map(|()| None::<()>)
                        .map_err(|_| io::ErrorKind::PermissionDenied.into()),
                )
            },
        ));
        (result.map(|_| ()), calls.into_inner())
    }

    const REJECTED: Result<(), ErrorKind> =
        Err(ErrorKind::Protocol(AttError::INSUFFICIENT_ENCRYPTION));

    #[test]
    fn temporary_pairing_lasts_through_success_and_is_released_on_failed_retry() {
        for retry in [Ok(()), REJECTED] {
            let (bond, mut released) = oneshot::channel::<()>();
            let mut writes = [REJECTED, retry].into_iter();
            let result = futures::executor::block_on(open(
                Some(()),
                || ready(writes.next().unwrap().map_err(Into::into)),
                |()| ready(Ok(Some(bond))),
            ));
            assert_eq!(result.is_ok(), retry.is_ok());
            if retry.is_ok() {
                assert!(released.try_recv().unwrap().is_none());
            }
            drop(result);
            assert!(released.try_recv().is_err());
        }
    }

    #[test]
    fn pair_and_retry_once_only_after_security_rejection() {
        for rejection in [
            REJECTED,
            Err(ErrorKind::Protocol(AttError::INSUFFICIENT_AUTHENTICATION)),
        ] {
            let (result, calls) = attempt(true, [rejection, Ok(())], Ok(()));
            result.unwrap();
            assert_eq!(calls, ["open", "pair", "open"]);
        }
        let (result, calls) = attempt(true, [REJECTED, REJECTED], Ok(()));
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("encryption failed")
        );
        assert_eq!(calls, ["open", "pair", "open"]);
    }

    #[test]
    fn no_pairing_on_success_incoming_requests_or_other_errors() {
        for (outgoing, write) in [
            (true, Ok(())),
            (false, REJECTED),
            (true, Err(ErrorKind::Timeout)),
        ] {
            let (result, calls) = attempt(outgoing, [write], Ok(()));
            assert_eq!(result.is_ok(), write.is_ok());
            assert_eq!(calls, ["open"]);
        }
    }

    #[test]
    fn failed_pairing_stops_before_retry() {
        let (result, calls) = attempt(true, [REJECTED], Err(ErrorKind::NotAuthorized));
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(calls, ["open", "pair"]);
    }
}
