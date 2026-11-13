//! Optional Linux task counters. Probes run outside the timed simulation step.
//! Fields follow `proc_pid_stat(5)`, `proc_pid_status(5)`, and schedstat's task ABI.
#[derive(Clone, Debug)]
pub(super) struct Counters {
    tid: u64,
    values: [u64; 9],
    cgroup: Option<[u64; 2]>,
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
            let mut counters = Self::parse(
                &std::fs::read_to_string("/proc/thread-self/stat").ok()?,
                &std::fs::read_to_string("/proc/thread-self/schedstat").ok()?,
                &std::fs::read_to_string("/proc/thread-self/status").ok()?,
            )?;
            counters.cgroup = std::fs::read_to_string("/sys/fs/cgroup/cpu.stat")
                .ok()
                .and_then(|s| parse_cgroup(&s));
            Some(counters)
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
            cgroup: None,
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
            cgroup: self
                .cgroup
                .zip(before.cgroup)
                .map(|(a, b)| [a[0].saturating_sub(b[0]), a[1].saturating_sub(b[1])]),
            values: std::array::from_fn(|i| self.values[i].saturating_sub(before.values[i])),
        })
    }
    pub fn fields(&self) -> String {
        let fields = NAMES
            .into_iter()
            .zip(self.values)
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join(" ");
        self.cgroup.map_or_else(
            || fields.clone(),
            |[periods, micros]| {
                format!("{fields} cgroup_nr_throttled={periods} cgroup_throttled_usec={micros}")
            },
        )
    }
}
fn parse_cgroup(value: &str) -> Option<[u64; 2]> {
    let field = |name| {
        value
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .and_then(|v| v.trim().parse().ok())
    };
    Some([field("nr_throttled ")?, field("throttled_usec ")?])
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

#[test]
fn quota_throttling_is_reported_as_group_wide_not_thread_cpu() {
    assert_eq!(
        parse_cgroup("nr_periods 100\nnr_throttled 3\nthrottled_usec 2500\n"),
        Some([3, 2500])
    );
    assert_eq!(parse_cgroup("usage_usec 42\n"), None);
}
