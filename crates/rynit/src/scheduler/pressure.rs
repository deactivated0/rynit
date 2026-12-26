//! Event-driven startup concurrency control using kernel PSI stall counters.
//!
//! The manager samples only when a unit can be launched and at most once per
//! 100 ms. Unsupported or malformed PSI files leave the configured cap intact.

use std::fs::File;
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, OwnedFd};

const CPU: &str = "/proc/pressure/cpu";
const MEMORY: &str = "/proc/pressure/memory";
const SAMPLE_INTERVAL_NS: u64 = 100_000_000;
const MEDIUM_CPU: u16 = 2_000; // 20%
const HIGH_MEMORY_SOME: u16 = 1_000; // 10%
const HIGH_MEMORY_FULL: u16 = 100; // 1%

/// The sampling baseline and cap needed to keep the adaptive policy stable
/// across PID 1 exec. Monotonic time is stored as nanoseconds since boot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Snapshot {
    pub(crate) cpu_open: bool,
    pub(crate) memory_open: bool,
    pub(crate) previous_cpu: Option<u64>,
    pub(crate) previous_memory_some: Option<u64>,
    pub(crate) previous_memory_full: Option<u64>,
    pub(crate) sampled_monotonic_ns: u64,
    /// Zero until the policy has sampled its first eligible launch.
    pub(crate) current: u32,
    pub(crate) initialized: bool,
}

impl Snapshot {
    pub(crate) fn validate(self, maximum: u32) -> bool {
        if (!self.cpu_open && self.previous_cpu.is_some())
            || (!self.memory_open
                && (self.previous_memory_some.is_some() || self.previous_memory_full.is_some()))
        {
            return false;
        }
        if self.initialized {
            self.current >= 1 && self.current <= maximum
        } else {
            self.current == 0
        }
    }
}

pub(crate) struct Pressure {
    cpu: Option<File>,
    memory: Option<File>,
    previous_cpu: Option<u64>,
    previous_memory_some: Option<u64>,
    previous_memory_full: Option<u64>,
    sampled_monotonic_ns: u64,
    maximum: usize,
    current: usize,
}

impl Pressure {
    pub(crate) fn open(sampled_monotonic_ns: u64) -> Self {
        Self {
            cpu: File::open(CPU).ok(),
            memory: File::open(MEMORY).ok(),
            previous_cpu: None,
            previous_memory_some: None,
            previous_memory_full: None,
            sampled_monotonic_ns,
            maximum: 0,
            current: 0,
        }
    }

    pub(crate) fn snapshot(&self, now_ns: u64) -> Snapshot {
        Snapshot {
            cpu_open: self.cpu.is_some(),
            memory_open: self.memory.is_some(),
            previous_cpu: self.previous_cpu,
            previous_memory_some: self.previous_memory_some,
            previous_memory_full: self.previous_memory_full,
            sampled_monotonic_ns: self.sampled_monotonic_ns.min(now_ns),
            current: u32::try_from(self.current).unwrap_or(u32::MAX),
            initialized: self.maximum != 0,
        }
    }

    pub(crate) fn restore(
        snapshot: Snapshot,
        maximum: usize,
        cpu: Option<OwnedFd>,
        memory: Option<OwnedFd>,
    ) -> std::io::Result<Self> {
        if cpu.is_some() != snapshot.cpu_open
            || memory.is_some() != snapshot.memory_open
            || !snapshot.validate(u32::try_from(maximum).unwrap_or(u32::MAX))
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "adaptive pressure snapshot does not match its readers or job limit",
            ));
        }
        Ok(Self {
            cpu: cpu.map(File::from),
            memory: memory.map(File::from),
            previous_cpu: snapshot.previous_cpu,
            previous_memory_some: snapshot.previous_memory_some,
            previous_memory_full: snapshot.previous_memory_full,
            sampled_monotonic_ns: snapshot.sampled_monotonic_ns,
            maximum: if snapshot.initialized { maximum } else { 0 },
            current: snapshot.current as usize,
        })
    }

    pub(crate) fn cpu_fd(&self) -> Option<i32> {
        self.cpu.as_ref().map(AsRawFd::as_raw_fd)
    }

    pub(crate) fn memory_fd(&self) -> Option<i32> {
        self.memory.as_ref().map(AsRawFd::as_raw_fd)
    }

    pub(crate) fn limit(&mut self, maximum: usize, now_ns: u64) -> usize {
        if self.maximum != maximum {
            self.maximum = maximum;
            self.current = maximum;
            self.previous_cpu = read_totals(self.cpu.as_ref()).0;
            (self.previous_memory_some, self.previous_memory_full) =
                read_totals(self.memory.as_ref());
            self.sampled_monotonic_ns = now_ns;
            return self.current;
        }
        let elapsed_ns = now_ns.saturating_sub(self.sampled_monotonic_ns);
        if elapsed_ns < SAMPLE_INTERVAL_NS {
            return self.current;
        }
        let elapsed_us = elapsed_ns / 1_000;

        let (cpu, _) = read_totals(self.cpu.as_ref());
        let (memory_some, memory_full) = read_totals(self.memory.as_ref());
        let cpu_pressure = delta_percent(self.previous_cpu, cpu, elapsed_us);
        let memory_some_pressure =
            delta_percent(self.previous_memory_some, memory_some, elapsed_us);
        let memory_full_pressure =
            delta_percent(self.previous_memory_full, memory_full, elapsed_us);

        self.previous_cpu = cpu;
        self.previous_memory_some = memory_some;
        self.previous_memory_full = memory_full;
        self.sampled_monotonic_ns = now_ns;
        self.current = adaptive_limit(
            self.current,
            self.maximum,
            cpu_pressure,
            memory_some_pressure,
            memory_full_pressure,
        );
        self.current
    }
}

fn read_totals(file: Option<&File>) -> (Option<u64>, Option<u64>) {
    let Some(file) = file else {
        return (None, None);
    };
    let mut bytes = [MaybeUninit::uninit(); 256];
    match rustix::io::pread(file, &mut bytes[..], 0) {
        Ok((initialized, _)) => parse_totals(initialized),
        Err(_) => (None, None),
    }
}

fn parse_totals(bytes: &[u8]) -> (Option<u64>, Option<u64>) {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return (None, None);
    };
    let mut some = None;
    let mut full = None;
    for line in text.lines() {
        let mut fields = line.split_ascii_whitespace();
        let total = match fields.next() {
            Some("some") => &mut some,
            Some("full") => &mut full,
            _ => continue,
        };
        *total = fields
            .find_map(|field| field.strip_prefix("total="))
            .and_then(|value| value.parse().ok());
    }
    (some, full)
}

fn delta_percent(previous: Option<u64>, current: Option<u64>, elapsed_us: u64) -> Option<u16> {
    let delta = current?.checked_sub(previous?)?;
    let hundredths = (u128::from(delta) * 10_000 / u128::from(elapsed_us.max(1))).min(10_000);
    Some(hundredths as u16)
}

fn adaptive_limit(
    current: usize,
    maximum: usize,
    cpu: Option<u16>,
    memory_some: Option<u16>,
    memory_full: Option<u16>,
) -> usize {
    if maximum <= 1 {
        return maximum;
    }
    if memory_full.is_some_and(|value| value >= HIGH_MEMORY_FULL) {
        return 1;
    }
    if memory_some.is_some_and(|value| value >= HIGH_MEMORY_SOME) {
        return current.div_ceil(2).max(1);
    }
    if cpu.is_some_and(|value| value >= MEDIUM_CPU) {
        // CPU contention reduces useful parallelism, but dropping to a single
        // launch can extend the boot critical path. Keep two independent
        // launches eligible while memory pressure remains below its limits.
        // Memory PSI takes precedence above, and full stalls always cap at one.
        return current.div_ceil(2).max(2).min(maximum);
    }
    current.saturating_add(1).min(maximum)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn parses_kernel_psi_stall_counters() {
        let cpu = b"some avg10=20.50 avg60=1.00 avg300=0.00 total=42000\n";
        let memory = b"some avg10=0.00 avg60=0.00 avg300=0.00 total=0\nfull avg10=1.25 avg60=0.00 avg300=0.00 total=1234\n";
        assert_eq!(parse_totals(cpu).0, Some(42_000));
        assert_eq!(parse_totals(memory), (Some(0), Some(1_234)));
        assert_eq!(
            parse_totals(b"some total=bad\nfull total=42\n"),
            (None, Some(42))
        );
    }

    #[test]
    fn reads_psi_totals_from_the_initialized_file_prefix() {
        let path = std::env::temp_dir().join(format!(
            "rynit-pressure-{}-{}.txt",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&path, b"some total=42000\nfull total=1234\n").unwrap();
        let file = File::open(&path).unwrap();
        assert_eq!(read_totals(Some(&file)), (Some(42_000), Some(1_234)));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn converts_cumulative_stall_time_to_a_bounded_ratio() {
        assert_eq!(delta_percent(Some(100), Some(300), 1_000), Some(2_000));
        assert_eq!(delta_percent(Some(500), Some(300), 1_000), None);
        assert_eq!(delta_percent(None, Some(300), 1_000), None);
        assert_eq!(delta_percent(Some(0), Some(50_000), 1_000), Some(10_000));
    }

    #[test]
    fn pressure_reduces_and_recovery_gradually_restores_the_configured_cap() {
        assert_eq!(adaptive_limit(8, 8, Some(2_000), None, None), 4);
        assert_eq!(adaptive_limit(4, 8, Some(2_000), None, None), 2);
        assert_eq!(adaptive_limit(2, 8, Some(2_000), None, None), 2);
        assert_eq!(adaptive_limit(1, 8, Some(2_000), None, None), 2);
        assert_eq!(adaptive_limit(4, 8, Some(5_000), None, None), 2);
        assert_eq!(adaptive_limit(2, 8, Some(5_000), None, None), 2);
        assert_eq!(adaptive_limit(4, 8, None, None, Some(100)), 1);
        assert_eq!(adaptive_limit(4, 8, None, Some(1_000), None), 2);
        assert_eq!(adaptive_limit(2, 8, None, Some(1_000), None), 1);
        assert_eq!(adaptive_limit(2, 8, Some(5_000), Some(1_000), None), 1);
        assert_eq!(adaptive_limit(4, 8, Some(5_000), None, Some(100)), 1);
        assert_eq!(adaptive_limit(1, 8, None, None, None), 2);
        assert_eq!(adaptive_limit(7, 8, None, None, None), 8);
        assert_eq!(
            adaptive_limit(1, 1, Some(10_000), Some(10_000), Some(10_000)),
            1
        );
    }

    #[test]
    fn snapshot_validation_and_restore_preserve_the_effective_cap() {
        let snapshot = Snapshot {
            cpu_open: false,
            memory_open: false,
            previous_cpu: None,
            previous_memory_some: None,
            previous_memory_full: None,
            sampled_monotonic_ns: 42,
            current: 3,
            initialized: true,
        };
        assert!(snapshot.validate(8));
        assert!(!snapshot.validate(2));
        assert!(
            !Snapshot {
                cpu_open: false,
                previous_cpu: Some(10),
                ..snapshot
            }
            .validate(8)
        );

        let mut restored = Pressure::restore(snapshot, 8, None, None).unwrap();
        assert_eq!(restored.limit(8, 42 + SAMPLE_INTERVAL_NS - 1), 3);
        assert_eq!(restored.limit(8, 42 + SAMPLE_INTERVAL_NS), 4);
        assert_eq!(
            restored
                .snapshot(42 + SAMPLE_INTERVAL_NS)
                .sampled_monotonic_ns,
            42 + SAMPLE_INTERVAL_NS
        );
        assert!(Pressure::restore(snapshot, 8, None, None).is_ok());
        assert!(
            Pressure::restore(
                snapshot,
                8,
                Some(std::fs::File::open("/dev/null").unwrap().into()),
                None,
            )
            .is_err()
        );
    }
}
