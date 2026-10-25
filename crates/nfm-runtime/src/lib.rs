//! Tokio/Axum adapters. Protocol state and simulation remain synchronous.
#[cfg(feature = "http")]
mod http;
mod sockets;
pub use futures::future::RemoteHandle as Task;
#[cfg(feature = "http")]
pub use http::{Health, serve_http};
pub use sockets::{TcpListener, TcpStream, UdpSocket, connect, stream};
use std::{future::Future, io, sync::OnceLock, time::Duration};
fn runtime() -> io::Result<&'static tokio::runtime::Runtime> {
    static RUNTIME: OnceLock<io::Result<tokio::runtime::Runtime>> = OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .thread_name("nfm-runtime")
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
    use futures::FutureExt;
    let (run, task) = future.remote_handle();
    runtime()?.spawn(run);
    Ok(task)
}
/// Run application orchestration on the same executor used by the socket adapters.
/// # Errors
/// Reports executor creation failure.
pub fn block_on<T>(future: impl Future<Output = T>) -> io::Result<T> {
    Ok(runtime()?.block_on(future))
}
/// Resolve a hostname without blocking the caller's thread.
/// # Errors
/// Reports lookup failures through the operating system resolver.
pub async fn resolve(host: String, port: u16) -> io::Result<Vec<std::net::SocketAddr>> {
    let _ = runtime()?;
    let addresses = tokio::time::timeout(
        Duration::from_secs(10),
        tokio::net::lookup_host((host.as_str(), port)),
    )
    .await
    .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "hostname lookup timed out"))??;
    Ok(addresses.collect())
}

/// Timer construction is confined to the runtime adapter.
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

/// Give other rooms and I/O tasks a scheduling opportunity between batches.
pub async fn yield_now() {
    tokio::task::yield_now().await;
}

#[cfg(test)]
mod tests;
