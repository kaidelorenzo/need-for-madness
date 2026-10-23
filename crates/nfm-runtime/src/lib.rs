//! Tokio/Axum composition only. Concurrent transport algorithms and synchronous
//! mailboxes live in nfm-io; protocol and simulation code do not import Tokio.
#[cfg(feature = "http")]
mod http;
mod sockets;
#[cfg(feature = "http")]
pub use http::{Health, serve_http};
pub use nfm_io::Task;
pub use sockets::{TcpListener, UdpSocket, connect, stream};
use std::{future::Future, io, sync::OnceLock, time::Duration};
fn runtime() -> io::Result<&'static tokio::runtime::Runtime> {
    static RUNTIME: OnceLock<io::Result<tokio::runtime::Runtime>> = OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .thread_name("nfm-io")
                .enable_all()
                .build()
        })
        .as_ref()
        .map_err(|error| io::Error::new(error.kind(), error.to_string()))
}
/// # Errors
/// Reports executor creation failure.
pub fn spawn<T: Send + 'static>(
    future: impl Future<Output = T> + Send + 'static,
) -> io::Result<Task<T>> {
    let (task, run) = Task::prepare(future);
    runtime()?.spawn(run);
    Ok(task)
}
/// Run application orchestration on the same executor used by the socket adapters.
/// # Errors
/// Reports executor creation failure.
pub fn block_on<T>(future: impl Future<Output = T>) -> io::Result<T> {
    Ok(runtime()?.block_on(future))
}
/// Timer construction is confined to the runtime adapter, including calls from
/// dedicated synchronous simulation workers using a futures executor.
/// # Panics
/// Panics if executor creation fails. Applications first use `block_on` or a
/// socket factory, which reports startup failures before timers are needed.
pub async fn sleep(duration: Duration) {
    let timer = {
        let runtime = runtime().expect("networking executor initialization failed");
        let _guard = runtime.enter();
        tokio::time::sleep(duration)
    };
    timer.await;
}
/// Register handlers before publishing readiness, then return the shutdown future.
/// # Errors
/// Reports executor initialization or signal-handler registration failures.
pub fn shutdown() -> io::Result<impl Future<Output = io::Result<()>>> {
    let _guard = runtime()?.enter();
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut terminate = signal(SignalKind::terminate())?;
        let mut interrupt = signal(SignalKind::interrupt())?;
        Ok(async move {
            let interrupt = interrupt.recv();
            let terminate = terminate.recv();
            futures::pin_mut!(interrupt, terminate);
            let _ = futures::future::select(interrupt, terminate).await;
            Ok(())
        })
    }
    #[cfg(windows)]
    {
        let mut interrupt = tokio::signal::windows::ctrl_c()?;
        Ok(async move {
            interrupt.recv().await;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests;
