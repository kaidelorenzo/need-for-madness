//! Test-only stage observations. The simulation uses a single-threaded schedule.
use std::cell::RefCell;
#[derive(Clone, Debug)]
pub(crate) struct Alignment {
    pub before: [f32; 2],
    pub correction: [f32; 2],
    pub after: [f32; 2],
    pub vertical_velocity: [f32; 4],
    pub free: [[f32; 4]; 3],
    pub projected: [[f32; 4]; 3],
    pub reconstructed: [[f32; 4]; 3],
}
thread_local! {
    static TRACE: RefCell<Option<Vec<Alignment>>> = const {RefCell::new(None)};
}
pub(super) fn record(sample: impl FnOnce() -> Alignment) {
    TRACE.with_borrow_mut(|trace| {
        if let Some(trace) = trace {
            trace.push(sample());
        }
    });
}
pub(crate) fn capture(run: impl FnOnce()) -> Vec<Alignment> {
    TRACE.with_borrow_mut(|trace| {
        assert!(trace.is_none());
        *trace = Some(Vec::new());
    });
    run();
    TRACE.with_borrow_mut(Option::take).unwrap()
}
