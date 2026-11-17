//! Single-car, test-only probe reset clock. Body reconstruction still runs every
//! update. The residual stays world-aligned; this is not production state.
use super::{Body, VehicleDynamics, rigid_points};
use std::cell::RefCell;

#[derive(Clone, Copy, Debug)]
pub(crate) enum Policy {
    Periodic { interval: u32, phase: u32 },
    Continuous,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sample {
    pub tick: u32,
    pub applied: f64,
    pub reset: f64,
    pub residual: f64,
}
struct History {
    policy: Policy,
    tick: u32,
    offset: Option<[[f32; 4]; 3]>,
    applied: f64,
    reset: f64,
    samples: Vec<Sample>,
}
thread_local! {
    static HISTORY: RefCell<Option<History>> = const { RefCell::new(None) };
}
fn norm(offset: [[f32; 4]; 3]) -> f64 {
    (0..4)
        .map(|k| libm::sqrt(offset.into_iter().map(|a| f64::from(a[k]).powi(2)).sum()))
        .fold(0.0, f64::max)
}
pub(crate) fn with_policy<R>(policy: Policy, run: impl FnOnce() -> R) -> (R, Vec<Sample>) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            HISTORY.with_borrow_mut(|h| *h = None);
        }
    }
    if let Policy::Periodic { interval, phase } = policy {
        assert!(interval > 0 && phase < interval);
    }
    HISTORY.with_borrow_mut(|h| {
        assert!(
            h.is_none(),
            "history scopes cannot nest or span multiple cars"
        );
        *h = Some(History {
            policy,
            tick: 0,
            offset: None,
            applied: 0.0,
            reset: 0.0,
            samples: Vec::new(),
        });
    });
    let _reset = Reset;
    let result = run();
    let history = HISTORY.with_borrow_mut(Option::take).unwrap();
    (result, history.samples)
}
pub(crate) fn apply(points: &mut [[f32; 4]; 3]) {
    HISTORY.with_borrow_mut(|history| {
        let Some(h) = history else {
            return;
        };
        h.applied = 0.0;
        h.reset = 0.0;
        let reset = match h.policy {
            Policy::Periodic { interval, phase } => (h.tick + phase).is_multiple_of(interval),
            Policy::Continuous => false,
        };
        if let Some(offset) = h.offset {
            if reset {
                h.reset = norm(offset);
            } else {
                h.applied = norm(offset);
                for (p, d) in points.iter_mut().zip(offset) {
                    for (p, d) in p.iter_mut().zip(d) {
                        *p += d;
                    }
                }
            }
        }
    });
}
pub(crate) fn finish(projected: [[f32; 4]; 3], mad: &VehicleDynamics, body: &Body, grat: i32) {
    HISTORY.with_borrow_mut(|history| {
        let Some(h) = history else {
            return;
        };
        let rigid = rigid_points(mad, body, grat);
        let offset = std::array::from_fn(|axis| {
            let residual = std::array::from_fn::<_, 4, _>(|k| projected[axis][k] - rigid[axis][k]);
            let mean = super::super::chassis::mean(residual);
            residual.map(|r| r - mean)
        });
        h.offset = Some(offset);
        h.samples.push(Sample {
            tick: h.tick,
            applied: h.applied,
            reset: h.reset,
            residual: norm(offset),
        });
        h.tick += 1;
    });
}

pub(crate) fn policies() -> Vec<(String, Policy)> {
    let mut result = Vec::new();
    for interval in [1, 2, 3, 6] {
        for phase in 0..interval {
            result.push((
                format!("every-{interval}-phase-{phase}"),
                Policy::Periodic { interval, phase },
            ));
        }
    }
    result.push(("continuous".into(), Policy::Continuous));
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn probe_history_scope_clears_after_return_and_unwinding() {
        let (value, samples) = with_policy(Policy::Continuous, || {
            assert!(HISTORY.with_borrow(Option::is_some));
            42
        });
        assert_eq!(value, 42);
        assert!(samples.is_empty());
        assert!(HISTORY.with_borrow(Option::is_none));
        let _panic = std::panic::catch_unwind(|| {
            with_policy(Policy::Continuous, || panic!("history scope"))
        });
        assert!(HISTORY.with_borrow(Option::is_none));
    }
}
