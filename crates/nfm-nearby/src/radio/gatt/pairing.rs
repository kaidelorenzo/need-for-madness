//! Pair selected outgoing joins and scope temporary bonds to game streams.
#[cfg(target_os = "linux")]
pub(super) mod linux;
#[cfg(target_os = "windows")]
mod windows;
use bluest::error::{AttError, ErrorKind};
use futures::channel::oneshot;
#[cfg(target_os = "linux")]
pub(super) use linux::{HostPairings, TemporaryBond, pair};
use std::io;
#[cfg(target_os = "windows")]
pub(super) use windows::{HostPairings, TemporaryBond, pair};

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn newly_paired<T: Ord>(
    before: &std::collections::BTreeSet<T>,
    identities: &[T],
    paired: bool,
) -> bool {
    paired && !identities.is_empty() && identities.iter().all(|id| !before.contains(id))
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
async fn best_effort<T>(query: impl Future<Output = io::Result<T>>) -> Option<T> {
    match super::wire::bounded_for(std::time::Duration::from_secs(2), query).await {
        Ok(value) => Some(value),
        Err(error) => {
            tracing::warn!(%error, "Cannot verify previous Bluetooth pairings, preserving bonds");
            None
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
pub(super) async fn host_pairings(keep: bool) -> Option<std::rc::Rc<HostPairings>> {
    if keep {
        return None;
    }
    best_effort(HostPairings::snapshot())
        .await
        .map(std::rc::Rc::new)
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
pub(super) async fn guest_bond(
    baseline: &HostPairings,
    guest: &bluest::Device,
) -> Option<TemporaryBond> {
    best_effort(baseline.guest(guest)).await.flatten()
}

#[derive(Debug)]
pub struct PairingOptions {
    pub prompts: async_channel::Sender<PairingRequest>,
    pub keep: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub enum PairingPrompt {
    Compare(String),
    #[cfg(target_os = "linux")]
    Incoming(String),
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

pub(super) trait WriteFailure: std::fmt::Display {
    fn needs_pairing(&self) -> bool;
}

impl WriteFailure for bluest::Error {
    fn needs_pairing(&self) -> bool {
        matches!(
            self.kind(),
            ErrorKind::Protocol(
                AttError::INSUFFICIENT_ENCRYPTION | AttError::INSUFFICIENT_AUTHENTICATION
            )
        )
    }
}

fn pairing_error(error: &impl WriteFailure) -> io::Error {
    tracing::warn!(%error, "Bluetooth encryption unavailable");
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "Bluetooth encryption failed. Check the pairing on both devices and retry Join.",
    )
}

#[derive(Clone, Copy)]
pub(super) enum Timing {
    BeforeWrite,
    OnRejection,
}

pub(super) async fn open<W, P, T, A, E: WriteFailure>(
    timing: Timing,
    options: Option<A>,
    mut write: impl FnMut() -> W,
    pair: impl FnOnce(A) -> P,
) -> io::Result<Option<T>>
where
    W: Future<Output = Result<(), E>>,
    P: Future<Output = io::Result<Option<T>>>,
{
    let (result, bond) = match (timing, options) {
        // BlueZ can stall the write while looking for a desktop agent. Pair
        // the selected peer through our private agent before sending OPEN.
        (Timing::BeforeWrite, Some(options)) => {
            let bond = pair(options).await?;
            (write().await, bond)
        }
        (Timing::OnRejection, Some(options)) => {
            let first = write().await;
            if first.as_ref().is_err_and(WriteFailure::needs_pairing) {
                let bond = pair(options).await?;
                (write().await, bond)
            } else {
                (first, None)
            }
        }
        (_, None) => (write().await, None),
    };
    result.map(|()| bond).map_err(|error| {
        if error.needs_pairing() {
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

    #[cfg(any(target_os = "linux", target_os = "windows"))]
    #[test]
    fn host_preserves_existing_bonds_under_either_identity() {
        let before = std::collections::BTreeSet::from([1, 2]);
        assert!(!newly_paired(&before, &[1], true));
        assert!(!newly_paired(&before, &[3, 2], true));
        assert!(!newly_paired(&before, &[3], false));
        assert!(!newly_paired(&before, &[], true));
        assert!(newly_paired(&before, &[3, 4], true));
    }

    fn attempt(
        outgoing: bool,
        writes: impl IntoIterator<Item = Result<(), ErrorKind>>,
        pairing: Result<(), ErrorKind>,
    ) -> (io::Result<()>, Vec<&'static str>) {
        let calls = RefCell::new(Vec::new());
        let mut writes = writes.into_iter();
        let result = futures::executor::block_on(open(
            Timing::OnRejection,
            outgoing.then_some(()),
            || {
                calls.borrow_mut().push("open");
                ready(writes.next().unwrap().map_err(bluest::Error::from))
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
    fn desktop_joins_pair_before_open_and_never_replay_a_write() {
        for (outgoing, accepted, expected) in [
            (true, true, vec!["pair", "open"]),
            (true, false, vec!["pair"]),
            (false, true, vec!["open"]),
        ] {
            let calls = RefCell::new(Vec::new());
            let result = futures::executor::block_on(open(
                Timing::BeforeWrite,
                outgoing.then_some(()),
                || {
                    calls.borrow_mut().push("open");
                    ready(REJECTED.map_err(bluest::Error::from))
                },
                |()| {
                    calls.borrow_mut().push("pair");
                    ready(
                        accepted
                            .then_some(None::<()>)
                            .ok_or_else(|| io::ErrorKind::PermissionDenied.into()),
                    )
                },
            ));
            assert!(result.is_err());
            assert_eq!(calls.into_inner(), expected);
        }
    }

    #[test]
    fn temporary_pairing_lasts_through_success_and_is_released_on_failed_retry() {
        for retry in [Ok(()), REJECTED] {
            let (bond, mut released) = oneshot::channel::<()>();
            let mut writes = [REJECTED, retry].into_iter();
            let result = futures::executor::block_on(open(
                Timing::OnRejection,
                Some(()),
                || ready(writes.next().unwrap().map_err(bluest::Error::from)),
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
