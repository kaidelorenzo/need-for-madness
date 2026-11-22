//! Runtime-neutral connection policy and readiness composition.
mod completion;
mod connect;
pub use completion::Completion;
pub use connect::connect;
use std::task::{Context, Poll};
/// Poll every owned I/O source so each can register the task's waker.
/// Returning ready requests another protocol pass; it does not advance time.
pub trait Ready {
    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<()>;
}
/// Await the owned sources using the executor's ordinary task context.
pub async fn ready(source: &mut (impl Ready + ?Sized)) {
    futures::future::poll_fn(|cx| source.poll_ready(cx)).await;
}

mod polled;
pub use polled::Polled;
