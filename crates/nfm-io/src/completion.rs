//! Retain a future's result when a readiness poll observes its completion.
use crate::Ready;
use futures::{Future, FutureExt};
use std::{
    pin::Pin,
    task::{Context, Poll},
};

pub struct Completion<F: Future> {
    future: Option<F>,
    output: Option<F::Output>,
}
impl<F: Future + Unpin> Completion<F> {
    pub fn new(future: F) -> Self {
        Self {
            future: Some(future),
            output: None,
        }
    }
    pub fn take(&mut self) -> Option<F::Output> {
        if let Some(output) = self.output.take() {
            return Some(output);
        }
        let output = self.future.as_mut()?.now_or_never()?;
        self.future = None;
        Some(output)
    }
}
impl<F: Future + Unpin> Ready for Completion<F> {
    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        if self.output.is_some() {
            return Poll::Ready(());
        }
        if let Some(future) = &mut self.future
            && let Poll::Ready(output) = Pin::new(future).poll(cx)
        {
            self.output = Some(output);
            self.future = None;
            return Poll::Ready(());
        }
        Poll::Pending
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn readiness_retains_the_result_until_taken() {
        let (send, receive) = futures::channel::oneshot::channel();
        let mut completion = Completion::new(receive);
        assert!(completion.take().is_none());
        send.send(42).unwrap();
        let mut cx = Context::from_waker(futures::task::noop_waker_ref());
        assert!(completion.poll_ready(&mut cx).is_ready());
        assert_eq!(completion.take().unwrap().unwrap(), 42);
        assert!(completion.take().is_none());
    }
}
