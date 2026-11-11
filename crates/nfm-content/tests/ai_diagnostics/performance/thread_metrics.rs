//! Optional Linux task counters. Probes run outside the timed simulation step.
//! Fields follow `proc_pid_stat(5)`, `proc_pid_status(5)`, and schedstat's task ABI.
#[derive(Clone, Debug)]
pub(super) struct Counters {
    tid: u64,
    values: [u64; 9],
}
const NAMES: [&str; 9] = [
    "minor_faults",
    "major_faults",
    "user_ticks",
    "kernel_ticks",
    "runtime_ns",
    "runqueue_ns",
    "timeslices",
    "voluntary_switches",
    "involuntary_switches",
];
impl Counters {
    pub fn read() -> Option<Self> {
        #[cfg(target_os = "linux")]
        {
            Self::parse(
                &std::fs::read_to_string("/proc/thread-self/stat").ok()?,
                &std::fs::read_to_string("/proc/thread-self/schedstat").ok()?,
                &std::fs::read_to_string("/proc/thread-self/status").ok()?,
            )
        }
        #[cfg(not(target_os = "linux"))]
        {
            None
        }
    }
    #[cfg(any(target_os = "linux", test))]
    fn parse(stat: &str, sched: &str, status: &str) -> Option<Self> {
        // comm may contain spaces and parentheses; numeric fields follow its
        // final closing delimiter. Index zero below is stat field 3 (state).
        let (header, tail) = stat.rsplit_once(") ")?;
        let tid = header.split_whitespace().next()?.parse().ok()?;
        let fields: Vec<_> = tail.split_whitespace().collect();
        let number = |i: usize| fields.get(i)?.parse().ok();
        let sched: Vec<_> = sched
            .split_whitespace()
            .map(str::parse::<u64>)
            .collect::<Result<_, _>>()
            .ok()?;
        let status_number = |name: &str| {
            status
                .lines()
                .find_map(|line| line.strip_prefix(name))?
                .trim()
                .parse()
                .ok()
        };
        Some(Self {
            tid,
            values: [
                number(7)?,
                number(9)?,
                number(11)?,
                number(12)?,
                *sched.first()?,
                *sched.get(1)?,
                *sched.get(2)?,
                status_number("voluntary_ctxt_switches:")?,
                status_number("nonvoluntary_ctxt_switches:")?,
            ],
        })
    }
    pub fn since(&self, before: &Self) -> Option<Self> {
        (self.tid == before.tid).then(|| Self {
            tid: self.tid,
            values: std::array::from_fn(|i| self.values[i].saturating_sub(before.values[i])),
        })
    }
    pub fn fields(&self) -> String {
        NAMES
            .into_iter()
            .zip(self.values)
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

#[test]
fn linux_task_counters_handle_names_with_spaces_and_nested_parentheses() {
    let counters = Counters::parse(
        "123 (a worker (name)) R 0 0 0 0 0 0 5 0 2 0 7 3",
        "10000 2000 4",
        "Name:\ta worker\nvoluntary_ctxt_switches:\t6\nnonvoluntary_ctxt_switches:\t2\n",
    )
    .unwrap();
    assert_eq!(counters.tid, 123);
    assert_eq!(counters.values, [5, 2, 7, 3, 10000, 2000, 4, 6, 2]);
    assert!(Counters::parse("truncated", "", "").is_none());
    let mut later = counters.clone();
    later.values[0] += 2;
    assert_eq!(
        later.since(&counters).unwrap().values,
        [2, 0, 0, 0, 0, 0, 0, 0, 0]
    );
    later.tid = 124;
    assert!(later.since(&counters).is_none());
}
