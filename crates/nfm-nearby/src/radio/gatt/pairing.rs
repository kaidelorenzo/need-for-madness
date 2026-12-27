//! Windows desktop needs custom pairing. `WinRT` owns the consent dialog.
//! The agent supports `ConfirmOnly`. Pair devices that require a PIN in Settings.
use bluest::error::{AttError, ErrorKind};
use std::io;

fn needs_pairing(error: &bluest::Error) -> bool {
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
        "Pair the two computers in Bluetooth settings, confirm on both, then try joining again.",
    )
}

pub(super) async fn open<W, P>(
    outgoing: bool,
    mut write: impl FnMut() -> W,
    pair: impl FnOnce() -> P,
) -> io::Result<()>
where
    W: Future<Output = bluest::Result<()>>,
    P: Future<Output = bluest::Result<()>>,
{
    let mut result = write().await;
    // An ATT security rejection means the peer did not process OPEN.
    // Never replay an ambiguous failure or pair on an incoming request.
    if outgoing && result.as_ref().is_err_and(needs_pairing) {
        pair().await.map_err(|error| pairing_error(&error))?;
        result = write().await;
    }
    result.map_err(|error| {
        if needs_pairing(&error) {
            pairing_error(&error)
        } else {
            io::Error::other(format!("opening encrypted link: {error}"))
        }
    })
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
            outgoing,
            || {
                calls.borrow_mut().push("open");
                ready(writes.next().unwrap().map_err(Into::into))
            },
            || {
                calls.borrow_mut().push("pair");
                ready(pairing.map_err(Into::into))
            },
        ));
        (result, calls.into_inner())
    }

    const REJECTED: Result<(), ErrorKind> =
        Err(ErrorKind::Protocol(AttError::INSUFFICIENT_ENCRYPTION));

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
                .contains("Bluetooth settings")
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
