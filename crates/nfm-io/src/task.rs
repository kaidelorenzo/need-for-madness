use futures::{
    Stream,
    future::{AbortHandle, Abortable},
};
use std::{
    future::Future,
    io,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
};
/// A cancellable asynchronous operation that can also be checked by a frame loop.
pub struct Task<T> {
    receiver: Pin<Box<async_channel::Receiver<T>>>,
    abort: Option<AbortHandle>,
    wake: Arc<super::wake::Wake>,
}
impl<T: Send + 'static> Task<T> {
    pub fn prepare(
        future: impl Future<Output = T> + Send + 'static,
    ) -> (Self, impl Future<Output = ()> + Send) {
        let (sender, receiver) = async_channel::bounded(1);
        let (abort, registration) = AbortHandle::new_pair();
        let wake = Arc::new(super::wake::Wake::default());
        let ready = wake.clone();
        let run = async move {
            let _ = Abortable::new(
                async move {
                    let value = future.await;
                    let _ = sender.send(value).await;
                    ready.notify();
                },
                registration,
            )
            .await;
        };
        (
            Self {
                receiver: Box::pin(receiver),
                abort: Some(abort),
                wake,
            },
            run,
        )
    }
    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.wake.register();
        !self.receiver.is_empty() || self.receiver.is_closed()
    }
    /// # Errors
    /// Reports a cancelled operation or a result that is not ready yet.
    pub fn finish(self) -> io::Result<T> {
        self.receiver.try_recv().map_err(|_| super::disconnected())
    }
    /// Allow an explicit best-effort delivery to outlive its original owner.
    pub fn detach(mut self) {
        self.abort.take();
    }
}
impl<T> Future for Task<T> {
    type Output = io::Result<T>;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.receiver
            .as_mut()
            .poll_next(cx)
            .map(|value| value.ok_or_else(super::disconnected))
    }
}
impl<T> Drop for Task<T> {
    fn drop(&mut self) {
        if let Some(abort) = self.abort.take() {
            abort.abort();
        }
    }
}
