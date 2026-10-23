use futures::{
    future::{Either, select},
    task::{ArcWake, AtomicWaker, waker},
};
use std::{
    cell::RefCell, future::Future, ops::ControlFlow, sync::Arc, task::Waker, time::Duration,
};
thread_local! { static OWNER: RefCell<Option<Waker>> = const { RefCell::new(None) }; }
/// Run synchronous mailbox access in the context of its asynchronous owner.
pub fn scope<T>(owner: &Waker, operation: impl FnOnce() -> T) -> T {
    struct Restore(Option<Waker>);
    impl Drop for Restore {
        fn drop(&mut self) {
            OWNER.with(|owner| owner.replace(self.0.take()));
        }
    }
    let _restore = Restore(OWNER.with(|slot| slot.replace(Some(owner.clone()))));
    operation()
}
#[derive(Default)]
pub(crate) struct Wake(AtomicWaker);
impl Wake {
    pub fn register(&self) {
        OWNER.with(|owner| {
            if let Some(waker) = owner.borrow().as_ref() {
                self.0.register(waker);
            }
        });
    }
    pub fn notify(&self) {
        self.0.wake();
    }
}
struct Activity(event_listener::Event);
impl ArcWake for Activity {
    fn wake_by_ref(arc_self: &Arc<Self>) {
        arc_self.0.notify(1);
    }
}
/// Drive a synchronous protocol owner on I/O activity or its next deadline.
/// Register before polling, so arrivals between draining and awaiting are retained.
pub async fn drive<T, F, D>(mut poll: impl FnMut() -> ControlFlow<T, Duration>, mut delay: D) -> T
where
    F: Future<Output = ()>,
    D: FnMut(Duration) -> F,
{
    let activity = Arc::new(Activity(event_listener::Event::new()));
    let owner = waker(activity.clone());
    loop {
        let changed = activity.0.listen();
        let duration = match scope(&owner, &mut poll) {
            ControlFlow::Break(value) => return value,
            ControlFlow::Continue(duration) => duration,
        };
        let timer = delay(duration);
        futures::pin_mut!(changed, timer);
        match select(changed, timer).await {
            Either::Left(_) | Either::Right(_) => {}
        }
        // A permanently ready mailbox must not monopolize its executor. Yield
        // once without introducing a network delay or relying on Tokio budgets.
        let mut yielded = false;
        futures::future::poll_fn(|cx| {
            if std::mem::replace(&mut yielded, true) {
                std::task::Poll::Ready(())
            } else {
                cx.waker().wake_by_ref();
                std::task::Poll::Pending
            }
        })
        .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::atomic::{AtomicUsize, Ordering},
        task::{Context, Poll},
    };
    #[derive(Default)]
    struct Notified(AtomicUsize);
    impl ArcWake for Notified {
        fn wake_by_ref(owner: &Arc<Self>) {
            owner.0.fetch_add(1, Ordering::Relaxed);
        }
    }
    #[test]
    fn mailbox_activity_resumes_the_driver_without_a_timer() {
        let (send, receive) = crate::mailbox(1);
        let mut driver = Box::pin(drive(
            || match receive.try_recv() {
                Ok(value) => ControlFlow::Break(value),
                Err(_) => ControlFlow::Continue(Duration::from_secs(3600)),
            },
            |_| std::future::pending::<()>(),
        ));
        let notified = Arc::new(Notified::default());
        let owner = waker(notified.clone());
        let mut context = Context::from_waker(&owner);
        assert!(driver.as_mut().poll(&mut context).is_pending());
        send.try_send(42).unwrap();
        assert!(
            notified.0.load(Ordering::Relaxed) > 0,
            "mailbox lost its owner's wakeup"
        );
        for _ in 0..4 {
            if let Poll::Ready(value) = driver.as_mut().poll(&mut context) {
                assert_eq!(value, 42);
                return;
            }
        }
        panic!("driver did not resume");
    }
    #[test]
    fn moving_a_mailbox_updates_the_owner_to_notify() {
        let (send, receive) = crate::mailbox(1);
        let old = Arc::new(Notified::default());
        let current = Arc::new(Notified::default());
        assert!(scope(&waker(old.clone()), || receive.try_recv()).is_err());
        assert!(scope(&waker(current.clone()), || receive.try_recv()).is_err());
        send.try_send(1).unwrap();
        assert_eq!(old.0.load(Ordering::Relaxed), 0);
        assert_eq!(current.0.load(Ordering::Relaxed), 1);
    }
    #[test]
    fn consuming_a_full_mailbox_wakes_the_blocked_producer() {
        let (send, receive) = crate::mailbox(1);
        send.try_send(1).unwrap();
        let notified = Arc::new(Notified::default());
        assert!(scope(&waker(notified.clone()), || send.try_send(2)).is_err());
        assert_eq!(receive.try_recv().unwrap(), 1);
        assert_eq!(notified.0.load(Ordering::Relaxed), 1);
        send.try_send(2).unwrap();
    }
}
