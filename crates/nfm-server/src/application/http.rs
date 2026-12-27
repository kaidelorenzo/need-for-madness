use axum::{Router, extract::State, http::StatusCode, routing::get};
use std::{
    io,
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

/// Liveness is process-local; draining immediately withdraws readiness.
#[derive(Clone, Default)]
pub(super) struct Health(Arc<AtomicBool>);
impl Health {
    pub(super) fn drain(&self) {
        self.0.store(true, Ordering::Release);
    }

    fn draining(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

/// Operational endpoints only; race traffic stays on UDP and room TCP sockets.
/// # Errors
/// Reports bind or HTTP listener errors.
pub(super) async fn serve_http(
    address: SocketAddr,
    health: Health,
    stop: impl std::future::Future<Output = ()> + Send + 'static,
) -> io::Result<()> {
    let app = Router::new()
        .route("/healthz", get(|| async { StatusCode::OK }))
        .route(
            "/readyz",
            get(|State(health): State<Health>| async move {
                if health.draining() {
                    StatusCode::SERVICE_UNAVAILABLE
                } else {
                    StatusCode::OK
                }
            }),
        )
        .with_state(health);
    let listener = tokio::net::TcpListener::bind(address).await?;
    axum::serve(listener, app)
        .with_graceful_shutdown(stop)
        .await
}
