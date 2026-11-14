//! Test-only observations of actual directed contact pairs, before drive/grip.
use std::cell::RefCell;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Sample {
    pub ids: [usize; 2],
    pub wheels: [usize; 2],
    pub before: [[f32; 3]; 2],
    pub after: [[f32; 3]; 2],
    pub damage: [i32; 2],
    pub transfers: u8,
    pub lift: f32,
    /// Positive means the horizontal center distance was growing at call entry.
    pub center_separation: f32,
    pub pair_separation: f32,
}

thread_local! {
    static TRACE: RefCell<Option<Vec<Sample>>> = const {RefCell::new(None)};
}

pub(crate) fn record(sample: Sample) {
    TRACE.with_borrow_mut(|trace| {
        if let Some(trace) = trace {
            trace.push(sample);
        }
    });
}

pub(crate) fn capture(run: impl FnOnce()) -> Vec<Sample> {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            TRACE.with_borrow_mut(|trace| *trace = None);
        }
    }
    TRACE.with_borrow_mut(|trace| {
        assert!(trace.is_none(), "nested collision capture");
        *trace = Some(Vec::new());
    });
    let _reset = Reset;
    run();
    TRACE.with_borrow_mut(Option::take).unwrap()
}
