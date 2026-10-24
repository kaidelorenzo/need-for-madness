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
    /// Nonempty server polls, combining both authority passes before yielding.
    pub single_tick_batches: u64,
    pub double_tick_batches: u64,
    pub larger_tick_batches: u64,
    pub max_ticks_per_batch: u32,
    pub max_backlog: u32,
    /// Unfinished, due ticks at the most recent observation.
    pub backlog: u32,
}
impl Performance {
    /// A tick exceeded its budget, a poll needed more than two ticks, or work
    /// remained due after polling. Small timer jitter and two-tick catches alone
    /// do not indicate degraded operation.
    #[must_use]
    pub fn is_degraded(&self, period: Duration) -> bool {
        self.max_tick_work >= period || self.larger_tick_batches != 0 || self.backlog != 0
    }
}
#[derive(Default)]
pub(super) struct Monitor {
    since: Option<Instant>,
    window: Performance,
    pending_ticks: u32,
}
impl Monitor {
    pub fn batch(&mut self, now: Instant, before: u32, after: u32) {
        self.since.get_or_insert(now);
        self.window.catch_up_batches += u64::from(before > 1);
        self.window.max_backlog = self.window.max_backlog.max(before).max(after);
        self.window.backlog = after;
    }
    pub fn tick(&mut self, work: Duration, lateness: Duration, period: Duration) {
        self.pending_ticks += 1;
        self.window.ticks += 1;
        self.window.work += work;
        self.window.max_tick_work = self.window.max_tick_work.max(work);
        self.window.lateness += lateness;
        self.window.max_lateness = self.window.max_lateness.max(lateness);
        self.window.overdue_ticks += u64::from(lateness >= period);
    }
    pub fn finish_poll(&mut self) {
        let ticks = std::mem::take(&mut self.pending_ticks);
        match ticks {
            0 => return,
            1 => self.window.single_tick_batches += 1,
            2 => self.window.double_tick_batches += 1,
            _ => self.window.larger_tick_batches += 1,
        }
        self.window.max_ticks_per_batch = self.window.max_ticks_per_batch.max(ticks);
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
    fn degradation_requires_excess_work_or_unfinished_backlog() {
        let period = Duration::from_secs_f64(1.0 / 120.0);
        let mut stats = Performance {
            max_tick_work: Duration::from_millis(1),
            overdue_ticks: 1,
            double_tick_batches: 1,
            max_ticks_per_batch: 2,
            max_backlog: 2,
            ..Performance::default()
        };
        assert!(
            !stats.is_degraded(period),
            "occasional doubles and timer jitter are healthy"
        );
        stats.max_tick_work = period;
        assert!(stats.is_degraded(period), "one tick exhausted its budget");
        stats.max_tick_work = Duration::ZERO;
        stats.larger_tick_batches = 1;
        assert!(
            stats.is_degraded(period),
            "three or more ticks executed before yielding"
        );
        stats.larger_tick_batches = 0;
        stats.backlog = 1;
        assert!(stats.is_degraded(period), "unfinished due work");
        stats.backlog = 0;
        assert!(
            !stats.is_degraded(period),
            "a recovered interval returns to debug logging"
        );
    }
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
    #[test]
    fn counts_nonempty_polls_and_combines_ticks_across_authority_passes() {
        let now = Instant::now();
        let mut monitor = Monitor::default();
        monitor.batch(now, 0, 0);
        monitor.finish_poll();
        for ticks in [1, 2, 16] {
            for _ in 0..ticks {
                monitor.tick(
                    Duration::from_millis(1),
                    Duration::ZERO,
                    Duration::from_millis(10),
                );
                // Per-pass backlog observations do not end the before-yield batch.
                monitor.batch(now, 1, 0);
            }
            monitor.finish_poll();
        }
        let report = monitor.report(now + Duration::from_secs(10)).unwrap();
        assert_eq!(report.ticks, 19);
        assert_eq!(report.single_tick_batches, 1);
        assert_eq!(report.double_tick_batches, 1);
        assert_eq!(report.larger_tick_batches, 1);
        assert_eq!(report.max_ticks_per_batch, 16);
        let next = monitor.report(now + Duration::from_secs(20)).unwrap();
        assert_eq!(next.single_tick_batches, 0);
        assert_eq!(next.double_tick_batches, 0);
        assert_eq!(next.larger_tick_batches, 0);
        assert_eq!(next.max_ticks_per_batch, 0);
    }
}
