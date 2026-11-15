//! Read-only candidate observations, outside simulation and rollback state.
use std::cell::RefCell;

pub(crate) struct Sample {
    pub tick: u32,
    pub first: u8,
    pub later: u8,
    pub endpoint: [f32; 3],
    pub velocity: [f32; 2],
    pub remaining: f64,
    pub lateral: f64,
    pub corner: [f32; 2],
    pub terminal: f64,
    pub deviation: f64,
    pub blocked: bool,
    pub traffic_blocked: bool,
}
thread_local! {
    static TRACE: RefCell<Option<Vec<Sample>>> = const { RefCell::new(None) };
}
pub(super) fn record(sample: Sample) {
    TRACE.with_borrow_mut(|trace| {
        if let Some(trace) = trace {
            trace.push(sample);
        }
    });
}
pub(crate) fn capture(run: impl FnOnce()) -> Vec<Sample> {
    TRACE.with_borrow_mut(|trace| {
        assert!(trace.is_none());
        *trace = Some(Vec::new());
    });
    run();
    TRACE.with_borrow_mut(Option::take).unwrap()
}
