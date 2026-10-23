//! Wall-clock diagnostics only; never part of rollback state or tick decisions.
use std::time::{Duration, Instant};
const REPORT_INTERVAL: Duration = Duration::from_secs(10);
/// One reporting interval of authoritative simulation work.
#[derive(Debug, Default)]
pub struct Performance {
    pub interval: Duration,
    pub ticks: u64,
    pub work: Duration,
    pub max_tick_work: Duration,
    pub lateness: Duration,
    pub max_lateness: Duration,
    /// Ticks started at least one complete tick period after their deadline.
    pub overdue_ticks: u64,
    pub catch_up_batches: u64,
    pub max_backlog: u32,
    /// Unfinished, due ticks at the most recent observation.
    pub backlog: u32,
}
#[derive(Default)]
pub(super) struct Monitor {
    since: Option<Instant>,
    window: Performance,
}
impl Monitor {
    pub fn batch(&mut self, now: Instant, before: u32, after: u32) {
        self.since.get_or_insert(now);
        self.window.catch_up_batches += u64::from(before > 1);
        self.window.max_backlog = self.window.max_backlog.max(before).max(after);
        self.window.backlog = after;
    }
    pub fn tick(&mut self, work: Duration, lateness: Duration, period: Duration) {
        self.window.ticks += 1;
        self.window.work += work;
        self.window.max_tick_work = self.window.max_tick_work.max(work);
        self.window.lateness += lateness;
        self.window.max_lateness = self.window.max_lateness.max(lateness);
        self.window.overdue_ticks += u64::from(lateness >= period);
    }
    pub fn report(&mut self, now: Instant) -> Option<Performance> {
        let interval = now.saturating_duration_since(self.since?);
        if interval < REPORT_INTERVAL {
            return None;
        }
        let mut report = std::mem::take(&mut self.window);
        report.interval = interval;
        // Carry outstanding work into the next window, not its past samples.
        self.window.backlog = report.backlog;
        self.window.max_backlog = report.backlog;
        self.since = Some(now);
        Some(report)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reports_overload_and_recovery_without_counting_timer_jitter_as_a_lost_tick() {
        let now = Instant::now();
        let mut monitor = Monitor::default();
        assert!(monitor.report(now + Duration::from_secs(100)).is_none());
        monitor.batch(now, 12, 4);
        monitor.tick(
            Duration::from_millis(3),
            Duration::from_millis(30),
            Duration::from_millis(10),
        );
        monitor.tick(
            Duration::from_millis(2),
            Duration::from_micros(200),
            Duration::from_millis(10),
        );
        monitor.batch(now, 4, 0);
        assert!(monitor.report(now + Duration::from_secs(9)).is_none());
        let report = monitor.report(now + Duration::from_secs(10)).unwrap();
        assert_eq!(report.ticks, 2);
        assert_eq!(report.work, Duration::from_millis(5));
        assert_eq!(report.max_tick_work, Duration::from_millis(3));
        assert_eq!(report.max_lateness, Duration::from_millis(30));
        assert_eq!(report.overdue_ticks, 1);
        assert_eq!(report.catch_up_batches, 2);
        assert_eq!(report.max_backlog, 12);
        assert_eq!(report.backlog, 0);
        let next = monitor.report(now + Duration::from_secs(20)).unwrap();
        assert_eq!(next.ticks, 0);
        assert_eq!(next.max_lateness, Duration::ZERO);
        assert_eq!(next.max_backlog, 0);
    }
}
