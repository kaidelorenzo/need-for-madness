//! Test-only actual horizontal responses, before any chassis-level experiment.
use std::cell::RefCell;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Contact {
    pub wheel: usize,
    /// None is the global floor; Some is an actual tracker index.
    pub tracker: Option<usize>,
    pub point: [f32; 3],
    pub incoming: f32,
    pub outgoing: f32,
}
impl Contact {
    pub fn reflected(self) -> bool {
        self.incoming > 0.0 && self.outgoing < 0.0
    }
}
#[derive(Default)]
pub(crate) struct Pass {
    pub contacts: Vec<Contact>,
    pub final_planes: [Option<i32>; 4],
}
thread_local! {
    static OBSERVER: RefCell<Option<Pass>> = const { RefCell::new(None) };
}
pub(crate) fn record(contact: Contact) {
    OBSERVER.with_borrow_mut(|pass| {
        if let Some(pass) = pass {
            pass.contacts.push(contact);
        }
    });
}
pub(crate) fn finish(planes: [Option<i32>; 4]) {
    OBSERVER.with_borrow_mut(|pass| {
        if let Some(pass) = pass {
            pass.final_planes = planes;
        }
    });
}
pub(crate) fn capture(run: impl FnOnce()) -> Pass {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            OBSERVER.with_borrow_mut(|pass| *pass = None);
        }
    }
    OBSERVER.with_borrow_mut(|pass| {
        assert!(pass.is_none(), "patch observers cannot nest");
        *pass = Some(Pass::default());
    });
    let _reset = Reset;
    run();
    OBSERVER.with_borrow_mut(Option::take).unwrap()
}
