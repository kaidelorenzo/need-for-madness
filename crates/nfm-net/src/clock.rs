//! Wall clocks choose fixed tick deadlines; they never enter simulation state.
use std::time::{Duration, Instant};

pub(crate) fn ticks(duration: Duration, hz: u32) -> u32 {
    let ticks = duration.as_nanos() * u128::from(hz) / 1_000_000_000;
    u32::try_from(ticks)
        .unwrap_or(u32::MAX)
        .min(u32::try_from(i32::MAX - 1).expect("positive frame"))
}

pub(crate) struct AuthorityClock {
    epoch: Option<Instant>,
    hz: u32,
    window: u32,
}
impl AuthorityClock {
    pub fn new(hz: u32, window: u32) -> Self {
        Self {
            epoch: None,
            hz,
            window,
        }
    }
    pub fn start(&mut self, now: Instant) {
        self.epoch.get_or_insert(now);
    }
    pub fn live_frame(&self, now: Instant) -> Option<u32> {
        self.epoch
            .map(|epoch| ticks(now.saturating_duration_since(epoch), self.hz))
    }
    pub fn next_tick(&self, now: Instant) -> Option<Instant> {
        self.epoch.map(|epoch| {
            let next = u128::from(ticks(now.saturating_duration_since(epoch), self.hz)) + 1;
            let nanos = (next * 1_000_000_000).div_ceil(u128::from(self.hz));
            epoch + Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
        })
    }
    /// Deadline for finalizing a frame, including the intentional input window.
    pub fn deadline(&self, frame: u32) -> Option<Instant> {
        let tick = u128::from(frame) + u128::from(self.window) + 1;
        let nanos = (tick * 1_000_000_000).div_ceil(u128::from(self.hz));
        self.epoch
            .map(|epoch| epoch + Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX)))
    }
    pub fn period(&self) -> Duration {
        Duration::from_secs(1) / self.hz
    }
    pub fn closed_before(&self, now: Instant) -> u32 {
        self.live_frame(now)
            .unwrap_or(0)
            .saturating_sub(self.window)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clock_waits_for_gameplay_and_closes_only_complete_fixed_ticks() {
        let start = Instant::now();
        let mut clock = AuthorityClock::new(60, 9);
        assert_eq!(clock.live_frame(start + Duration::from_secs(3)), None);
        assert!(clock.deadline(0).is_none());
        clock.start(start);
        let deadline = clock.deadline(0).unwrap();
        assert_eq!(
            clock.closed_before(deadline.checked_sub(Duration::from_nanos(1)).unwrap()),
            0
        );
        assert_eq!(clock.closed_before(deadline), 1);
        assert_eq!(clock.closed_before(start + Duration::from_millis(150)), 0);
        assert_eq!(clock.closed_before(start + Duration::from_millis(167)), 1);
        clock.start(start + Duration::from_secs(3));
        assert_eq!(clock.live_frame(start + Duration::from_secs(1)), Some(60));
    }
}
