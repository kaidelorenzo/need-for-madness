//! Futures-based application orchestration. Socket readiness drives polling;
//! timers only provide maintenance deadlines. Physics remains on room workers.
use crate::Service;
use futures::future::{Either, select};
use nfm_runtime::Health;
use std::{future::Future, io, net::SocketAddr, ops::ControlFlow, time::Duration};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
/// Serve until shutdown, then keep regional rooms alive until migration completes.
/// # Errors
/// Reports control listener, HTTP, signal or migration failures.
pub async fn run(
    mut service: Service,
    http: Option<SocketAddr>,
    stop: impl Future<Output = io::Result<()>>,
) -> Result<()> {
    let health = Health::default();
    let (done, finished) = futures::channel::oneshot::channel();
    let serving = serve(&mut service, stop, &health);
    let Some(address) = http else {
        return serving.await;
    };
    // Keep operational endpoints independent of control-message serialization.
    let http = nfm_runtime::spawn(nfm_runtime::serve_http(address, health.clone(), async {
        let _ = finished.await;
    }))?;
    futures::pin_mut!(serving, http);
    match select(serving, http).await {
        Either::Left((result, http)) => {
            let _ = done.send(());
            http.await??;
            result
        }
        Either::Right((result, _)) => {
            result??;
            Err("HTTP service exited before shutdown".into())
        }
    }
}
async fn serve(
    service: &mut Service,
    stop: impl Future<Output = io::Result<()>>,
    health: &Health,
) -> Result<()> {
    {
        let serving = nfm_io::drive(
            || match service.poll() {
                Ok(()) => ControlFlow::Continue(Duration::from_millis(100)),
                Err(error) => ControlFlow::Break(Err(error)),
            },
            nfm_runtime::sleep,
        );
        futures::pin_mut!(serving, stop);
        match select(stop, serving).await {
            Either::Left((result, _)) => result?,
            Either::Right((result, _)) => return result,
        }
    }
    health.drain();
    if service.region.is_none() {
        return Ok(());
    }
    service.drain()?;
    nfm_io::drive(
        || {
            if let Err(error) = service.poll() {
                return ControlFlow::Break(Err(error));
            }
            if service.is_drained() {
                return ControlFlow::Break(Ok(()));
            }
            ControlFlow::Continue(Duration::from_millis(100))
        },
        nfm_runtime::sleep,
    )
    .await
}
