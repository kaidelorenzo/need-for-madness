//! Single-car, test-only probe reset clock. Body reconstruction still runs every
//! update. Frame and angular-geometry alternatives are diagnostics, not production state.
use super::{Body, VehicleDynamics, rigid_points};
use std::cell::RefCell;
mod modes;
pub(crate) use modes::{Component, filter as project_component};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Policy {
    Periodic {
        interval: u32,
        phase: u32,
    },
    Continuous,
    /// Diagnostic explicit-Euler relaxation of regeneration over one authored
    /// update. Matches a full reset at h=1; not a uniquely derived source law.
    Relaxed {
        elapsed: f32,
    },
}
#[derive(Clone, Copy)]
pub(crate) enum Transport {
    World,
    Body,
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sample {
    pub tick: u32,
    pub applied: f64,
    pub reset: f64,
    pub residual: f64,
}
#[derive(Clone)]
struct History {
    policy: Policy,
    component: Component,
    transport: Transport,
    probe_angles: bool,
    rigid: Option<[[f32; 4]; 3]>,
    tick: u32,
    offset: Option<[[f32; 4]; 3]>,
    applied: f64,
    reset: f64,
    samples: Vec<Sample>,
}
/// Research-only checkpoint. A production candidate would need per-car snapshot
/// and hash state rather than this single-car scoped diagnostic storage.
pub(crate) struct Checkpoint(History);
pub(crate) fn checkpoint() -> Checkpoint {
    HISTORY.with_borrow(|h| Checkpoint(h.as_ref().expect("active probe-history scope").clone()))
}
pub(crate) fn restore(checkpoint: &Checkpoint) {
    HISTORY.with_borrow_mut(|h| {
        assert!(h.is_some(), "active probe-history scope");
        *h = Some(checkpoint.0.clone());
    });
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
    with_component(policy, Component::All, run)
}
pub(crate) fn with_component<R>(
    policy: Policy,
    component: Component,
    run: impl FnOnce() -> R,
) -> (R, Vec<Sample>) {
    with_transport_component(policy, component, Transport::World, false, run)
}
pub(crate) fn with_transport<R>(
    policy: Policy,
    transport: Transport,
    run: impl FnOnce() -> R,
) -> (R, Vec<Sample>) {
    with_transport_component(policy, Component::All, transport, false, run)
}
pub(crate) fn with_probe_angles<R>(
    policy: Policy,
    transport: Transport,
    run: impl FnOnce() -> R,
) -> (R, Vec<Sample>) {
    with_transport_component(policy, Component::All, transport, true, run)
}
fn with_transport_component<R>(
    policy: Policy,
    component: Component,
    transport: Transport,
    probe_angles: bool,
    run: impl FnOnce() -> R,
) -> (R, Vec<Sample>) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            HISTORY.with_borrow_mut(|h| *h = None);
        }
    }
    if let Policy::Periodic { interval, phase } = policy {
        assert!(interval > 0 && phase < interval);
    }
    if let Policy::Relaxed { elapsed } = policy {
        assert!(elapsed.is_finite() && elapsed > 0.0);
    }
    HISTORY.with_borrow_mut(|h| {
        assert!(
            h.is_none(),
            "history scopes cannot nest or span multiple cars"
        );
        *h = Some(History {
            policy,
            component,
            transport,
            probe_angles,
            rigid: None,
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

/// Same squared-shortening normalization, but measured on carried geometry.
/// Only intervene if history actually moved the probes, preserving the exact
/// rigid-reference control when no offset was applied. This is a counterfactual,
/// not evidence that source angular response must use deformed start geometry.
pub(crate) fn actual_shortening(
    start: [[f32; 4]; 3],
    free: [[f32; 4]; 3],
    pair: [usize; 2],
    rest: f64,
    h: f64,
) -> Option<f64> {
    HISTORY.with_borrow(|history| {
        let history = history.as_ref()?;
        if !history.probe_angles || history.applied <= 0.0 {
            return None;
        }
        let [i, j] = pair;
        let shortening = |points: [[f32; 4]; 3]| {
            1.0 - points
                .into_iter()
                .map(|a| (f64::from(a[j]) - f64::from(a[i])).powi(2))
                .sum::<f64>()
                / (rest * rest)
        };
        let initial = shortening(start);
        Some(initial + (shortening(free) - initial) / h)
    })
}
pub(crate) fn apply(points: &mut [[f32; 4]; 3]) {
    HISTORY.with_borrow_mut(|history| {
        let Some(h) = history else {
            return;
        };
        h.applied = 0.0;
        h.reset = 0.0;
        let retention = match h.policy {
            Policy::Periodic { interval, phase } => {
                if (h.tick + phase).is_multiple_of(interval) {
                    0.0
                } else {
                    1.0
                }
            }
            Policy::Continuous => 1.0,
            Policy::Relaxed { elapsed } => (1.0 - elapsed).max(0.0),
        };
        if let Some(offset) = h.offset {
            let offset = if matches!(h.transport, Transport::Body) {
                modes::transport(
                    h.rigid.expect("residual has a matching rigid frame"),
                    *points,
                    offset,
                )
            } else {
                offset
            };
            if retention <= 0.0 {
                h.reset = norm(offset);
            } else {
                let removed = offset.map(|a| a.map(|v| v * (1.0 - retention)));
                let offset = offset.map(|a| a.map(|v| v * retention));
                h.reset = norm(removed);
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
        let offset = modes::filter(rigid, offset, h.component);
        h.offset = Some(offset);
        h.rigid = Some(rigid);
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
    fn carried_probe_shortening_keeps_initial_strain_separate_from_motion_rate() {
        with_probe_angles(Policy::Continuous, Transport::World, || {
            // Independent pair: start=(160,100), rest=200, relative y=-20*h.
            // Q(h)=0.11+0.1*h-0.01*h². Retain initial 0.11 once, normalize
            // only its measured change: reference Q=0.21-0.01*h.
            HISTORY.with_borrow_mut(|h| h.as_mut().unwrap().applied = 1.0);
            let start = [[0.0, 160.0, 0.0, 160.0], [0.0, 100.0, 0.0, 100.0], [0.0; 4]];
            for elapsed in [1.0, 0.5, 0.173] {
                let mut free = start;
                free[1][1] -= 20.0 * elapsed;
                let actual = actual_shortening(start, free, [0, 1], 200.0, elapsed.into()).unwrap();
                assert!((actual - (0.21 - 0.01 * f64::from(elapsed))).abs() < 1e-6);
            }
            HISTORY.with_borrow_mut(|h| h.as_mut().unwrap().applied = 0.0);
            assert!(
                actual_shortening(start, start, [0, 1], 200.0, 1.0).is_none(),
                "fresh probes retain the original analytic path exactly"
            );
        });
    }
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
