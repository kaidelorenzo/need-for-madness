//! Executor-neutral connection deadlines and retry policy.
use futures::future::{Either, select};
use std::{
    future::Future,
    io,
    net::SocketAddr,
    time::{Duration, Instant},
};
/// # Errors
/// Reports terminal connection failures or expiration of the retry deadline.
pub async fn connect<S, F, C, D, T>(
    address: SocketAddr,
    retry: bool,
    mut open: C,
    mut delay: D,
) -> io::Result<S>
where
    F: Future<Output = io::Result<S>>,
    C: FnMut(SocketAddr) -> F,
    T: Future<Output = ()>,
    D: FnMut(Duration) -> T,
{
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let attempt = open(address);
        let timeout = delay(Duration::from_millis(250));
        futures::pin_mut!(attempt, timeout);
        let result = match select(attempt, timeout).await {
            Either::Left((result, _)) => result,
            Either::Right(_) => Err(io::ErrorKind::TimedOut.into()),
        };
        match result {
            Ok(stream) => return Ok(stream),
            Err(error)
                if retry
                    && Instant::now() < deadline
                    && matches!(
                        error.kind(),
                        io::ErrorKind::ConnectionRefused | io::ErrorKind::TimedOut
                    ) =>
            {
                delay(Duration::from_millis(10)).await;
            }
            Err(error) => return Err(error),
        }
    }
}
