//! Count sustained slow intervals separately from isolated frame spikes.
#[derive(bevy::prelude::Component)]
pub(crate) struct LowFps;

#[derive(Default)]
pub(super) struct Detector {
    elapsed_ms: f64,
    frames: u32,
    consecutive: u8,
    visible: bool,
}

impl Detector {
    pub(super) fn sample(&mut self, active: bool, frame_ms: f64, budget_ms: f64) -> bool {
        if !active {
            *self = Self::default();
            return false;
        }
        self.elapsed_ms += frame_ms;
        self.frames += 1;
        // A single stall can count for at most one window, however long it lasts.
        if self.elapsed_ms >= 1000.0 {
            let fraction = f64::from(self.frames) * budget_ms / self.elapsed_ms;
            let changing = if self.visible {
                fraction >= 0.9
            } else {
                fraction < 0.8
            };
            self.consecutive = if changing { self.consecutive + 1 } else { 0 };
            let required = if self.visible { 2 } else { 3 };
            if self.consecutive >= required {
                self.visible = !self.visible;
                self.consecutive = 0;
            }
            self.elapsed_ms = 0.0;
            self.frames = 0;
        }
        self.visible
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sustained_loss_and_recovery_follow_the_display_budget() {
        for budget in [10.0, 20.0] {
            let mut detector = Detector::default();
            let mut sample = |frames, ms| {
                let mut visible = false;
                for _ in 0..frames {
                    visible = detector.sample(true, ms, budget);
                }
                visible
            };
            assert!(!sample(1, 4000.0));
            assert!(!sample(100, budget));
            assert!(!sample(74, 40.0));
            assert!(sample(1, 40.0));
            assert!(sample(100, budget * 1.2));
            assert!(sample(1, 40.0));
            assert!(!sample(300, budget));
        }
    }

    #[test]
    fn leaving_active_play_discards_partial_windows_and_warning() {
        let mut detector = Detector::default();
        for _ in 0..74 {
            assert!(!detector.sample(true, 40.0, 20.0));
        }
        assert!(!detector.sample(false, 5000.0, 20.0));
        assert!(!detector.sample(true, 40.0, 20.0));
        for _ in 0..74 {
            detector.sample(true, 40.0, 20.0);
        }
        assert!(detector.visible);
        assert!(!detector.sample(false, 0.0, 20.0));
    }
}
