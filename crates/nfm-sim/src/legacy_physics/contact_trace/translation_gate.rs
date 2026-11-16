//! Diagnostic only: withhold shared upward prediction until every channel rises.
//! Preserve channel rates, pairwise probe travel, and subsequent contact repair.
use std::cell::Cell;

thread_local! {
    static ENABLED: Cell<bool> = const { Cell::new(false) };
}
pub(crate) fn enabled() -> bool {
    ENABLED.get()
}
pub(crate) fn with_enabled<R>(run: impl FnOnce() -> R) -> R {
    struct Reset(bool);
    impl Drop for Reset {
        fn drop(&mut self) {
            ENABLED.set(self.0);
        }
    }
    let _reset = Reset(ENABLED.replace(true));
    run()
}

/// Positive Y is downward. Return the removed upward distance, as a magnitude.
/// This is a common translation only; no wheel velocity is overwritten.
pub(crate) fn apply(velocity: [f32; 4], start: [f32; 4], predicted: &mut [f32; 4]) -> f32 {
    if velocity.into_iter().all(|v| v < 0.0) {
        return 0.0;
    }
    let travel = std::array::from_fn::<_, 4, _>(|k| predicted[k] - start[k]);
    let mean = (travel[0] + travel[1] + travel[2] + travel[3]) / 4.0;
    let withheld = (-mean).max(0.0);
    for y in predicted {
        *y += withheld;
    }
    withheld
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_upward_translation_withholds_only_the_common_upward_component() {
        let velocity = [-12.0, -12.0, -12.0, 4.0];
        let start = [100.0; 4];
        let original = velocity.map(|v| 100.0 + v);
        let mut predicted = original;
        assert_eq!(apply(velocity, start, &mut predicted), 8.0);
        assert_eq!(predicted, [96.0, 96.0, 96.0, 112.0]);
        for i in 0..4 {
            for j in 0..4 {
                assert_eq!(predicted[i] - predicted[j], original[i] - original[j]);
            }
        }
    }

    #[test]
    fn partial_upward_translation_leaves_full_rebounds_and_downward_motion_unchanged() {
        for velocity in [
            [-12.0; 4],
            [12.0; 4],
            [-4.0, 12.0, 12.0, 12.0],
            [-4.0, -4.0, 4.0, 4.0],
        ] {
            let start = [100.0; 4];
            let mut predicted = velocity.map(|v| 100.0 + v);
            let original = predicted;
            assert_eq!(apply(velocity, start, &mut predicted), 0.0);
            assert_eq!(predicted, original);
        }
    }

    #[test]
    fn partial_upward_translation_has_a_finite_switch_at_the_last_channel_zero() {
        // An arbitrarily small change of the fourth channel unlocks the whole
        // mean rise, despite virtually unchanged mean and relative velocities.
        let mut blocked = [-12.0, -12.0, -12.0, 0.0001];
        let mut allowed = [-12.0, -12.0, -12.0, -0.0001];
        let a = apply(blocked, [0.0; 4], &mut blocked);
        let b = apply(allowed, [0.0; 4], &mut allowed);
        assert!(a > 8.9);
        assert_eq!(b, 0.0);
        assert!((blocked.into_iter().sum::<f32>() / 4.0).abs() < 0.00001);
        assert!(allowed.into_iter().sum::<f32>() / 4.0 < -8.9);
    }

    #[test]
    fn partial_upward_translation_scope_restores_after_nesting_and_unwinding() {
        assert!(!enabled());
        with_enabled(|| {
            assert!(enabled());
            with_enabled(|| assert!(enabled()));
            assert!(enabled());
        });
        assert!(!enabled());
        let _panic = std::panic::catch_unwind(|| with_enabled(|| panic!("diagnostic failure")));
        assert!(!enabled());
    }
}
