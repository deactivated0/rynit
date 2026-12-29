mod activation;
mod automount;
mod boot_config;
mod child;
mod control;
mod deadline_queue;
mod forking;
mod launch;
mod mount;
mod reexec;
mod socket;

use self::activation::Watch;
use self::boot_config::BootConfig;
use self::child::{LogRead, LogReader, Process};
use self::deadline_queue::DeadlineQueue;
use self::mount::MountTable;
use crate::config::{self, Graph, Kind, MAX_HOOK_COMMANDS, Restart};
use crate::{cgroup, ipc, linux, log_protocol::Cursor, logs::Logs, scheduler};
use rustix::event::epoll::{self, EventFlags as E};
use rustix::fd::{AsFd, BorrowedFd, OwnedFd};
use rustix::net::{self, RecvFlags};
use rustix::process::{self, Pid, Signal, WaitId, WaitIdOptions as W};
use rustix::time::{TimerfdClockId, TimerfdFlags, timerfd_create};
use std::cmp::Reverse;
#[cfg(feature = "epoll-diagnostics")]
use std::collections::BTreeMap;
use std::collections::{BTreeSet, BinaryHeap, HashMap, VecDeque};
use std::fs::File;
use std::io;
use std::num::NonZeroU64;
use std::os::fd::RawFd;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const _: () = assert!(MAX_HOOK_COMMANDS <= u8::MAX as usize);

fn try_vec_with_capacity<T>(capacity: usize) -> io::Result<Vec<T>> {
    let mut values = Vec::new();
    values
        .try_reserve_exact(capacity)
        .map_err(io::Error::other)?;
    Ok(values)
}

fn try_filled_vec<T: Clone>(len: usize, value: T) -> io::Result<Vec<T>> {
    let mut values = try_vec_with_capacity(len)?;
    values.resize(len, value);
    Ok(values)
}

fn try_clone_strings<'a>(
    values: impl ExactSizeIterator<Item = &'a String>,
) -> io::Result<Vec<String>> {
    let mut cloned = try_vec_with_capacity(values.len())?;
    for value in values {
        let mut string = String::new();
        string
            .try_reserve_exact(value.len())
            .map_err(io::Error::other)?;
        string.push_str(value);
        cloned.push(string);
    }
    Ok(cloned)
}

fn unregister_source(epoll_fd: &impl AsFd, fd: BorrowedFd<'_>) {
    // A cloned fd can keep the epoll item alive after the watched fd closes.
    let _ = epoll::delete(epoll_fd, fd);
}

const START_TIME_PRESENT: u8 = 1 << 0;
const READY_TIME_PRESENT: u8 = 1 << 1;
const RUNTIME_PRESENT: u8 = 1 << 2;

#[derive(Default)]
struct TimingData {
    start_at_ms: u64,
    ready_at_ms: u64,
    observed_runtime_us: u64,
    present: u8,
}

impl TimingData {
    fn start_at_ms(&self) -> Option<u64> {
        (self.present & START_TIME_PRESENT != 0).then_some(self.start_at_ms)
    }

    fn set_start_at_ms(&mut self, value: Option<u64>) {
        self.present = set_presence(self.present, START_TIME_PRESENT, value.is_some());
        self.start_at_ms = value.unwrap_or_default();
    }

    fn ready_at_ms(&self) -> Option<u64> {
        (self.present & READY_TIME_PRESENT != 0).then_some(self.ready_at_ms)
    }

    fn set_ready_at_ms(&mut self, value: Option<u64>) {
        self.present = set_presence(self.present, READY_TIME_PRESENT, value.is_some());
        self.ready_at_ms = value.unwrap_or_default();
    }

    fn observed_runtime_us(&self) -> Option<u64> {
        (self.present & RUNTIME_PRESENT != 0).then_some(self.observed_runtime_us)
    }

    fn set_observed_runtime_us(&mut self, value: Option<u64>) {
        self.present = set_presence(self.present, RUNTIME_PRESENT, value.is_some());
        self.observed_runtime_us = value.unwrap_or_default();
    }
}

fn set_presence(present: u8, bit: u8, value: bool) -> u8 {
    if value { present | bit } else { present & !bit }
}

fn monotonic_ns_from_anchor(started: Instant, started_ns: u64, at: Instant) -> u64 {
    let elapsed_ns = at
        .saturating_duration_since(started)
        .as_nanos()
        .min(u64::MAX as u128) as u64;
    started_ns.saturating_add(elapsed_ns).min(u64::MAX - 1)
}

const _: () = assert!(std::mem::size_of::<TimingData>() < 3 * std::mem::size_of::<Option<u64>>());

#[cfg(feature = "pgo-dump")]
// SAFETY: This is LLVM compiler-rt's zero-argument profile-dump C ABI. The
// symbol is linked only for explicitly instrumented `pgo-dump` builds; its
// call site runs from the ordinary event loop, not from a signal handler.
unsafe extern "C" {
    fn __llvm_profile_write_file() -> i32;
}

const SIGNAL: u64 = 0;
const TIMER: u64 = 1;
const LISTENER: u64 = 2;
const FIRST_SOURCE: u64 = 3;
const MAX_CLIENTS: usize = 32;
const MAX_RESTART_DELAY_MS: u64 = 900_000;
const WORK_BUDGET: usize = 32;

const SERVICE_DESIRED: u16 = 1 << 0;
const SERVICE_CONDITION_SKIPPED: u16 = 1 << 1;
const SERVICE_QUEUED: u16 = 1 << 2;
const SERVICE_START_POST_MAIN_READY: u16 = 1 << 3;
const SERVICE_START_POST_DONE: u16 = 1 << 4;
const SERVICE_START_POST_MAIN_EXITED: u16 = 1 << 5;
const SERVICE_STOP_POST_DONE: u16 = 1 << 6;
const SERVICE_STOP_POST_TIMED_OUT: u16 = 1 << 7;
const SERVICE_RESTART_AFTER_STOP: u16 = 1 << 8;
const SERVICE_ACTIVATION_PENDING: u16 = 1 << 9;
const SERVICE_START_SUCCEEDED: u16 = 1 << 10;
const SERVICE_STOP_TIMED_OUT: u16 = 1 << 11;
// This flag is runtime-only. The absolute timestamp is stored separately in
// the lifecycle handoff record and reconstructed on manager re-execution.
const SERVICE_START_TIMESTAMP_PRESENT: u16 = 1 << 12;
const SERVICE_DEADLINE_PRESENT: u16 = 1 << 13;
const SERVICE_RELOAD_DEADLINE_PRESENT: u16 = 1 << 14;
const SERVICE_HANDOFF_FLAGS: u16 = (1 << 11) - 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Inactive,
    Waiting,
    Starting,
    Active,
    Stopping,
    Cleaning,
    Backoff,
    Failed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ExitClass {
    Success,
    Signal,
    Timeout,
    Watchdog,
    #[default]
    Failure,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChildRole {
    Main,
    StartPre,
    StartPost,
    Stop,
    StopPost,
    Reload,
}

impl Phase {
    fn name(self) -> &'static str {
        let line = self.status_line();
        &line[..line.len() - 1]
    }

    fn status_line(self) -> &'static str {
        match self {
            Self::Inactive => "inactive\n",
            Self::Waiting => "waiting\n",
            Self::Starting => "starting\n",
            Self::Active => "active\n",
            Self::Stopping | Self::Cleaning => "stopping\n",
            Self::Backoff => "backoff\n",
            Self::Failed => "failed\n",
        }
    }
    fn terminal(self) -> bool {
        matches!(self, Self::Inactive | Self::Failed)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DependencyState {
    Unavailable,
    Blocking,
    Satisfied,
}

struct DependencyCounts {
    // The last state reflected in every dependent's counters.
    state: DependencyState,
    // The compiler and cache reader bound the graph to 4,096 units.
    blocking: u16,
    unavailable: u16,
}

struct Service {
    phase: Phase,
    flags: u16,
    process: Option<Process>,
    // Only Accept=yes services own queued sockets. Keep the common inactive
    // slot pointer-sized and allocate the FIFO when its first connection lands.
    // This trades a Box allocation on the first accepted queue for smaller
    // per-unit state; that Box is in addition to VecDeque's own storage.
    #[allow(clippy::box_collection)]
    socket_connections: Option<Box<VecDeque<OwnedFd>>>,
    // ExecStartPre, ExecStop, and ExecStopPost run in separate lifecycle
    // phases, so one sparse process slot covers all three hook roles.
    hook_process: Option<Box<Process>>,
    start_pre_group: Option<Box<cgroup::Group>>,
    // Hook indexes fit in one byte and retain the completed index value.
    start_pre_index: u8,
    start_pre_cleanup: Option<Box<PreStartCleanup>>,
    start_post_process: Option<Box<Process>>,
    start_post_index: u8,
    // These strings exist only while a start-post hook is draining or a
    // reload request is outstanding. Keep their common empty slots compact.
    start_post_main_result: Option<Box<str>>,
    stop_index: u8,
    stop_state: StopState,
    stop_exec_cleanup: Option<Box<Cleanup>>,
    stop_post_index: u8,
    reload_process: Option<Box<Process>>,
    reload_result: Option<(u8, Box<str>)>,
    reload_deadline_monotonic_ns: u64,
    watch: Option<NonZeroU64>,
    cleanup: Option<Box<Cleanup>>,
    deadline_monotonic_ns: u64,
    start_monotonic_ns: u64,
    timings: TimingData,
    retries: u8,
    restarts: u32,
    failure: Option<Box<str>>,
    exit_class: ExitClass,
}

impl Service {
    #[inline]
    fn flag(&self, flag: u16) -> bool {
        self.flags & flag != 0
    }

    #[inline]
    fn set_flag(&mut self, flag: u16, value: bool) {
        if value {
            self.flags |= flag;
        } else {
            self.flags &= !flag;
        }
    }

    #[inline]
    fn take_flag(&mut self, flag: u16) -> bool {
        let value = self.flag(flag);
        self.flags &= !flag;
        value
    }

    fn start_timestamp(&self) -> Option<u64> {
        self.flag(SERVICE_START_TIMESTAMP_PRESENT)
            .then_some(self.start_monotonic_ns)
    }

    fn set_start_timestamp(&mut self, value: Option<u64>) {
        debug_assert_ne!(value, Some(u64::MAX));
        self.set_flag(SERVICE_START_TIMESTAMP_PRESENT, value.is_some());
        self.start_monotonic_ns = value.unwrap_or_default();
    }

    fn deadline_timestamp(&self) -> Option<u64> {
        self.flag(SERVICE_DEADLINE_PRESENT)
            .then_some(self.deadline_monotonic_ns)
    }

    fn set_deadline_timestamp(&mut self, value: Option<u64>) {
        debug_assert_ne!(value, Some(u64::MAX));
        self.set_flag(SERVICE_DEADLINE_PRESENT, value.is_some());
        self.deadline_monotonic_ns = value.unwrap_or_default();
    }

    fn take_deadline_timestamp(&mut self) -> Option<u64> {
        let value = self.deadline_timestamp();
        self.set_deadline_timestamp(None);
        value
    }

    fn reload_deadline_timestamp(&self) -> Option<u64> {
        self.flag(SERVICE_RELOAD_DEADLINE_PRESENT)
            .then_some(self.reload_deadline_monotonic_ns)
    }

    fn set_reload_deadline_timestamp(&mut self, value: Option<u64>) {
        debug_assert_ne!(value, Some(u64::MAX));
        self.set_flag(SERVICE_RELOAD_DEADLINE_PRESENT, value.is_some());
        self.reload_deadline_monotonic_ns = value.unwrap_or_default();
    }

    fn take_reload_deadline_timestamp(&mut self) -> Option<u64> {
        let value = self.reload_deadline_timestamp();
        self.set_reload_deadline_timestamp(None);
        value
    }

    fn take_failure(&mut self) -> Option<String> {
        self.failure.take().map(String::from)
    }

    fn set_failure(&mut self, failure: Option<String>) {
        self.failure = failure.map(String::into_boxed_str);
    }

    fn store_failure(&mut self, failure: String) {
        self.failure = Some(failure.into_boxed_str());
    }

    fn start_at_ms(&self) -> Option<u64> {
        self.timings.start_at_ms()
    }

    fn set_start_at_ms(&mut self, value: Option<u64>) {
        self.timings.set_start_at_ms(value);
    }

    fn ready_at_ms(&self) -> Option<u64> {
        self.timings.ready_at_ms()
    }

    fn set_ready_at_ms(&mut self, value: Option<u64>) {
        self.timings.set_ready_at_ms(value);
    }

    fn observed_runtime_us(&self) -> Option<u64> {
        self.timings.observed_runtime_us()
    }

    fn set_observed_runtime_us(&mut self, value: Option<u64>) {
        self.timings.set_observed_runtime_us(value);
    }

    fn accepted_connection_count(&self) -> usize {
        self.socket_connections
            .as_ref()
            .map_or(0, |queue| queue.len())
    }

    fn has_accepted_connections(&self) -> bool {
        self.accepted_connection_count() != 0
    }

    fn accepted_connections(&self) -> impl Iterator<Item = &OwnedFd> {
        self.socket_connections
            .iter()
            .flat_map(|queue| queue.iter())
    }

    fn queue_accepted_connection(&mut self, connection: OwnedFd) {
        self.socket_connections
            .get_or_insert_with(|| Box::new(VecDeque::new()))
            .push_back(connection);
    }

    fn take_accepted_connection(&mut self) -> Option<OwnedFd> {
        self.socket_connections
            .as_mut()
            .and_then(|queue| queue.pop_front())
    }

    fn clear_accepted_connections(&mut self) {
        self.socket_connections = None;
    }

    fn dependency_state(&self) -> DependencyState {
        if self.phase.terminal() {
            if self.flag(SERVICE_CONDITION_SKIPPED) || self.flag(SERVICE_START_SUCCEEDED) {
                DependencyState::Satisfied
            } else {
                DependencyState::Unavailable
            }
        } else if self.flag(SERVICE_DESIRED) && self.phase != Phase::Active {
            DependencyState::Blocking
        } else {
            DependencyState::Satisfied
        }
    }
}

impl Default for Service {
    fn default() -> Self {
        Self {
            phase: Phase::Inactive,
            flags: 0,
            process: None,
            socket_connections: None,
            hook_process: None,
            start_pre_group: None,
            start_pre_index: 0,
            start_pre_cleanup: None,
            start_post_process: None,
            start_post_index: 0,
            start_post_main_result: None,
            stop_index: 0,
            stop_state: StopState::Idle,
            stop_exec_cleanup: None,
            stop_post_index: 0,
            reload_process: None,
            reload_result: None,
            reload_deadline_monotonic_ns: 0,
            watch: None,
            cleanup: None,
            deadline_monotonic_ns: 0,
            start_monotonic_ns: 0,
            timings: TimingData::default(),
            retries: 0,
            restarts: 0,
            failure: None,
            exit_class: ExitClass::Failure,
        }
    }
}

fn kill_tracked_forced_shutdown(state: &Service) {
    for child in [
        state.process.as_ref(),
        state.hook_process.as_deref(),
        state.start_post_process.as_deref(),
        state.reload_process.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        child.signal(Signal::KILL);
    }
    if let Some(group) = &state.start_pre_group {
        let _ = group.kill();
    }
    if let Some(cleanup) = &state.start_pre_cleanup {
        let _ = cleanup.group.kill();
    }
    if let Some(cleanup) = &state.cleanup {
        let _ = cleanup.group.kill();
    }
    if let Some(cleanup) = &state.stop_exec_cleanup {
        let _ = cleanup.group.kill();
    }
}

struct Cleanup {
    token: u64,
    group: cgroup::Group,
    result: Option<String>,
    stopped: bool,
    stop_post: bool,
}

struct StopRun {
    result: Option<String>,
    hooks_done: bool,
    main_exited: bool,
}

struct StopPostRun {
    result: Option<String>,
    stopped: bool,
}

#[repr(u8)]
// ExecStop and ExecStopPost run in separate phases, so retain only one inline
// hook-result slot for each service.
enum StopState {
    Idle,
    Exec(StopRun),
    Post(StopPostRun),
}

impl StopState {
    fn is_idle(&self) -> bool {
        matches!(self, Self::Idle)
    }

    fn is_exec(&self) -> bool {
        matches!(self, Self::Exec(_))
    }

    fn is_post(&self) -> bool {
        matches!(self, Self::Post(_))
    }

    fn exec(&self) -> Option<&StopRun> {
        match self {
            Self::Exec(run) => Some(run),
            Self::Idle | Self::Post(_) => None,
        }
    }

    fn exec_mut(&mut self) -> Option<&mut StopRun> {
        match self {
            Self::Exec(run) => Some(run),
            Self::Idle | Self::Post(_) => None,
        }
    }

    fn post_mut(&mut self) -> Option<&mut StopPostRun> {
        match self {
            Self::Post(run) => Some(run),
            Self::Idle | Self::Exec(_) => None,
        }
    }

    fn take_post(&mut self) -> Option<StopPostRun> {
        match std::mem::replace(self, Self::Idle) {
            Self::Post(run) => Some(run),
            other => {
                *self = other;
                None
            }
        }
    }
}

#[cfg(target_pointer_width = "64")]
const _: () = assert!(std::mem::size_of::<StopState>() == 40);

struct PreStartCleanup {
    token: u64,
    group: cgroup::Group,
    result: Option<String>,
    stopped: bool,
}

#[derive(Clone, Copy)]
enum Action {
    Exit,
    Poweroff,
    Reboot,
    Halt,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Goal {
    Start,
    Stop,
    Reload,
    Isolate,
}

struct Isolation {
    target: usize,
    keep: Vec<bool>,
    pending: usize,
}

struct Client {
    fd: OwnedFd,
    deadline_monotonic_ns: u64,
    goal: Option<(usize, Goal)>,
    start_accepted: bool,
}

enum Source {
    Log(LogReader),
    Exec(launch::Status),
    Notify(OwnedFd, usize),
    Client(Client),
    LogWaiter(OwnedFd, Cursor),
    Cgroup(File, usize),
    Activation(Box<Watch>, usize),
}

enum SourceEvent {
    Missing,
    Log(LogRead),
    ExecComplete(usize, io::Result<()>),
    NotifyExec(usize),
    NotifyMessage(usize, [u8; 32], usize),
    Cgroup(usize),
    Activation(usize),
    Client,
    LogWaiter,
    Ignore,
}

#[cfg(feature = "epoll-diagnostics")]
#[derive(Clone, Copy, Default)]
struct EpollEventCount {
    count: u64,
    flags_or: u32,
    last_flags: u32,
    kind: &'static str,
    unit: Option<usize>,
}

#[cfg(feature = "epoll-diagnostics")]
#[derive(Default)]
struct EpollDiagnostics {
    waits: u64,
    nonblocking_waits: u64,
    empty_returns: u64,
    returned_events: u64,
    sources: BTreeMap<u64, EpollEventCount>,
}

#[cfg(feature = "epoll-diagnostics")]
impl EpollDiagnostics {
    fn record_wait(&mut self, nonblocking: bool, event_count: usize) {
        self.waits += 1;
        self.nonblocking_waits += u64::from(nonblocking);
        self.empty_returns += u64::from(event_count == 0);
        self.returned_events += event_count as u64;
    }

    fn record_event(&mut self, token: u64, kind: &'static str, unit: Option<usize>, flags: u32) {
        let entry = self.sources.entry(token).or_insert(EpollEventCount {
            kind,
            unit,
            ..EpollEventCount::default()
        });
        entry.count += 1;
        entry.flags_or |= flags;
        entry.last_flags = flags;
    }

    fn report(&self, graph: &Graph, elapsed_ms: u64) {
        eprintln!(
            "RYNIT_EPOLL_DIAGNOSTIC elapsed_ms={elapsed_ms} waits={} nonblocking_waits={} empty_returns={} returned_events={} distinct_sources={}",
            self.waits,
            self.nonblocking_waits,
            self.empty_returns,
            self.returned_events,
            self.sources.len(),
        );
        let mut sources: Vec<_> = self
            .sources
            .iter()
            .map(|(&token, &count)| (token, count))
            .collect();
        sources.sort_unstable_by_key(|(token, count)| (std::cmp::Reverse(count.count), *token));
        for (token, count) in sources.into_iter().take(16) {
            let unit = count
                .unit
                .and_then(|id| graph.units.get(id))
                .map_or("-", |unit| unit.name.as_str());
            eprintln!(
                "RYNIT_EPOLL_SOURCE token={token} kind={} unit={unit} count={} flags_or=0x{:x} last_flags=0x{:x}",
                count.kind, count.count, count.flags_or, count.last_flags,
            );
        }
    }
}

impl Source {
    fn fd(&self) -> BorrowedFd<'_> {
        match self {
            Self::Log(reader) => reader.fd.as_fd(),
            Self::Exec(status) => status.fd.as_fd(),
            Self::Notify(fd, _) | Self::LogWaiter(fd, _) => fd.as_fd(),
            Self::Client(client) => client.fd.as_fd(),
            Self::Cgroup(file, _) => file.as_fd(),
            Self::Activation(watch, _) => watch.fd(),
        }
    }
}

pub struct Options {
    pub user: bool,
    pub config: Vec<PathBuf>,
    pub target: Option<String>,
    pub jobs: scheduler::JobLimit,
    pub storage_jobs: Option<usize>,
    pub cpus: usize,
    pub policy: scheduler::Policy,
    pub concurrency: scheduler::Concurrency,
    pub learn: bool,
    pub native_fstab: bool,
    pub native_crypttab: bool,
    pub compiled_graph: bool,
    pub async_launch: bool,
    pub handoff_fd: Option<RawFd>,
    pub reexec_client_fd: Option<RawFd>,
    pub config_fd: Option<OwnedFd>,
    pub rollback_notice: bool,
    pub fail_restore: bool,
    pub started: Instant,
}

struct BootSamples {
    selected: Vec<bool>,
    durations: Vec<u64>,
}

struct Manager {
    system: bool,
    uid: u32,
    config_dirs: Vec<PathBuf>,
    compiled_graph: bool,
    native_fstab: bool,
    native_crypttab: bool,
    async_launch: bool,
    graph: Graph,
    masked_units: Vec<u64>,
    states: Vec<Service>,
    dependencies: Vec<DependencyCounts>,
    // Activation is event-loop serialized. Reusing these scratch buffers keeps
    // socket, mount, and restart activation from allocating one graph-sized
    // visited bitmap and traversal vectors on every activation request.
    activation_seen: Vec<bool>,
    activation_selected: Vec<usize>,
    // Reused by hard-dependency loss propagation. Length frames make nested
    // socket-stop propagation preserve the caller's pending DFS siblings. It
    // stays allocation-free on successful boots and retains its first-use
    // capacity across later failure and restart events.
    loss_stack: Vec<usize>,
    target: usize,
    isolation: Option<Isolation>,
    boot_config: BootConfig,
    boot_wants: Vec<String>,
    boot_wants_from_config: bool,
    init_ms: u64,
    boot_result: Option<bool>,
    schedule_context: scheduler::Context,
    boot_priorities: Option<scheduler::Priorities>,
    boot_samples: Option<BootSamples>,
    started: Instant,
    // Kept alongside the Instant anchor so per-unit start timestamps use one
    // monotonic clock mapping without storing a 16-byte Option<Instant>.
    started_monotonic_ns: u64,
    jobs: usize,
    job_policy: &'static str,
    concurrency: scheduler::Concurrency,
    effective_jobs: usize,
    minimum_jobs: usize,
    pressure: Option<scheduler::pressure::Pressure>,
    starting: usize,
    storage_jobs: Option<usize>,
    starting_storage: usize,
    ready: BinaryHeap<(u64, Reverse<usize>)>,
    storage_ready: BinaryHeap<(u64, Reverse<usize>)>,
    deadlines: DeadlineQueue,
    reload_deadlines: DeadlineQueue,
    pids: HashMap<Pid, (usize, ChildRole)>,
    mounts: MountTable,
    pending_unmounts: BTreeSet<usize>,
    unmounts_running: usize,
    automount_expirations: usize,
    cgroup_root: Option<PathBuf>,
    epoll: OwnedFd,
    signal: OwnedFd,
    timer: OwnedFd,
    // Absolute monotonic deadline currently installed in timerfd; MAX means disarmed.
    armed_monotonic_ns: u64,
    listener: OwnedFd,
    listener_backoff: control::ListenerBackoff,
    _lock: File,
    _control_path: SocketPath,
    sources: HashMap<u64, Source>,
    clients: BTreeSet<(u64, u64)>,
    log_waiters: BTreeSet<u64>,
    notified_log_seq: u64,
    next_token: u64,
    reap_more: bool,
    shutdown: Option<(Action, u64)>,
    shutdown_dirty: bool,
    shutdown_scheduler: bool,
    shutdown_pending: usize,
    shutdown_blockers: Vec<usize>,
    shutdown_ready: Vec<usize>,
    shutdown_queued: Vec<bool>,
    reexec_fatal: Option<String>,
    logs: Logs,
}

fn mask_index(graph: &Graph, masked: &BTreeSet<String>) -> io::Result<Vec<u64>> {
    let mut index = try_vec_with_capacity(graph.units.len().div_ceil(u64::BITS as usize))?;
    for name in masked {
        if let Some(id) = graph.lookup(name) {
            set_mask_bit(&mut index, id, true);
        }
    }
    Ok(index)
}

fn set_mask_bit(index: &mut Vec<u64>, id: usize, masked: bool) {
    let word_index = id / u64::BITS as usize;
    let bit = 1u64 << (id % u64::BITS as usize);
    if masked {
        if word_index >= index.len() {
            index.resize(word_index + 1, 0);
        }
        index[word_index] |= bit;
    } else if let Some(word) = index.get_mut(word_index) {
        *word &= !bit;
        while index.last() == Some(&0) {
            index.pop();
        }
    }
}

struct SocketPath(PathBuf);
impl Drop for SocketPath {
    fn drop(&mut self) {
        if !RESTORING.get() {
            let _ = std::fs::remove_file(&self.0);
        }
    }
}

pub fn run(options: Options) -> io::Result<()> {
    run_with_recovery(options, &mut None)
}

thread_local! {
    // Restore temporarily borrows external resources from the previous image.
    // Only the committed manager may tear them down.
    static RESTORING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub fn run_with_recovery(
    options: Options,
    recovery: &mut Option<crate::reexec::RollbackInfo>,
) -> io::Result<()> {
    RESTORING.set(options.handoff_fd.is_some());
    let rollback_notice = options.rollback_notice;
    let fail_restore = options.fail_restore;
    let system = !options.user;
    let uid = process::geteuid().as_raw();
    if system && (std::process::id() != 1 || uid != 0) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the system manager must run as root PID 1",
        ));
    }
    if !system && (options.handoff_fd.is_some() || options.reexec_client_fd.is_some()) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "manager handoff is available only to the system PID 1",
        ));
    }
    let handoff = match (options.handoff_fd, options.reexec_client_fd) {
        (Some(handoff_fd), Some(client_fd)) => {
            Some(reexec::HandoffInput::load(handoff_fd, client_fd)?)
        }
        (None, None) => None,
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "manager handoff requires both inherited descriptors",
            ));
        }
    };
    if system && handoff.is_none() {
        linux::early_mounts()?;
    }
    if !system {
        process::set_child_subreaper(Pid::from_raw(1))?;
    }
    let boot_wants_from_config = options.target.is_none() || !system;
    let native_fstab = system && options.native_fstab;
    let native_crypttab = system && options.native_crypttab;
    let (graph, boot_config, boot_wants) = if let Some(fd) = options.config_fd {
        if handoff.is_none() {
            return Err(io::Error::other("unexpected running configuration"));
        }
        let bytes = crate::reexec::read_sealed_memfd(fd.as_fd())?;
        let (graph, boot, wants) = crate::config::cache::decode_running(&bytes)?;
        (graph, BootConfig::parse(&boot)?, wants)
    } else {
        let boot = BootConfig::load(system, uid)?;
        let wants = if boot_wants_from_config {
            try_clone_strings(boot.enabled.iter())?
        } else {
            Vec::new()
        };
        let graph = load_graph(
            &options.config,
            uid,
            native_fstab,
            native_crypttab,
            options.compiled_graph && system,
        )?;
        (graph, boot, wants)
    };
    let target_name = if let Some(handoff) = &handoff {
        let saved_target = usize::try_from(handoff.snapshot.manifest.target)
            .map_err(|_| io::Error::other("handoff target index is invalid"))?;
        graph
            .units
            .get(saved_target)
            .filter(|unit| unit.kind == Kind::Target)
            .map(|unit| unit.name.clone())
            .ok_or_else(|| io::Error::other("saved handoff target is missing"))?
    } else {
        options
            .target
            .as_deref()
            .or(boot_config.default_target.as_deref())
            .unwrap_or("default.target")
            .to_owned()
    };
    let graph = if handoff.is_some() {
        graph
    } else {
        graph.with_enabled_units(&target_name, &boot_wants)?
    };
    let target = graph
        .lookup(&target_name)
        .filter(|&id| graph.units[id].kind == Kind::Target)
        .ok_or_else(|| io::Error::other(format!("boot target {target_name} is missing")))?;
    if handoff
        .as_ref()
        .is_some_and(|input| input.snapshot.manifest.target as usize != target)
    {
        return Err(io::Error::other(
            "restored target index changed while rebuilding the service graph",
        ));
    }
    if handoff.is_none() && boot_config.masked.contains(&target_name) {
        return Err(io::Error::other("the boot target is masked"));
    }
    let (jobs, job_policy) = options.jobs.resolve(options.cpus);
    let pressure = if handoff.is_some() {
        None
    } else {
        (options.concurrency == scheduler::Concurrency::Adaptive)
            .then(|| scheduler::pressure::Pressure::open(reexec::monotonic_ns()))
    };
    let storage_jobs = options.storage_jobs.map(|limit| limit.clamp(1, jobs));
    let storage_limited = storage_jobs.is_some();
    let schedule_context = scheduler::Context {
        target: target_name,
        cpus: options.cpus,
        jobs,
        storage_jobs,
    };
    let adaptive = options.policy == scheduler::Policy::Adaptive;
    let boot_samples = if handoff.is_none() && (options.learn || adaptive) {
        Some(BootSamples {
            selected: scheduler::try_boot_units(&graph, target)?,
            durations: try_filled_vec(graph.units.len(), 0)?,
        })
    } else {
        None
    };
    let boot_priorities = boot_samples
        .as_ref()
        .filter(|_| adaptive)
        .and_then(|samples| {
            match scheduler::priorities_for_selection(
                &graph,
                &samples.selected,
                &schedule_context,
                options.user,
            ) {
                Ok(priorities) => priorities,
                Err(err) => {
                    eprintln!("rynit: scheduling profile ignored ({err})");
                    None
                }
            }
        });
    let cgroup_root = if system {
        match cgroup::initialize() {
            Ok(root) => Some(root),
            Err(err) => {
                eprintln!("rynit: cgroups unavailable, using process groups: {err}");
                None
            }
        }
    } else {
        None
    };
    let (
        epoll,
        signal,
        timer,
        listener,
        lock,
        path,
        restored_snapshot,
        reexec_client,
        reexec_runtime,
    ) = if let Some(handoff) = handoff {
        let reexec::HandoffInput {
            snapshot,
            descriptors,
        } = handoff;
        let path = SocketPath(ipc::runtime_dir(false)?.join("control"));
        (
            descriptors.epoll,
            descriptors.signal,
            descriptors.timer,
            descriptors.listener,
            descriptors.lock,
            path,
            Some(snapshot),
            Some(descriptors.client),
            descriptors.runtime,
        )
    } else {
        let signal = linux::signal_fd()?;
        let epoll = epoll::create(epoll::CreateFlags::CLOEXEC)?;
        let timer = timerfd_create(
            TimerfdClockId::Monotonic,
            TimerfdFlags::CLOEXEC | TimerfdFlags::NONBLOCK,
        )?;
        let (listener, lock, path) = control::bind(!system, uid)?;
        linux::watch(&epoll, &signal, SIGNAL, E::IN)?;
        linux::watch(&epoll, &timer, TIMER, E::IN)?;
        linux::watch(&epoll, &listener, LISTENER, E::IN)?;
        (
            epoll,
            signal,
            timer,
            listener,
            lock,
            path,
            None,
            None,
            Vec::new(),
        )
    };
    // A re-executed manager may inherit a listener that was temporarily
    // disarmed after descriptor exhaustion. Start the new event loop with
    // control admission armed; it will back off again if the table is still
    // full.
    epoll::modify(
        &epoll,
        &listener,
        epoll::EventData::new_u64(LISTENER),
        E::IN,
    )?;
    let count = graph.units.len();
    // Size hot runtime indexes from their possible producers so the initial
    // service burst does not repeatedly allocate and rehash. Storage queue
    // capacity stays zero unless the administrator enabled storage throttling.
    let mut process_capacity = 0;
    let mut source_capacity = MAX_CLIENTS;
    let mut storage_capacity = 0;
    let mut mount_capacity = 0;
    for unit in &graph.units {
        let can_spawn = unit.kind.is_service() || unit.kind.is_storage_job();
        process_capacity += usize::from(can_spawn);
        mount_capacity += usize::from(unit.kind.is_storage_job());
        source_capacity +=
            source_capacity_for_unit(unit, options.async_launch, system && cgroup_root.is_some());
        storage_capacity +=
            usize::from(storage_limited && (unit.storage_startup || unit.kind.is_storage_job()));
    }
    let masked_units = mask_index(&graph, &boot_config.masked)?;
    let mut dependencies = try_vec_with_capacity(count)?;
    dependencies.extend(graph.requires.iter().map(|requires| DependencyCounts {
        state: DependencyState::Unavailable,
        blocking: 0,
        unavailable: requires.len() as u16,
    }));
    let mut states = try_vec_with_capacity(count)?;
    states.resize_with(count, Service::default);
    let activation_seen = try_filled_vec(count, false)?;
    let mut ready = BinaryHeap::new();
    ready.try_reserve(count).map_err(io::Error::other)?;
    let mut storage_ready = BinaryHeap::new();
    storage_ready
        .try_reserve(storage_capacity)
        .map_err(io::Error::other)?;
    let mut pids = HashMap::new();
    pids.try_reserve(process_capacity)
        .map_err(io::Error::other)?;
    let mut sources = HashMap::new();
    sources
        .try_reserve(source_capacity)
        .map_err(io::Error::other)?;
    let mounts = MountTable::try_with_capacity(mount_capacity)?;
    let started_now = Instant::now();
    let started_elapsed_ns = started_now
        .saturating_duration_since(options.started)
        .as_nanos()
        .min(u64::MAX as u128) as u64;
    let started_monotonic_ns = reexec::monotonic_ns()
        .saturating_sub(started_elapsed_ns)
        .min(u64::MAX - 1);
    let mut mgr = Manager {
        dependencies,
        graph,
        masked_units,
        states,
        activation_seen,
        activation_selected: Vec::new(),
        loss_stack: Vec::new(),
        target,
        isolation: None,
        boot_config,
        boot_wants,
        boot_wants_from_config,
        boot_result: None,
        schedule_context,
        boot_priorities,
        boot_samples,
        init_ms: options.started.elapsed().as_millis() as u64,
        started: options.started,
        started_monotonic_ns,
        jobs,
        job_policy,
        concurrency: options.concurrency,
        effective_jobs: jobs,
        minimum_jobs: jobs,
        pressure,
        ready,
        storage_ready,
        starting: 0,
        storage_jobs,
        starting_storage: 0,
        system,
        uid,
        config_dirs: options.config,
        compiled_graph: options.compiled_graph && system,
        native_fstab,
        native_crypttab,
        async_launch: options.async_launch,
        cgroup_root,
        deadlines: DeadlineQueue::new(count)?,
        reload_deadlines: DeadlineQueue::new(count)?,
        pids,
        mounts,
        pending_unmounts: BTreeSet::new(),
        unmounts_running: 0,
        automount_expirations: 0,
        epoll,
        signal,
        timer,
        armed_monotonic_ns: u64::MAX,
        listener,
        listener_backoff: control::ListenerBackoff::default(),
        _control_path: path,
        _lock: lock,
        sources,
        clients: BTreeSet::new(),
        log_waiters: BTreeSet::new(),
        notified_log_seq: 0,
        next_token: FIRST_SOURCE,
        reap_more: false,
        shutdown: None,
        shutdown_dirty: false,
        shutdown_scheduler: false,
        shutdown_pending: 0,
        shutdown_blockers: Vec::new(),
        shutdown_ready: Vec::new(),
        shutdown_queued: Vec::new(),
        reexec_fatal: None,
        logs: Logs::new(),
    };
    if let Some(snapshot) = restored_snapshot {
        let client = reexec_client
            .ok_or_else(|| io::Error::other("handoff control client descriptor is missing"))?;
        #[cfg(feature = "vm-reexec-test")]
        let late_fault = fail_restore
            && std::fs::read_to_string("/proc/cmdline")?
                .split_ascii_whitespace()
                .any(|arg| arg == "rynit.vm-reexec-late=1");
        #[cfg(feature = "vm-reexec-test")]
        if fail_restore && !late_fault {
            // This fault injection deliberately drops every inherited runtime
            // descriptor after handoff decoding. The parent executable must
            // restore the original descriptor numbers from its sealed backup.
            drop(client);
            drop(reexec_runtime);
            drop(snapshot);
            drop(mgr);
            return Err(io::Error::other(
                "VM-injected manager restore failure after descriptor adoption",
            ));
        }
        #[cfg(not(feature = "vm-reexec-test"))]
        let _ = fail_restore;
        let client =
            mgr.restore_supported_state(snapshot, client, reexec_runtime, rollback_notice)?;
        #[cfg(debug_assertions)]
        mgr.audit_descriptor_manifest()?;
        #[cfg(feature = "vm-reexec-test")]
        if late_fault {
            return Err(io::Error::other(
                "VM-injected manager restore failure before commit",
            ));
        }
        RESTORING.set(false);
        if rollback_notice {
            // A process can exit after preflight but before the replacement
            // image validates the handoff. The replacement rejects that stale
            // state; once the previous image is restored, reap the already
            // exited child before replying to the request.
            mgr.reap();
        }
        drop(recovery.take());
        if rollback_notice {
            ipc::respond(
                client,
                1,
                "replacement restore failed; previous manager restored\n",
            );
        } else {
            ipc::respond(client, 0, "");
        }
    } else {
        #[cfg(not(feature = "vm-reexec-test"))]
        let _ = fail_restore;
        #[cfg(debug_assertions)]
        mgr.audit_descriptor_manifest()?;
        mgr.activate(target);
    }
    mgr.event_loop()
}

fn load_graph(
    dirs: &[PathBuf],
    uid: u32,
    native_fstab: bool,
    native_crypttab: bool,
    compiled: bool,
) -> io::Result<Graph> {
    let storage = crate::config::StorageSources {
        fstab: native_fstab.then(|| Path::new(crate::fstab::PATH)),
        crypttab: native_crypttab.then(|| Path::new(crate::crypttab::PATH)),
    };
    if compiled {
        match crate::config::cache::load(dirs, uid, storage, Path::new(crate::config::cache::PATH))
        {
            Ok(graph) => {
                eprintln!("RYNIT_GRAPH_SOURCE compiled");
                return Ok(graph);
            }
            Err(err) => eprintln!("rynit: compiled graph ignored ({err})"),
        }
    }
    Graph::load_with_storage(dirs, uid, storage)
}

fn source_capacity_for_unit(unit: &config::Unit, async_launch: bool, cgroups: bool) -> usize {
    let mut capacity = usize::from(unit.activation.is_some());
    if unit.kind.is_service() {
        // A regular service may have independent stdout and stderr readers,
        // a notify socket, and an exec-status pipe. Hooks run beside the main
        // process at most one at a time, adding two more log readers.
        let has_hooks = !unit.start_pre.is_empty()
            || !unit.start_post.is_empty()
            || !unit.reload_command.is_empty()
            || !unit.stop_command.is_empty()
            || !unit.stop_post.is_empty();
        let log_readers = unit.output.log_streams(false);
        capacity += log_readers;
        capacity += usize::from(unit.kind == config::Kind::Notify);
        capacity += usize::from(
            unit.kind == config::Kind::Exec
                || has_hooks
                || async_launch && unit.kind != config::Kind::Simple,
        );
        capacity += log_readers * usize::from(has_hooks);
        capacity += usize::from(cgroups);
    } else if unit.kind.is_storage_job() {
        // Storage workers have a stderr reader unless attached to the console,
        // plus an exec-status pipe in asynchronous launch mode.
        capacity += unit.output.log_streams(true) + usize::from(async_launch);
    }
    capacity
}

impl Manager {
    fn is_masked(&self, id: usize) -> bool {
        self.masked_units
            .get(id / u64::BITS as usize)
            .is_some_and(|word| word & (1u64 << (id % u64::BITS as usize)) != 0)
    }

    fn set_masked(&mut self, id: usize, masked: bool) {
        set_mask_bit(&mut self.masked_units, id, masked);
    }

    fn rebuild_dependency_counts(&mut self) {
        self.dependencies.clear();
        self.dependencies
            .extend(self.states.iter().map(|state| DependencyCounts {
                state: state.dependency_state(),
                blocking: 0,
                unavailable: 0,
            }));
        for id in 0..self.dependencies.len() {
            match self.dependencies[id].state {
                DependencyState::Unavailable => {
                    for &dependent in &self.graph.required_by[id] {
                        let dependent = usize::from(dependent);
                        self.dependencies[dependent].unavailable += 1;
                    }
                }
                DependencyState::Blocking => {
                    for &dependent in &self.graph.dependents[id] {
                        let dependent = usize::from(dependent);
                        self.dependencies[dependent].blocking += 1;
                    }
                }
                DependencyState::Satisfied => {}
            }
        }
    }

    fn update_dependents(&mut self, id: usize) {
        if self.shutdown.is_some() {
            return;
        }
        let new = self.states[id].dependency_state();
        let old = self.dependencies[id].state;
        if old == new {
            return;
        }
        self.dependencies[id].state = new;
        // Apply hard failures before releasing ordering edges so queue admission
        // sees both changes when a service fails during startup.
        let now_unavailable = new == DependencyState::Unavailable;
        let was_unavailable = old == DependencyState::Unavailable;
        if was_unavailable != now_unavailable {
            for &dependent in &self.graph.required_by[id] {
                let dependent = usize::from(dependent);
                let count = &mut self.dependencies[dependent].unavailable;
                *count += u16::from(now_unavailable);
                *count -= u16::from(was_unavailable);
            }
        }
        if new == DependencyState::Blocking {
            for &dependent in &self.graph.dependents[id] {
                let dependent = usize::from(dependent);
                self.dependencies[dependent].blocking += 1;
            }
        } else if old == DependencyState::Blocking {
            for edge in 0..self.graph.dependents[id].len() {
                let dependent = usize::from(self.graph.dependents[id][edge]);
                let counts = &mut self.dependencies[dependent];
                counts.blocking -= 1;
                if counts.blocking == 0 || counts.unavailable != 0 {
                    self.schedule(dependent);
                }
            }
        } else if now_unavailable {
            for edge in 0..self.graph.required_by[id].len() {
                self.schedule(usize::from(self.graph.required_by[id][edge]));
            }
        }
    }

    fn advance_isolation(&mut self) {
        if self.shutdown.is_some() {
            return;
        }
        let ready = self
            .isolation
            .as_ref()
            .is_some_and(|isolation| isolation.pending == 0);
        if !ready {
            return;
        }
        let Some(isolation) = self.isolation.take() else {
            return;
        };
        self.target = isolation.target;
        self.activate(isolation.target);
    }

    fn schedule_policy(&self) -> (scheduler::Policy, usize) {
        self.boot_priorities
            .as_ref()
            .map_or((scheduler::Policy::Static, 0), |rank| {
                (scheduler::Policy::Adaptive, rank.trained)
            })
    }

    fn elapsed_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    fn monotonic_ns_at(&self, at: Instant) -> u64 {
        monotonic_ns_from_anchor(self.started, self.started_monotonic_ns, at)
    }

    fn set_phase(&mut self, id: usize, phase: Phase) {
        let old = self.states[id].phase;
        if old == phase {
            self.update_dependents(id);
            return;
        }
        if old == Phase::Starting || phase == Phase::Starting {
            if self.storage_limited(id) {
                self.starting_storage -= usize::from(old == Phase::Starting);
                self.starting_storage += usize::from(phase == Phase::Starting);
            }
            self.starting -= usize::from(old == Phase::Starting);
            self.starting += usize::from(phase == Phase::Starting);
        }
        self.states[id].phase = phase;
        if self.shutdown.is_some() {
            self.shutdown_dirty = !self.shutdown_scheduler;
            self.shutdown_pending += usize::from(old.terminal());
            self.shutdown_pending -= usize::from(phase.terminal());
            self.update_shutdown_schedule(id, old.terminal(), phase.terminal());
        } else {
            self.update_dependents(id);
            if let Some(isolation) = &mut self.isolation
                && !isolation.keep[id]
            {
                isolation.pending += usize::from(old.terminal());
                isolation.pending -= usize::from(phase.terminal());
            }
        }
        if phase.terminal() {
            self.service_socket_phase(id, phase);
        }
        if self.graph.units[id].kind == Kind::Mount {
            self.backing_mount_changed(id, phase);
        }
        if id == self.target
            && self.boot_result.is_none()
            && matches!(phase, Phase::Active | Phase::Failed)
        {
            let success = phase == Phase::Active;
            self.boot_result = Some(success);
            if self.system {
                let target = &self.graph.units[id].name;
                let time = self.elapsed_ms();
                if success {
                    let (policy, estimates) = self.schedule_policy();
                    let storage_jobs = self.storage_jobs.unwrap_or(0);
                    let launch = if self.async_launch { "async" } else { "sync" };
                    eprintln!(
                        "RYNIT_READY target={target} init_ms={} elapsed_ms={time} scheduler={} estimates={estimates} jobs={} effective_jobs={} minimum_jobs={} storage_jobs={storage_jobs} job_policy={} concurrency={} launch={launch}",
                        self.init_ms,
                        policy.name(),
                        self.jobs,
                        self.effective_jobs,
                        self.minimum_jobs,
                        self.job_policy,
                        self.concurrency.name(),
                    );
                } else {
                    eprintln!(
                        "RYNIT_FAILED target={target} elapsed_ms={time} {}",
                        self.states[id].failure.as_deref().unwrap_or("")
                    );
                }
            }
        }
    }

    fn deadline(&mut self, id: usize, delay_ms: Option<u64>) {
        if let Some(ms) = delay_ms {
            let when = Instant::now() + Duration::from_millis(ms);
            let deadline_ns = self.monotonic_ns_at(when);
            self.states[id].set_deadline_timestamp(Some(deadline_ns));
            // The indexed heap replaces an existing deadline in place.
            let _ = self.deadlines.insert(deadline_ns, id);
        } else if self.states[id].take_deadline_timestamp().is_some() {
            self.deadlines.remove(id);
        }
    }

    fn activate(&mut self, id: usize) {
        if self
            .isolation
            .as_ref()
            .is_some_and(|isolation| !isolation.keep[id])
        {
            return;
        }
        if self.graph.requires[id].is_empty() && self.graph.wants[id].is_empty() {
            self.request_start(id);
            self.schedule(id);
            return;
        }
        self.activation_selected.clear();
        self.activation_seen[id] = true;
        self.activation_selected.push(id);
        let mut cursor = 0;
        while cursor < self.activation_selected.len() {
            let current = self.activation_selected[cursor];
            cursor += 1;
            for &dep in self.graph.requires[current]
                .iter()
                .chain(&self.graph.wants[current])
            {
                let dep = usize::from(dep);
                if !self.activation_seen[dep] {
                    self.activation_seen[dep] = true;
                    self.activation_selected.push(dep);
                }
            }
        }
        for index in 0..self.activation_selected.len() {
            self.activation_seen[self.activation_selected[index]] = false;
        }
        // Mark the whole activation transaction before testing ordering edges.
        for index in 0..self.activation_selected.len() {
            let current = self.activation_selected[index];
            self.request_start(current);
        }
        for index in 0..self.activation_selected.len() {
            let current = self.activation_selected[index];
            self.schedule(current);
        }
    }

    fn request_start(&mut self, id: usize) {
        let service = &mut self.states[id];
        service.set_flag(SERVICE_DESIRED, true);
        service.set_flag(SERVICE_CONDITION_SKIPPED, false);
        if service.phase.terminal() {
            service.set_flag(SERVICE_START_SUCCEEDED, false);
            service.failure = None;
            service.exit_class = ExitClass::Failure;
            service.retries = 0;
            service.start_pre_index = 0;
            service.start_post_index = 0;
            service.set_flag(SERVICE_START_POST_MAIN_READY, false);
            service.set_flag(SERVICE_START_POST_DONE, false);
            service.set_flag(SERVICE_START_POST_MAIN_EXITED, false);
            service.start_post_main_result = None;
            self.set_phase(id, Phase::Waiting);
        } else {
            self.update_dependents(id);
        }
    }

    fn schedule(&mut self, id: usize) {
        if self.shutdown.is_some()
            || self.states[id].phase != Phase::Waiting
            || self.states[id].flag(SERVICE_QUEUED)
        {
            return;
        }
        let dependencies = &self.dependencies[id];
        debug_assert_eq!(
            usize::from(dependencies.unavailable),
            self.graph.requires[id]
                .iter()
                .filter(|&&dep| {
                    self.states[usize::from(dep)].dependency_state() == DependencyState::Unavailable
                })
                .count()
        );
        debug_assert_eq!(
            usize::from(dependencies.blocking),
            self.graph.prerequisites[id]
                .iter()
                .filter(|&&dep| {
                    self.states[usize::from(dep)].dependency_state() == DependencyState::Blocking
                })
                .count()
        );
        if dependencies.unavailable != 0 || dependencies.blocking == 0 {
            self.states[id].set_flag(SERVICE_QUEUED, true);
            let priority = if self.boot_result.is_none() {
                self.boot_priorities
                    .as_ref()
                    .map_or(self.graph.rank[id] * 1_000, |values| values.ranks[id])
            } else {
                self.graph.rank[id] * 1_000
            };
            let ready = if self.storage_limited(id) {
                &mut self.storage_ready
            } else {
                &mut self.ready
            };
            ready.push((priority, Reverse(id)));
        }
    }

    fn storage_limited(&self, id: usize) -> bool {
        self.storage_jobs.is_some()
            && (self.graph.units[id].storage_startup || self.graph.units[id].kind.is_storage_job())
    }

    fn storage_candidate(&self) -> Option<&(u64, Reverse<usize>)> {
        self.storage_jobs
            .filter(|&limit| self.starting_storage < limit)
            .and_then(|_| self.storage_ready.peek())
    }

    fn launch_ready(&mut self) {
        // Startup launches are admitted synchronously in one bounded batch.
        // Sample adaptive pressure once per batch, rather than calling
        // Instant::now and checking the 100 ms sample interval for every unit
        // considered. The next event-loop pass takes a fresh decision.
        let mut batch_limit = None;
        for _ in 0..WORK_BUDGET {
            if self.shutdown.is_some() {
                break;
            }
            let storage_precedes_ready = self.storage_candidate() > self.ready.peek();
            if self.ready.is_empty() && !storage_precedes_ready {
                break;
            }
            let limit = *batch_limit.get_or_insert_with(|| {
                let started = self.started;
                let started_ns = self.started_monotonic_ns;
                match self.pressure.as_mut() {
                    Some(pressure) => pressure.limit(
                        self.jobs,
                        monotonic_ns_from_anchor(started, started_ns, Instant::now()),
                    ),
                    None => self.jobs,
                }
            });
            self.effective_jobs = limit;
            self.minimum_jobs = self.minimum_jobs.min(limit);
            if self.starting >= limit {
                break;
            }
            let next = if storage_precedes_ready {
                self.storage_ready.pop()
            } else {
                self.ready.pop()
            };
            let Some((_, Reverse(id))) = next else {
                break;
            };
            self.states[id].set_flag(SERVICE_QUEUED, false);
            if self.states[id].phase != Phase::Waiting {
                continue;
            }
            if self.is_masked(id) {
                self.states[id].store_failure("unit is masked".into());
                self.set_phase(id, Phase::Failed);
                continue;
            }
            if self.dependencies[id].unavailable != 0
                && let Some(&dep) = self.graph.requires[id].iter().find(|&&dep| {
                    self.dependencies[usize::from(dep)].state == DependencyState::Unavailable
                })
            {
                let reason = format!(
                    "required unit {} did not start",
                    self.graph.units[usize::from(dep)].name
                );
                self.states[id].store_failure(reason);
                self.set_phase(id, Phase::Failed);
                continue;
            }
            if self.dependencies[id].blocking != 0 {
                continue;
            }
            match self.path_conditions_met(id) {
                Ok(true) => {}
                Ok(false) => {
                    self.states[id].set_flag(SERVICE_CONDITION_SKIPPED, true);
                    self.states[id].set_flag(SERVICE_DESIRED, false);
                    self.set_phase(id, Phase::Inactive);
                    continue;
                }
                Err(error) => {
                    self.states[id].store_failure(format!("condition check: {error}"));
                    self.set_phase(id, Phase::Failed);
                    continue;
                }
            }
            let now = Instant::now();
            let start_monotonic_ns = self.monotonic_ns_at(now);
            let s = &mut self.states[id];
            s.set_start_timestamp(Some(start_monotonic_ns));
            s.set_start_at_ms(Some(now.duration_since(self.started).as_millis() as u64));
            s.set_ready_at_ms(None);
            s.set_observed_runtime_us(None);
            s.start_post_index = 0;
            s.set_flag(SERVICE_START_POST_MAIN_READY, false);
            s.set_flag(SERVICE_START_POST_DONE, false);
            s.set_flag(SERVICE_START_POST_MAIN_EXITED, false);
            s.start_post_main_result = None;
            if self.graph.units[id].kind == Kind::Target {
                self.mark_ready(id);
                continue;
            }
            if self.graph.units[id].activation.is_some()
                && self.graph.units[id].kind != Kind::Automount
            {
                if let Err(err) = self.start_watch(id) {
                    self.unexpected_exit(id, Some(format!("activation watch: {err}")));
                }
                continue;
            }
            if !self.graph.units[id].start_pre.is_empty() {
                self.set_phase(id, Phase::Starting);
                self.deadline(id, Some(self.graph.units[id].start_ms));
                self.launch_start_pre(id);
            } else {
                self.launch_main(id);
            }
        }
    }

    fn path_conditions_met(&self, id: usize) -> io::Result<bool> {
        for condition in &self.graph.units[id].path_conditions {
            let exists = match std::fs::metadata(&condition.path) {
                Ok(_) => true,
                Err(error) if error.kind() == io::ErrorKind::NotFound => false,
                Err(error) => return Err(error),
            };
            if exists == condition.negate {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn launch_start_pre(&mut self, id: usize) {
        match self.spawn_start_pre(id, usize::from(self.states[id].start_pre_index)) {
            Ok(process) => {
                self.pids.insert(process.pid, (id, ChildRole::StartPre));
                debug_assert!(self.states[id].hook_process.is_none());
                self.states[id].hook_process = Some(Box::new(process));
            }
            Err(err) => self.unexpected_exit(id, Some(format!("ExecStartPre spawn: {err}"))),
        }
    }

    fn launch_start_post(&mut self, id: usize) {
        match self.spawn_start_post(id, usize::from(self.states[id].start_post_index)) {
            Ok(process) => {
                self.pids.insert(process.pid, (id, ChildRole::StartPost));
                self.states[id].start_post_process = Some(Box::new(process));
            }
            Err(err) => self.fail_start_post(id, format!("ExecStartPost spawn: {err}")),
        }
    }

    fn fail_start_post(&mut self, id: usize, reason: String) {
        if self.states[id].phase == Phase::Stopping {
            return;
        }
        if let Some(cleanup) = &mut self.states[id].cleanup {
            cleanup.result = Some(match cleanup.result.take() {
                Some(previous) => format!("{previous}; {reason}"),
                None => reason,
            });
            return;
        }
        if self.states[id].failure.is_none() {
            self.states[id].store_failure(reason);
        }
        if let Some(main) = &self.states[id].process {
            main.signal(Signal::KILL);
        } else {
            self.states[id].set_flag(SERVICE_START_POST_MAIN_EXITED, false);
            self.states[id].start_post_main_result = None;
            let failure = self.states[id].take_failure();
            self.finish_exit(id, failure, false);
        }
    }

    fn finish_start_post(&mut self, id: usize, status: process::WaitIdStatus) {
        let Some(mut child) = self.states[id].start_post_process.take() else {
            return;
        };
        self.finish_process_sources(&child.tokens);
        if self.states[id].phase == Phase::Stopping || self.shutdown.is_some() {
            if self.states[id].process.is_none() && self.states[id].cleanup.is_none() {
                let failure = self.states[id].take_failure().or_else(|| {
                    self.states[id]
                        .start_post_main_result
                        .take()
                        .map(String::from)
                });
                self.states[id].set_flag(SERVICE_START_POST_MAIN_EXITED, false);
                self.finish_exit(id, failure, true);
            }
            return;
        }
        let main_failure = self.states[id]
            .start_post_main_result
            .take()
            .map(String::from);
        let result = if let Some(failure) = self.states[id].take_failure().or(main_failure) {
            Some(failure)
        } else {
            match status.exit_status() {
                Some(0) => None,
                Some(code) => Some(format!("ExecStartPost exited with status {code}")),
                None => Some(format!(
                    "ExecStartPost terminated by signal {}",
                    status.terminating_signal().unwrap_or_default()
                )),
            }
        };
        let result = result.or_else(|| {
            (self.states[id].flag(SERVICE_START_POST_MAIN_READY)
                && self.graph.units[id].kind != Kind::Oneshot
                && self.states[id].process.is_none())
            .then(|| "main process exited during ExecStartPost".into())
        });
        if let Some(result) = result {
            if self.states[id].cleanup.as_ref().is_some_and(|cleanup| {
                cleanup
                    .result
                    .as_deref()
                    .is_some_and(|previous| previous.contains("startup timed out"))
            }) {
                return;
            }
            self.fail_start_post(id, result);
            return;
        }
        if self.states[id].flag(SERVICE_START_POST_MAIN_EXITED) {
            if self.states[id].cleanup.is_some() {
                return;
            }
            let main_result = self.states[id]
                .start_post_main_result
                .take()
                .map(String::from);
            self.states[id].set_flag(SERVICE_START_POST_MAIN_EXITED, false);
            self.finish_exit(
                id,
                main_result.or_else(|| Some("main process exited during ExecStartPost".into())),
                false,
            );
            return;
        }
        self.states[id].start_post_index += 1;
        if usize::from(self.states[id].start_post_index) < self.graph.units[id].start_post.len() {
            self.launch_start_post(id);
        } else {
            self.states[id].set_flag(SERVICE_START_POST_DONE, true);
            self.mark_ready(id);
        }
        // Start-post hooks join the main service cgroup when one exists.
        let _ = child.group.take();
    }

    fn launch_main(&mut self, id: usize) {
        match self.spawn(id) {
            Ok(process) => {
                let pending = process.exec_status.is_some();
                let kind = self.graph.units[id].kind;
                self.pids.insert(process.pid, (id, ChildRole::Main));
                self.states[id].process = Some(process);
                if kind == Kind::Simple {
                    self.mark_ready(id);
                } else {
                    if self.states[id].phase != Phase::Starting {
                        self.set_phase(id, Phase::Starting);
                    }
                    if self.states[id].deadline_timestamp().is_none() {
                        self.deadline(id, Some(self.graph.units[id].start_ms));
                    }
                }
                if kind == Kind::Simple || !pending {
                    self.notify_service_launch(id);
                }
            }
            Err(err) => self.unexpected_exit(id, Some(format!("spawn: {err}"))),
        }
    }

    fn finish_start_pre(&mut self, id: usize, status: process::WaitIdStatus) {
        let Some(mut child) = self.states[id].hook_process.take() else {
            return;
        };
        self.finish_process_sources(&child.tokens);
        let result = if self.states[id].phase == Phase::Stopping || self.shutdown.is_some() {
            None
        } else if self.states[id].failure.is_some() {
            self.states[id].take_failure()
        } else {
            match status.exit_status() {
                Some(0) => None,
                Some(code) => Some(format!("ExecStartPre exited with status {code}")),
                None => Some(format!(
                    "ExecStartPre terminated by signal {}",
                    status.terminating_signal().unwrap_or_default()
                )),
            }
        };
        let stopped = self.states[id].phase == Phase::Stopping || self.shutdown.is_some();
        let group = child.group.take();
        if let Some(group) = group {
            let _ = group.kill();
            match group.populated() {
                Ok(false) => self.resume_start_pre(id, Some(group), result, stopped),
                Ok(true) | Err(_) => {
                    let source = group
                        .events
                        .try_clone()
                        .and_then(|fd| self.add_source(Source::Cgroup(fd, id), E::PRI));
                    if let Ok(token) = source {
                        self.states[id].start_pre_cleanup = Some(Box::new(PreStartCleanup {
                            token,
                            group,
                            result,
                            stopped,
                        }));
                    } else {
                        self.resume_start_pre(
                            id,
                            Some(group),
                            Some("unable to monitor ExecStartPre cgroup drain".into()),
                            stopped,
                        );
                    }
                }
            }
        } else {
            self.resume_start_pre(id, None, result, stopped);
        }
    }

    fn finish_start_pre_cleanup(&mut self, id: usize, expired: bool) {
        let Some(cleanup) = &self.states[id].start_pre_cleanup else {
            return;
        };
        let empty = cleanup.group.populated().is_ok_and(|active| !active);
        if !empty && !expired {
            return;
        }
        let Some(cleanup) = self.states[id].start_pre_cleanup.take() else {
            return;
        };
        self.remove_source(cleanup.token);
        if empty {
            self.resume_start_pre(id, Some(cleanup.group), cleanup.result, cleanup.stopped);
        } else {
            let _ = cleanup.group.kill();
            self.resume_start_pre(
                id,
                Some(cleanup.group),
                Some("ExecStartPre cgroup failed to drain".into()),
                cleanup.stopped,
            );
        }
    }

    fn resume_start_pre(
        &mut self,
        id: usize,
        group: Option<cgroup::Group>,
        result: Option<String>,
        stopped: bool,
    ) {
        let result = result.or_else(|| self.states[id].take_failure());
        self.states[id].start_pre_group = group.map(Box::new);
        if stopped {
            if let Some(group) = self.states[id].start_pre_group.take()
                && group.remove_if_empty().is_err()
            {
                self.states[id].start_pre_group = Some(group);
            }
            self.states[id].start_pre_index = 0;
            self.deadline(id, None);
            self.finish_exit(id, None, true);
        } else if let Some(result) = result {
            self.unexpected_exit(id, Some(result));
        } else {
            self.states[id].start_pre_index += 1;
            if usize::from(self.states[id].start_pre_index) < self.graph.units[id].start_pre.len() {
                self.launch_start_pre(id);
            } else {
                self.launch_main(id);
            }
        }
    }

    fn finish_exec(&mut self, token: u64, exited_by_signal: bool) {
        let (id, result) = {
            let Some(Source::Exec(status)) = self.sources.get_mut(&token) else {
                return;
            };
            let Some(result) = status.read() else {
                return;
            };
            (status.unit, result)
        };
        self.finish_exec_result(token, id, result, exited_by_signal);
    }

    fn finish_exec_result(
        &mut self,
        token: u64,
        id: usize,
        result: io::Result<()>,
        exited_by_signal: bool,
    ) {
        self.remove_source(token);
        let state = &mut self.states[id];
        let main_exec = state.process.as_mut().is_some_and(|child| {
            if child
                .exec_status
                .is_some_and(|status| status.get() == token)
            {
                child.exec_status = None;
                child.tokens.retain(|source| *source != token);
                true
            } else {
                false
            }
        });
        if state.phase != Phase::Starting || state.failure.is_some() {
            return;
        }
        match result {
            Ok(()) if !exited_by_signal => {
                if main_exec && self.graph.units[id].kind == Kind::Exec {
                    self.mark_ready(id);
                }
                if main_exec && self.graph.units[id].kind != Kind::Simple {
                    self.notify_service_launch(id);
                }
            }
            Ok(()) => {}
            Err(error) if self.graph.units[id].kind != Kind::Simple => {
                state.store_failure(format!("spawn: {error}"));
            }
            Err(_) => {}
        }
    }

    fn mark_ready(&mut self, id: usize) {
        if !self.graph.units[id].start_post.is_empty()
            && !self.states[id].flag(SERVICE_START_POST_DONE)
        {
            self.states[id].set_flag(SERVICE_START_POST_MAIN_READY, true);
            if self.states[id].start_post_process.is_none()
                && self.states[id].failure.is_none()
                && self.states[id].phase != Phase::Stopping
            {
                self.set_phase(id, Phase::Starting);
                if self.states[id].deadline_timestamp().is_none() {
                    self.deadline(id, Some(self.graph.units[id].start_ms));
                }
                self.launch_start_post(id);
            }
            return;
        }
        if self.graph.units[id].kind == Kind::Simple {
            self.accept_start_job(id);
        }
        self.record_readiness(id);
        self.deadline(id, self.graph.units[id].watchdog_ms);
        self.set_phase(id, Phase::Active);
    }

    fn record_readiness(&mut self, id: usize) {
        let now = Instant::now();
        let now_ns = self.monotonic_ns_at(now);
        if self.boot_result.is_none()
            && self.graph.units[id].kind != Kind::Target
            && self.states[id].restarts == 0
            && let Some(start) = self.states[id].start_timestamp()
            && let Some(samples) = &mut self.boot_samples
            && samples.selected[id]
            && samples.durations[id] == 0
        {
            samples.durations[id] =
                (now_ns.saturating_sub(start) / 1_000).clamp(1, scheduler::MAX_START_US);
        }
        let ready_at_ms = now.saturating_duration_since(self.started).as_millis() as u64;
        self.states[id].set_ready_at_ms(Some(ready_at_ms));
    }

    fn unexpected_exit(&mut self, id: usize, result: Option<String>) {
        let unit = &self.graph.units[id];
        let now_ns = self.monotonic_ns_at(Instant::now());
        let state = &mut self.states[id];
        state.start_pre_index = 0;
        if state.start_timestamp().is_some_and(|started| {
            now_ns.saturating_sub(started) >= unit.restart_reset_ms.saturating_mul(1_000_000)
        }) {
            state.retries = 0;
        }
        let restart = state.flag(SERVICE_DESIRED)
            && self.shutdown.is_none()
            && match unit.restart {
                Restart::Never => false,
                Restart::Failure => result.is_some(),
                Restart::Always => true,
                Restart::Success => state.exit_class == ExitClass::Success,
                Restart::Abnormal => matches!(
                    state.exit_class,
                    ExitClass::Signal | ExitClass::Timeout | ExitClass::Watchdog
                ),
                Restart::Abort => state.exit_class == ExitClass::Signal,
                Restart::Watchdog => state.exit_class == ExitClass::Watchdog,
            };
        if restart && state.retries < unit.restart_limit_burst {
            state.retries += 1;
            state.restarts = state.restarts.saturating_add(1);
            state.set_failure(result);
            let delay = Self::restart_delay(
                unit.restart_delay_ms,
                state.retries,
                unit.restart_max_delay_ms,
            );
            self.set_phase(id, Phase::Backoff);
            self.deadline(id, Some(delay));
            return;
        }
        state.set_failure(if restart {
            Some(format!(
                "restart budget exhausted ({})",
                result.as_deref().unwrap_or("clean exit")
            ))
        } else {
            result
        });
        if let Some(group) = state.start_pre_group.take() {
            if group.populated().is_ok_and(|active| !active) {
                let _ = group.remove_if_empty();
            } else {
                state.start_pre_group = Some(group);
            }
        }
        let phase = if state.failure.is_some() {
            Phase::Failed
        } else {
            Phase::Inactive
        };
        self.set_phase(id, phase);
        self.propagate_loss(id);
    }

    fn restart_delay(base_ms: u64, retry: u8, configured_max_ms: u64) -> u64 {
        let exponent = u32::from(retry.saturating_sub(1)).min(63);
        base_ms
            .saturating_mul(1_u64 << exponent)
            .clamp(1, configured_max_ms.clamp(1, MAX_RESTART_DELAY_MS))
    }

    fn propagate_loss(&mut self, id: usize) {
        if self.graph.required_by[id].is_empty() {
            return;
        }
        let base = self.loss_stack.len();
        self.loss_stack.push(id);
        while self.loss_stack.len() > base {
            let Some(failed) = self.loss_stack.pop() else {
                break;
            };
            for edge in 0..self.graph.required_by[failed].len() {
                let dep = usize::from(self.graph.required_by[failed][edge]);
                if matches!(
                    self.states[dep].phase,
                    Phase::Active | Phase::Starting | Phase::Backoff
                ) {
                    self.states[dep].store_failure(format!(
                        "lost required unit {}",
                        self.graph.units[failed].name
                    ));
                    self.stop_single(dep, false);
                    // `stop_single` synchronously leaves all three phases
                    // above before returning. Reached diamond nodes are thus
                    // naturally skipped when another edge encounters them.
                    self.loss_stack.push(dep);
                }
            }
        }
    }

    fn begin_exec_stop(&mut self, id: usize) {
        debug_assert!(self.states[id].stop_state.is_idle());
        self.states[id].stop_state = StopState::Exec(StopRun {
            result: None,
            hooks_done: false,
            main_exited: self.states[id].process.is_none(),
        });
        self.states[id].stop_index = 0;
        self.states[id].set_flag(SERVICE_STOP_TIMED_OUT, false);
        self.set_phase(id, Phase::Stopping);
        self.deadline(id, Some(self.graph.units[id].stop_ms));
        self.launch_exec_stop(id);
    }

    fn launch_exec_stop(&mut self, id: usize) {
        match self.spawn_exec_stop(id, usize::from(self.states[id].stop_index)) {
            Ok(process) => {
                self.pids.insert(process.pid, (id, ChildRole::Stop));
                debug_assert!(self.states[id].hook_process.is_none());
                self.states[id].hook_process = Some(Box::new(process));
            }
            Err(error) => {
                self.append_exec_stop_result(id, Some(format!("ExecStop spawn: {error}")));
                self.continue_exec_stop(id);
            }
        }
    }

    fn finish_exec_stop(&mut self, id: usize, status: process::WaitIdStatus) {
        let Some(mut child) = self.states[id].hook_process.take() else {
            return;
        };
        self.finish_process_sources(&child.tokens);
        let result = if self.states[id].flag(SERVICE_STOP_TIMED_OUT) {
            Some("ExecStop timed out".into())
        } else {
            match status.exit_status() {
                Some(0) => None,
                Some(code) => Some(format!("ExecStop exited with status {code}")),
                None => Some(format!(
                    "ExecStop terminated by signal {}",
                    status.terminating_signal().unwrap_or_default()
                )),
            }
        };
        let group = child.group.take();
        if let Some(group) = group {
            let _ = group.kill();
            match group.populated() {
                Ok(false) => {
                    let _ = group.remove_if_empty();
                    self.append_exec_stop_result(id, result);
                    self.continue_exec_stop(id);
                }
                Ok(true) | Err(_) => {
                    let watched = group
                        .events
                        .try_clone()
                        .and_then(|fd| self.add_source(Source::Cgroup(fd, id), E::PRI));
                    if let Ok(token) = watched {
                        self.states[id].stop_exec_cleanup = Some(Box::new(Cleanup {
                            token,
                            group,
                            result,
                            stopped: true,
                            stop_post: false,
                        }));
                        self.set_phase(id, Phase::Stopping);
                        self.cleanup_stop_exec(id, false);
                    } else {
                        let _ = group.kill();
                        self.append_exec_stop_result(
                            id,
                            Some("unable to monitor ExecStop cgroup drain".into()),
                        );
                        self.append_exec_stop_result(id, result);
                        self.continue_exec_stop(id);
                    }
                }
            }
        } else {
            self.append_exec_stop_result(id, result);
            self.continue_exec_stop(id);
        }
    }

    fn append_exec_stop_result(&mut self, id: usize, result: Option<String>) {
        if let Some(result) = result
            && let Some(run) = self.states[id].stop_state.exec_mut()
        {
            run.result = Some(match run.result.take() {
                Some(previous) => format!("{previous}; {result}"),
                None => result,
            });
        }
    }

    fn cleanup_stop_exec(&mut self, id: usize, expired: bool) {
        let Some(cleanup) = &self.states[id].stop_exec_cleanup else {
            return;
        };
        let empty = cleanup.group.populated().is_ok_and(|active| !active);
        if !empty && !expired {
            return;
        }
        let Some(cleanup) = self.states[id].stop_exec_cleanup.take() else {
            return;
        };
        self.remove_source(cleanup.token);
        if empty {
            let _ = cleanup.group.remove_if_empty();
        }
        let result = if empty {
            cleanup.result
        } else {
            Some("ExecStop cgroup failed to drain".into())
        };
        self.append_exec_stop_result(id, result);
        self.continue_exec_stop(id);
    }

    fn continue_exec_stop(&mut self, id: usize) {
        if usize::from(self.states[id].stop_index) + 1 < self.graph.units[id].stop_command.len()
            && !self.states[id].flag(SERVICE_STOP_TIMED_OUT)
        {
            self.states[id].stop_index += 1;
            self.set_phase(id, Phase::Stopping);
            self.launch_exec_stop(id);
            return;
        }
        let result = {
            let Some(run) = self.states[id].stop_state.exec_mut() else {
                return;
            };
            run.hooks_done = true;
            run.result.take()
        };
        self.states[id].stop_index = 0;
        let timed_out = self.states[id].take_flag(SERVICE_STOP_TIMED_OUT);
        if let Some(result) = result {
            let previous = self.states[id].take_failure();
            self.states[id].store_failure(match previous {
                Some(previous) => format!("{previous}; {result}"),
                None => result,
            });
        }
        if let Some(process) = &self.states[id].process {
            process.signal(if timed_out {
                Signal::KILL
            } else {
                Signal::TERM
            });
            self.set_phase(id, Phase::Stopping);
        } else if self.states[id].cleanup.is_none() {
            self.finish_exec_stop_run(id);
        }
    }

    fn finish_exec_stop_run(&mut self, id: usize) {
        if !self.states[id]
            .stop_state
            .exec()
            .is_some_and(|run| run.hooks_done && run.main_exited)
            || self.states[id].cleanup.is_some()
        {
            return;
        }
        self.states[id].stop_state = StopState::Idle;
        self.deadline(id, None);
        let failure = self.states[id].take_failure();
        self.finish_exit(id, failure, true);
    }

    fn stop_single(&mut self, id: usize, clear_failure: bool) {
        if self.graph.units[id].kind == Kind::Automount {
            self.stop_automount(id, clear_failure);
            return;
        }
        if self.graph.units[id].kind.is_storage_job() {
            self.stop_mount(id, clear_failure);
            return;
        }
        let run_exec_stop =
            self.states[id].phase == Phase::Active && !self.graph.units[id].stop_command.is_empty();
        self.states[id].set_flag(SERVICE_DESIRED, false);
        self.states[id].set_flag(SERVICE_ACTIVATION_PENDING, false);
        if self.accept_service(id) {
            self.states[id].clear_accepted_connections();
        }
        if clear_failure {
            self.states[id].failure = None;
        }
        if matches!(self.states[id].phase, Phase::Stopping | Phase::Cleaning) {
            self.update_dependents(id);
            return;
        }
        let stop_socket_service =
            self.graph.units[id].kind == Kind::Socket && self.socket_child_running(id);
        if let Some(token) = self.states[id].watch.take() {
            self.remove_watch(token);
        }
        if stop_socket_service && let Some(target) = self.graph.trigger_target(id) {
            self.deadline(id, None);
            self.set_phase(id, Phase::Stopping);
            self.states[target].set_flag(SERVICE_RESTART_AFTER_STOP, false);
            self.propagate_loss(target);
            self.stop_single(target, true);
            return;
        }
        if self.states[id].reload_process.is_some() {
            self.states[id].reload_result = Some((
                1,
                "ExecReload cancelled because the unit is stopping".into(),
            ));
            if let Some(reload) = &self.states[id].reload_process {
                reload.signal(Signal::TERM);
            }
        }
        if let Some(pre_start) = &self.states[id].hook_process {
            pre_start.signal(Signal::TERM);
            self.set_phase(id, Phase::Stopping);
            self.deadline(id, Some(self.graph.units[id].stop_ms));
            return;
        }
        if let Some(start_post) = &self.states[id].start_post_process {
            start_post.signal(Signal::TERM);
            self.set_phase(id, Phase::Stopping);
            self.deadline(id, Some(self.graph.units[id].stop_ms));
            if self.states[id].process.is_none() {
                return;
            }
        }
        if let Some(cleanup) = &mut self.states[id].start_pre_cleanup {
            cleanup.stopped = true;
            let _ = cleanup.group.kill();
            self.set_phase(id, Phase::Stopping);
            self.deadline(id, Some(self.graph.units[id].stop_ms));
            return;
        }
        if let Some(group) = self.states[id].start_pre_group.take() {
            let _ = group.kill();
            if !group.populated().is_ok_and(|active| !active) {
                let source = group
                    .events
                    .try_clone()
                    .and_then(|fd| self.add_source(Source::Cgroup(fd, id), E::PRI));
                if let Ok(token) = source {
                    self.states[id].start_pre_cleanup = Some(Box::new(PreStartCleanup {
                        token,
                        group: *group,
                        result: None,
                        stopped: true,
                    }));
                    self.set_phase(id, Phase::Stopping);
                    self.deadline(id, Some(self.graph.units[id].stop_ms));
                    return;
                }
                self.states[id].store_failure("unable to monitor ExecStartPre cgroup drain".into());
                self.states[id].start_pre_group = Some(group);
                self.set_phase(id, Phase::Failed);
                return;
            }
            let _ = group.remove_if_empty();
        }
        if run_exec_stop {
            self.begin_exec_stop(id);
            return;
        }
        if let Some(child) = &self.states[id].process {
            child.signal(Signal::TERM);
            self.set_phase(id, Phase::Stopping);
            self.deadline(id, Some(self.graph.units[id].stop_ms));
        } else {
            if !self.graph.units[id].stop_post.is_empty() {
                let failure = self.states[id].take_failure();
                self.finish_exit(id, failure, true);
            } else {
                self.deadline(id, None);
                let phase = if self.states[id].failure.is_some() {
                    Phase::Failed
                } else {
                    Phase::Inactive
                };
                self.set_phase(id, phase);
            }
        }
    }

    fn reap(&mut self) {
        self.reap_more = false;
        for _ in 0..WORK_BUDGET * 2 {
            let pid = match linux::peek_child() {
                Ok(Some(pid)) => pid,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                _ => return,
            };
            let tracked = self.pids.get(&pid).copied();
            // Kill only descendants here: the leader is already exited, and
            // the WNOWAIT peek keeps its PID pinned until we reap it below.
            if let Some((id, role)) = tracked {
                let state = &self.states[id];
                let child = match role {
                    ChildRole::Main => state.process.as_ref().filter(|child| {
                        !(child.handoff.is_some() && state.phase == Phase::Starting)
                    }),
                    ChildRole::StartPre => state.hook_process.as_deref(),
                    ChildRole::StartPost => state.start_post_process.as_deref(),
                    ChildRole::Stop | ChildRole::StopPost => state.hook_process.as_deref(),
                    ChildRole::Reload => None,
                };
                if let Some(child) = child {
                    child.kill_descendants_after_exit();
                }
            }
            let Ok(Some(status)) = process::waitid(WaitId::Pid(pid), W::EXITED | W::NOHANG) else {
                break;
            };
            let Some((id, role)) = tracked else {
                continue;
            };
            self.pids.remove(&pid);
            match role {
                ChildRole::Reload => self.finish_reload(id, status),
                ChildRole::StartPre => self.finish_start_pre(id, status),
                ChildRole::StartPost => self.finish_start_post(id, status),
                ChildRole::Stop => self.finish_exec_stop(id, status),
                ChildRole::StopPost => self.finish_stop_post(id, status),
                ChildRole::Main => {
                    if let Some(token) = self.states[id]
                        .process
                        .as_ref()
                        .and_then(|child| child.exec_status.map(NonZeroU64::get))
                    {
                        self.finish_exec(token, status.terminating_signal().is_some());
                    }
                    let (reason, exit_class) = if let Some(code) = status.exit_status() {
                        (
                            (code != 0).then(|| format!("exit status {code}")),
                            if code == 0 {
                                ExitClass::Success
                            } else {
                                ExitClass::Failure
                            },
                        )
                    } else {
                        (
                            Some(format!(
                                "signal {}",
                                status.terminating_signal().unwrap_or_default()
                            )),
                            ExitClass::Signal,
                        )
                    };
                    self.on_exit(id, reason, exit_class);
                }
            }
        }
        self.reap_more = true;
    }

    fn on_exit(&mut self, id: usize, mut result: Option<String>, exit_class: ExitClass) {
        if self.states[id].reload_process.is_some() {
            self.states[id].reload_result =
                Some((1, "ExecReload cancelled because the service exited".into()));
            if let Some(reload) = &self.states[id].reload_process {
                reload.signal(Signal::KILL);
            }
        }
        let Some(mut child) = self.states[id].process.take() else {
            return;
        };
        if let Some(run) = self.states[id].stop_state.exec_mut() {
            run.main_exited = true;
        }
        if self.states[id].failure.is_none() {
            self.states[id].exit_class = exit_class;
        }
        let runtime_us = self
            .monotonic_ns_at(Instant::now())
            .saturating_sub(child.spawned_at_monotonic_ns)
            / 1_000;
        self.states[id].set_observed_runtime_us(Some(runtime_us));
        if self.graph.units[id].kind.is_storage_job() {
            self.finish_mount_process(id, child, result);
            return;
        }
        if child.handoff.is_some() && self.states[id].phase == Phase::Starting {
            if result.is_none() && self.states[id].failure.is_none() {
                match self.adopt_forking(id, &mut child) {
                    Ok(()) => {
                        self.states[id].process = Some(child);
                        self.mark_ready(id);
                        return;
                    }
                    Err(err) => result = Some(format!("forking handoff: {err}")),
                }
            }
            // The launcher has been reaped. Only the private cgroup remains
            // a safe handle to terminate descendants of a failed handoff.
            if let Some(group) = &child.group {
                let _ = group.kill();
            }
        }
        let stopped = self.states[id].phase == Phase::Stopping;
        if stopped || self.states[id].failure.is_some() {
            result = self.states[id]
                .take_failure()
                .or(if stopped { None } else { result });
        }
        if self.states[id].phase == Phase::Starting
            && self.graph.units[id].kind == Kind::Notify
            && result.is_none()
        {
            result = Some("process exited before completing readiness".into());
            self.states[id].exit_class = ExitClass::Failure;
        }
        self.finish_process_sources(&child.tokens);
        if !self.states[id].stop_state.is_exec() {
            self.deadline(id, None);
        }
        if let Some(group) = child.group {
            match group.populated() {
                Ok(false) => {
                    let _ = group.remove_if_empty();
                }
                check => {
                    let monitored = group
                        .events
                        .try_clone()
                        .and_then(|fd| self.add_source(Source::Cgroup(fd, id), E::PRI));
                    if let (Ok(true), Ok(token)) = (&check, &monitored) {
                        self.states[id].cleanup = Some(Box::new(Cleanup {
                            token: *token,
                            group,
                            result,
                            stopped,
                            stop_post: false,
                        }));
                        if !self.states[id].stop_state.is_exec() {
                            self.deadline(id, Some(5_000));
                        }
                        self.set_phase(
                            id,
                            if self.states[id].stop_state.is_exec() {
                                Phase::Stopping
                            } else {
                                Phase::Cleaning
                            },
                        );
                        // Observe a drain that occurred while registering the fd.
                        self.cleanup(id, false);
                        return;
                    }
                    if let Ok(token) = monitored {
                        self.remove_source(token);
                    }
                    result = Some(check.err().map_or_else(
                        || "unable to monitor service cgroup".into(),
                        |err| err.to_string(),
                    ));
                }
            }
        }
        if self.states[id].start_post_process.is_some() {
            self.states[id].set_flag(SERVICE_START_POST_MAIN_EXITED, true);
            self.states[id].start_post_main_result = result.map(String::into_boxed_str);
            return;
        }
        if self.states[id].stop_state.is_exec() {
            if let Some(reason) = result {
                let previous = self.states[id].take_failure();
                self.states[id].store_failure(match previous {
                    Some(previous) => format!("{previous}; {reason}"),
                    None => reason,
                });
            }
            if self.states[id]
                .stop_state
                .exec()
                .is_some_and(|run| run.hooks_done)
                && self.states[id].cleanup.is_none()
            {
                self.finish_exec_stop_run(id);
            }
            return;
        }
        self.finish_exit(id, result, stopped);
    }

    fn finish_reload(&mut self, id: usize, status: process::WaitIdStatus) {
        let Some(child) = self.states[id].reload_process.take() else {
            return;
        };
        self.finish_process_sources(&child.tokens);
        if self.states[id].take_reload_deadline_timestamp().is_some() {
            self.reload_deadlines.remove(id);
        }
        if self.states[id].reload_result.is_none() {
            self.states[id].reload_result = Some(match status.exit_status() {
                Some(0) => (0, String::new().into_boxed_str()),
                Some(code) => (
                    1,
                    format!("ExecReload exited with status {code}").into_boxed_str(),
                ),
                None => (
                    1,
                    format!(
                        "ExecReload terminated by signal {}",
                        status.terminating_signal().unwrap_or_default()
                    )
                    .into_boxed_str(),
                ),
            });
        }
    }

    fn finish_exit(&mut self, id: usize, result: Option<String>, stopped: bool) {
        if !self.states[id].flag(SERVICE_STOP_POST_DONE)
            && !self.graph.units[id].stop_post.is_empty()
        {
            self.begin_stop_post(id, result, stopped);
            return;
        }
        if self.states[id].flag(SERVICE_STOP_POST_DONE) {
            self.states[id].set_flag(SERVICE_STOP_POST_DONE, false);
            self.states[id].stop_post_index = 0;
        }
        if !stopped && self.accept_service(id) {
            self.states[id].set_flag(SERVICE_DESIRED, false);
            self.states[id].set_failure(result);
            let phase = if self.states[id].failure.is_some() {
                Phase::Failed
            } else {
                Phase::Inactive
            };
            self.set_phase(id, phase);
            if self.states[id].has_accepted_connections() && self.shutdown.is_none() {
                self.activate(id);
            }
            return;
        }
        if stopped {
            let restart = self.states[id].take_flag(SERVICE_RESTART_AFTER_STOP);
            self.states[id].set_failure(result);
            let phase = if self.states[id].failure.is_some() {
                Phase::Failed
            } else {
                Phase::Inactive
            };
            self.set_phase(id, phase);
            if restart && self.shutdown.is_none() {
                self.activate(id);
            }
        } else if self.graph.units[id].kind == Kind::Oneshot && result.is_none() {
            if self.graph.units[id].remain_after_exit {
                self.mark_ready(id);
                if self.states[id].take_flag(SERVICE_ACTIVATION_PENDING) && self.shutdown.is_none()
                {
                    self.stop_single(id, true);
                    self.activate(id);
                }
            } else {
                self.record_readiness(id);
                self.states[id].set_flag(SERVICE_START_SUCCEEDED, true);
                self.states[id].set_flag(SERVICE_DESIRED, false);
                self.deadline(id, None);
                self.accept_start_job(id);
                self.set_phase(id, Phase::Inactive);
                if self.states[id].take_flag(SERVICE_ACTIVATION_PENDING) && self.shutdown.is_none()
                {
                    self.activate(id);
                }
            }
        } else {
            self.unexpected_exit(id, result);
        }
    }

    fn begin_stop_post(&mut self, id: usize, result: Option<String>, stopped: bool) {
        debug_assert!(self.states[id].stop_state.is_idle());
        self.states[id].stop_state = StopState::Post(StopPostRun { result, stopped });
        self.states[id].stop_post_index = 0;
        self.states[id].set_flag(SERVICE_STOP_POST_TIMED_OUT, false);
        self.set_phase(id, Phase::Stopping);
        if self.states[id].deadline_timestamp().is_none() {
            self.deadline(id, Some(self.graph.units[id].stop_ms));
        }
        self.launch_stop_post(id);
    }

    fn launch_stop_post(&mut self, id: usize) {
        match self.spawn_stop_post(id, usize::from(self.states[id].stop_post_index)) {
            Ok(process) => {
                self.pids.insert(process.pid, (id, ChildRole::StopPost));
                debug_assert!(self.states[id].hook_process.is_none());
                self.states[id].hook_process = Some(Box::new(process));
            }
            Err(err) => {
                self.append_stop_post_result(id, Some(format!("ExecStopPost spawn: {err}")));
                self.continue_stop_post(id);
            }
        }
    }

    fn finish_stop_post(&mut self, id: usize, status: process::WaitIdStatus) {
        let Some(mut child) = self.states[id].hook_process.take() else {
            return;
        };
        self.finish_process_sources(&child.tokens);
        let result = if self.states[id].take_flag(SERVICE_STOP_POST_TIMED_OUT) {
            Some("ExecStopPost timed out".into())
        } else {
            match status.exit_status() {
                Some(0) => None,
                Some(code) => Some(format!("ExecStopPost exited with status {code}")),
                None => Some(format!(
                    "ExecStopPost terminated by signal {}",
                    status.terminating_signal().unwrap_or_default()
                )),
            }
        };
        let group = child.group.take();
        if let Some(group) = group {
            let _ = group.kill();
            match group.populated() {
                Ok(false) => {
                    let _ = group.remove_if_empty();
                    self.append_stop_post_result(id, result);
                    self.continue_stop_post(id);
                }
                Ok(true) | Err(_) => {
                    let watched = group
                        .events
                        .try_clone()
                        .and_then(|fd| self.add_source(Source::Cgroup(fd, id), E::PRI));
                    if let Ok(token) = watched {
                        self.states[id].cleanup = Some(Box::new(Cleanup {
                            token,
                            group,
                            result,
                            stopped: false,
                            stop_post: true,
                        }));
                        self.set_phase(id, Phase::Cleaning);
                        self.deadline(id, Some(5_000));
                        self.cleanup(id, false);
                    } else {
                        let _ = group.kill();
                        self.append_stop_post_result(
                            id,
                            Some("unable to monitor ExecStopPost cgroup drain".into()),
                        );
                        self.append_stop_post_result(id, result);
                        self.continue_stop_post(id);
                    }
                }
            }
        } else {
            self.append_stop_post_result(id, result);
            self.continue_stop_post(id);
        }
    }

    fn append_stop_post_result(&mut self, id: usize, result: Option<String>) {
        if let Some(result) = result
            && let Some(run) = self.states[id].stop_state.post_mut()
        {
            run.result = Some(match run.result.take() {
                Some(previous) => format!("{previous}; {result}"),
                None => result,
            });
        }
    }

    fn continue_stop_post(&mut self, id: usize) {
        self.states[id].stop_post_index += 1;
        if usize::from(self.states[id].stop_post_index) < self.graph.units[id].stop_post.len() {
            self.set_phase(id, Phase::Stopping);
            self.launch_stop_post(id);
            return;
        }
        let Some(run) = self.states[id].stop_state.take_post() else {
            return;
        };
        self.states[id].set_flag(SERVICE_STOP_POST_DONE, true);
        self.deadline(id, None);
        self.finish_exit(id, run.result, run.stopped);
    }

    fn cleanup(&mut self, id: usize, expired: bool) {
        let Some(cleanup) = &self.states[id].cleanup else {
            return;
        };
        let empty = cleanup.group.populated().is_ok_and(|active| !active);
        if !empty && !expired {
            return;
        }
        let Some(cleanup) = self.states[id].cleanup.take() else {
            return;
        };
        self.remove_source(cleanup.token);
        if !self.states[id].stop_state.is_exec() {
            self.deadline(id, None);
        }
        if empty {
            let _ = cleanup.group.remove_if_empty();
        }
        let result = if empty {
            cleanup.result
        } else {
            Some("service cgroup failed to drain".into())
        };
        if cleanup.stop_post {
            self.append_stop_post_result(id, result);
            self.continue_stop_post(id);
            return;
        }
        if self.states[id].stop_state.is_exec() {
            if self.states[id]
                .stop_state
                .exec()
                .is_some_and(|run| run.hooks_done)
            {
                self.finish_exec_stop_run(id);
            }
            return;
        }
        self.finish_exit(id, result, cleanup.stopped);
    }

    fn notify_event(&mut self, token: u64, id: usize) {
        let exec = self.states[id]
            .process
            .as_ref()
            .and_then(|child| child.exec_status.map(NonZeroU64::get));
        let Some(exec) = exec else {
            return;
        };
        self.finish_exec(exec, false);
        if self.states[id]
            .process
            .as_ref()
            .is_some_and(|child| child.exec_status.is_some())
        {
            return;
        }
        let Some(Source::Notify(fd, id)) = self.sources.get(&token) else {
            return;
        };
        let id = *id;
        let mut msg = [0; 32];
        let (_, length) = match net::recv(fd, &mut msg[..], RecvFlags::TRUNC) {
            Ok(value) => value,
            Err(_) => return,
        };
        self.process_notify_packet(id, msg, length);
    }

    fn process_notify_packet(&mut self, id: usize, msg: [u8; 32], length: usize) {
        #[cfg(feature = "vm-reexec-test")]
        if msg.get(..length) == Some(b"WATCHDOG=1")
            && std::fs::read_to_string("/proc/cmdline").is_ok_and(|cmdline| {
                cmdline
                    .split_ascii_whitespace()
                    .any(|argument| argument == "rynit.vm-reexec-test=1")
            })
        {
            self.logs.push(
                self.started.elapsed().as_millis() as u64,
                id,
                "info",
                b"RYNIT_NOTIFY_EVENT_RECEIVED",
            );
        }
        match (msg.get(..length), self.states[id].phase) {
            (Some(b"READY=1"), Phase::Starting) if self.states[id].failure.is_none() => {
                self.mark_ready(id)
            }
            (Some(b"WATCHDOG=1"), Phase::Active) => {
                if let Some(ms) = self.graph.units[id].watchdog_ms {
                    self.deadline(id, Some(ms));
                }
            }
            _ => {}
        }
    }

    fn begin_shutdown(&mut self, action: Action) {
        if self.shutdown.is_some() {
            return;
        }
        let shutdown_deadline_ns = self.monotonic_ns_at(Instant::now() + Duration::from_secs(40));
        self.shutdown = Some((action, shutdown_deadline_ns));
        self.isolation = None;
        self.shutdown_pending = 0;
        self.shutdown_scheduler = self.prepare_shutdown_schedule();
        if !self.shutdown_scheduler {
            // The queue allocation fallback still needs the pending count for
            // shutdown completion. The normal path computes it while building
            // the reverse dependency queue below.
            self.shutdown_pending = self.states.iter().filter(|s| !s.phase.terminal()).count();
        }
        self.shutdown_dirty = !self.shutdown_scheduler;
        for id in 0..self.states.len() {
            if self.graph.units[id].kind != Kind::Automount
                && let Some(token) = self.states[id].watch.take()
            {
                self.remove_source(token.get());
            }
        }
        for id in 0..self.states.len() {
            if self.states[id].start_pre_group.is_some() {
                self.stop_single(id, true);
            }
        }
        if self.system {
            eprintln!("RYNIT_SHUTDOWN_BEGIN");
        }
    }

    /// Build an event-driven reverse dependency queue for shutdown. If memory
    /// is too constrained to reserve its bounded storage, the existing scan
    /// scheduler remains available as a no-allocation fallback.
    fn prepare_shutdown_schedule(&mut self) -> bool {
        let count = self.states.len();
        self.shutdown_blockers.clear();
        if self.shutdown_blockers.try_reserve_exact(count).is_err() {
            return false;
        }
        self.shutdown_ready.clear();
        if self.shutdown_ready.try_reserve_exact(count).is_err() {
            return false;
        }
        self.shutdown_queued.clear();
        if self.shutdown_queued.try_reserve_exact(count).is_err() {
            return false;
        }
        self.shutdown_blockers.resize(count, 0);
        self.shutdown_queued.resize(count, false);

        for id in 0..count {
            if !self.states[id].phase.terminal() {
                self.shutdown_pending += 1;
                for &dependency in &self.graph.prerequisites[id] {
                    let dependency = usize::from(dependency);
                    self.shutdown_blockers[dependency] += 1;
                }
            }
        }
        for &compact_id in self.graph.topo.iter().rev() {
            let id = usize::from(compact_id);
            if !self.states[id].phase.terminal() && self.shutdown_blockers[id] == 0 {
                self.shutdown_queued[id] = true;
                self.shutdown_ready.push(id);
            }
        }
        true
    }

    fn update_shutdown_schedule(&mut self, id: usize, was_terminal: bool, is_terminal: bool) {
        if !self.shutdown_scheduler || was_terminal == is_terminal {
            return;
        }
        if was_terminal {
            for &dependency in &self.graph.prerequisites[id] {
                let dependency = usize::from(dependency);
                self.shutdown_blockers[dependency] += 1;
            }
            if self.shutdown_blockers[id] == 0 {
                self.queue_shutdown_unit(id);
            }
            return;
        }

        for offset in 0..self.graph.prerequisites[id].len() {
            let dependency = usize::from(self.graph.prerequisites[id][offset]);
            let became_ready = {
                let blockers = &mut self.shutdown_blockers[dependency];
                debug_assert!(*blockers != 0, "shutdown blocker count underflow");
                if *blockers == 0 {
                    false
                } else {
                    *blockers -= 1;
                    *blockers == 0
                }
            };
            if became_ready && !self.states[dependency].phase.terminal() {
                self.queue_shutdown_unit(dependency);
            }
        }
    }

    fn queue_shutdown_unit(&mut self, id: usize) {
        if !self.shutdown_queued[id] {
            self.shutdown_queued[id] = true;
            self.shutdown_ready.push(id);
        }
    }

    fn advance_shutdown(&mut self) -> io::Result<bool> {
        let Some((action, end)) = self.shutdown else {
            return Ok(false);
        };
        if self.shutdown_scheduler {
            while let Some(id) = self.shutdown_ready.pop() {
                self.shutdown_queued[id] = false;
                if !self.states[id].phase.terminal() && self.shutdown_blockers[id] == 0 {
                    self.stop_single(id, true);
                }
            }
        } else if self.shutdown_dirty {
            self.shutdown_dirty = false;
            for index in (0..self.graph.topo.len()).rev() {
                let id = usize::from(self.graph.topo[index]);
                if !self.states[id].phase.terminal()
                    && self.graph.dependents[id]
                        .iter()
                        .all(|&dep| self.states[usize::from(dep)].phase.terminal())
                {
                    self.stop_single(id, true);
                }
            }
        }
        let timed_out = self.monotonic_ns_at(Instant::now()) >= end;
        if !timed_out && self.shutdown_pending != 0 {
            return Ok(false);
        }
        let managed_crypt = self
            .mounts
            .keys()
            .filter(|&&id| self.graph.units[id].kind == Kind::Crypt)
            .count();
        let forced = timed_out || managed_crypt != 0;
        if forced {
            if timed_out {
                eprintln!("RYNIT_SHUTDOWN_TIMEOUT_FORCED_KILL");
            }
            for state in &self.states {
                kill_tracked_forced_shutdown(state);
            }
        }
        if matches!(action, Action::Exit) {
            return Ok(true);
        }
        let mode = match action {
            Action::Poweroff => libc::RB_POWER_OFF,
            Action::Reboot => libc::RB_AUTOBOOT,
            Action::Halt => libc::RB_HALT_SYSTEM,
            Action::Exit => return Ok(true),
        };
        // SAFETY: the system manager verified that it is root PID 1. These
        // syscalls are reached only after an authenticated shutdown or signal.
        unsafe {
            libc::kill(-1, libc::SIGKILL);
            libc::sync();
        }
        let clean = match linux::unmount_for_shutdown() {
            Ok(()) => true,
            Err(err) => {
                eprintln!("rynit: root remount: {err}");
                false
            }
        };
        let managed_swaps = self
            .mounts
            .keys()
            .filter(|&&id| self.graph.units[id].kind == Kind::Swap)
            .count();
        let managed_mounts = self.mounts.len() - managed_swaps - managed_crypt;
        if self.graph.units.iter().any(|unit| unit.kind == Kind::Crypt) {
            eprintln!("RYNIT_CRYPT_SHUTDOWN managed_remaining={managed_crypt}");
        }
        if self.graph.units.iter().any(|unit| unit.kind == Kind::Swap) {
            eprintln!("RYNIT_SWAP_SHUTDOWN managed_remaining={managed_swaps}");
        }
        eprintln!(
            "RYNIT_SHUTDOWN_SYNCED forced={forced} root_read_only={clean} managed_mounts_remaining={managed_mounts}"
        );
        // SAFETY: shutdown authorization and PID 1 checks are above.
        unsafe {
            if libc::reboot(mode) < 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(true)
    }

    fn expire_exec_stop(&mut self, id: usize) {
        if !self.states[id].stop_state.is_exec() {
            return;
        }
        self.states[id].set_flag(SERVICE_STOP_TIMED_OUT, true);
        if let Some(child) = &self.states[id].hook_process {
            child.signal(Signal::KILL);
        }
        if let Some(child) = &self.states[id].process {
            child.signal(Signal::KILL);
        }
        if let Some(cleanup) = &self.states[id].stop_exec_cleanup {
            let _ = cleanup.group.kill();
        }
        self.cleanup_stop_exec(id, true);
    }

    fn expire(&mut self) {
        if self.deadlines.is_empty() && self.reload_deadlines.is_empty() && self.clients.is_empty()
        {
            return;
        }
        let now_ns = self.monotonic_ns_at(Instant::now());
        while let Some((when_ns, id)) = self.deadlines.peek() {
            if when_ns > now_ns {
                break;
            }
            let _ = self.deadlines.pop_first();
            self.states[id].set_deadline_timestamp(None);
            match self.states[id].phase {
                Phase::Backoff => {
                    self.states[id].failure = None;
                    self.set_phase(id, Phase::Waiting);
                    self.schedule(id);
                }
                Phase::Active if self.graph.units[id].kind == Kind::Path => self.fire_path(id),
                Phase::Active if self.graph.units[id].kind == Kind::Socket => self.arm_socket(id),
                Phase::Active if self.graph.units[id].kind == Kind::Automount => {
                    self.automount_timer(id)
                }
                Phase::Starting | Phase::Active | Phase::Stopping => {
                    if self.states[id].phase != Phase::Stopping {
                        let starting = self.states[id].phase == Phase::Starting;
                        self.states[id].store_failure(if starting {
                            "startup timed out".into()
                        } else {
                            "watchdog timed out".into()
                        });
                        self.states[id].exit_class = if starting {
                            ExitClass::Timeout
                        } else {
                            ExitClass::Watchdog
                        };
                        // Preserve desired state and the timeout reason for restart policy.
                        if let Some(child) = &self.states[id].process {
                            child.signal(Signal::KILL);
                        }
                        if let Some(child) = &self.states[id].hook_process {
                            child.signal(Signal::KILL);
                        }
                        if let Some(child) = &self.states[id].start_post_process {
                            child.signal(Signal::KILL);
                        }
                        if self.states[id].start_pre_cleanup.is_some() {
                            if let Some(cleanup) = &self.states[id].start_pre_cleanup {
                                let _ = cleanup.group.kill();
                            }
                            self.finish_start_pre_cleanup(id, true);
                        }
                    } else {
                        self.expire_exec_stop(id);
                        if self.graph.units[id].kind.is_storage_job() {
                            self.states[id].store_failure("storage stop timed out".into());
                        }
                        if self.states[id].stop_state.is_post() {
                            self.states[id].set_flag(SERVICE_STOP_POST_TIMED_OUT, true);
                        }
                        if let Some(child) = &self.states[id].process {
                            child.signal(Signal::KILL);
                        }
                        if let Some(child) = &self.states[id].hook_process {
                            child.signal(Signal::KILL);
                        }
                        if let Some(child) = &self.states[id].start_post_process {
                            child.signal(Signal::KILL);
                        }
                        if self.states[id].start_pre_cleanup.is_some() {
                            if let Some(cleanup) = &self.states[id].start_pre_cleanup {
                                let _ = cleanup.group.kill();
                            }
                            self.finish_start_pre_cleanup(id, true);
                        }
                        if self.states[id].cleanup.is_some() {
                            self.cleanup(id, true);
                        }
                    }
                }
                Phase::Cleaning => {
                    self.expire_exec_stop(id);
                    if self.states[id].cleanup.is_some() {
                        self.cleanup(id, true);
                    }
                }
                _ => {}
            }
        }
        while let Some((when_ns, id)) = self.reload_deadlines.peek() {
            if when_ns > now_ns {
                break;
            }
            let _ = self.reload_deadlines.pop_first();
            self.states[id].set_reload_deadline_timestamp(None);
            if let Some(process) = &self.states[id].reload_process {
                process.signal(Signal::KILL);
                self.states[id].reload_result = Some((1, "ExecReload timed out".into()));
            }
        }
        while let Some(&(when_ns, token)) = self.clients.first() {
            if when_ns > now_ns {
                break;
            }
            self.clients.remove(&(when_ns, token));
            if let Some(Source::Client(client)) = self.remove_source(token)
                && client.goal.is_some()
            {
                ipc::respond(client.fd, 1, "unit job timed out\n");
            }
        }
    }

    pub(super) fn remove_source(&mut self, token: u64) -> Option<Source> {
        let source = self.sources.get(&token)?;
        unregister_source(&self.epoll, source.fd());
        self.sources.remove(&token)
    }

    fn event_loop(&mut self) -> io::Result<()> {
        let mut events = try_vec_with_capacity(64)?;
        let mut timeouts_ready = false;
        #[cfg(feature = "epoll-diagnostics")]
        let mut epoll_diagnostics = EpollDiagnostics::default();
        #[cfg(feature = "epoll-diagnostics")]
        let mut epoll_diagnostics_reported = false;
        #[cfg(feature = "epoll-diagnostics")]
        let epoll_diagnostics_started = Instant::now();
        let immediate = rustix::time::Timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        loop {
            let now_ns = self.monotonic_ns_at(Instant::now());
            let _ = self
                .listener_backoff
                .resume_if_due(&self.epoll, &self.listener, now_ns)?;
            #[cfg(debug_assertions)]
            if let Err(error) = self.audit_descriptor_manifest() {
                return Err(io::Error::other(format!(
                    "manager descriptor handoff manifest audit failed: {error}"
                )));
            }
            if self.reap_more {
                self.reap();
            }
            if std::mem::take(&mut timeouts_ready) {
                self.expire();
            }
            self.advance_isolation();
            self.launch_ready();
            if self.advance_shutdown()? {
                return Ok(());
            }
            let unmounts_ready = self.launch_unmounts();
            self.complete_jobs();
            self.complete_log_waiters();
            let next_ns = [
                self.deadlines.peek().map(|(at_ns, _)| at_ns),
                self.reload_deadlines.peek().map(|(at_ns, _)| at_ns),
                self.clients.first().map(|&(at, _)| at),
                self.shutdown.map(|(_, at_ns)| at_ns),
                self.listener_backoff.deadline(),
            ]
            .into_iter()
            .flatten()
            .min();
            let armed_ns = next_ns.unwrap_or(u64::MAX);
            if self.armed_monotonic_ns != armed_ns {
                linux::arm_timer(&self.timer, next_ns)?;
                self.armed_monotonic_ns = armed_ns;
            }
            let work = self.reap_more
                || unmounts_ready
                || (self.starting < self.effective_jobs
                    && self.shutdown.is_none()
                    && (!self.ready.is_empty() || self.storage_candidate().is_some()));
            match epoll::wait(
                &self.epoll,
                rustix::buffer::spare_capacity(&mut events),
                work.then_some(&immediate),
            ) {
                Ok(_) => {}
                Err(rustix::io::Errno::INTR) => continue,
                Err(err) => return Err(err.into()),
            }
            #[cfg(feature = "epoll-diagnostics")]
            epoll_diagnostics.record_wait(work, events.len());
            for event in events.drain(..) {
                let token = event.data.u64();
                #[cfg(feature = "epoll-diagnostics")]
                {
                    let (kind, unit) = self.epoll_source_details(token);
                    // Copy the packed field before calling a method on it.
                    let flags = event.flags;
                    epoll_diagnostics.record_event(token, kind, unit, flags.bits());
                }
                match token {
                    SIGNAL => self.read_signals(),
                    TIMER => {
                        let _ = rustix::io::read(&self.timer, &mut [0; 8][..]);
                        self.armed_monotonic_ns = u64::MAX;
                        timeouts_ready = true;
                    }
                    LISTENER => self.accept_clients()?,
                    _ => {
                        let started = self.started;
                        let started_monotonic_ns = self.started_monotonic_ns;
                        let source_event = {
                            let sources = &mut self.sources;
                            let states = &self.states;
                            let logs = &mut self.logs;
                            match sources.get_mut(&token) {
                                Some(Source::Log(reader)) => {
                                    SourceEvent::Log(child::read_log_event(
                                        logs,
                                        reader,
                                        started,
                                        started_monotonic_ns,
                                    ))
                                }
                                Some(Source::Exec(status)) => {
                                    if let Some(result) = status.read() {
                                        SourceEvent::ExecComplete(status.unit, result)
                                    } else {
                                        SourceEvent::Ignore
                                    }
                                }
                                Some(Source::Notify(fd, id)) => {
                                    let id = *id;
                                    let exec_pending = states[id]
                                        .process
                                        .as_ref()
                                        .is_some_and(|child| child.exec_status.is_some());
                                    if exec_pending {
                                        SourceEvent::NotifyExec(id)
                                    } else {
                                        let mut msg = [0; 32];
                                        match net::recv(fd, &mut msg[..], RecvFlags::TRUNC) {
                                            Ok((_, length)) => {
                                                SourceEvent::NotifyMessage(id, msg, length)
                                            }
                                            Err(_) => SourceEvent::Ignore,
                                        }
                                    }
                                }
                                Some(Source::Cgroup(_, id)) => SourceEvent::Cgroup(*id),
                                Some(Source::Activation(_, id)) => SourceEvent::Activation(*id),
                                Some(Source::Client(_)) => SourceEvent::Client,
                                Some(Source::LogWaiter(..)) => SourceEvent::LogWaiter,
                                None => SourceEvent::Missing,
                            }
                        };
                        match source_event {
                            SourceEvent::Missing | SourceEvent::Ignore => {}
                            SourceEvent::Log(read) => {
                                if read == LogRead::Closed {
                                    self.remove_source(token);
                                }
                            }
                            SourceEvent::ExecComplete(id, result) => {
                                self.finish_exec_result(token, id, result, false)
                            }
                            SourceEvent::NotifyExec(id) => self.notify_event(token, id),
                            SourceEvent::NotifyMessage(id, msg, length) => {
                                self.process_notify_packet(id, msg, length);
                            }
                            SourceEvent::Cgroup(id) => {
                                if self.states[id].start_pre_cleanup.is_some() {
                                    self.finish_start_pre_cleanup(id, false);
                                } else if self.states[id]
                                    .stop_exec_cleanup
                                    .as_ref()
                                    .is_some_and(|cleanup| cleanup.token == token)
                                {
                                    self.cleanup_stop_exec(id, false);
                                } else {
                                    self.cleanup(id, false);
                                }
                            }
                            SourceEvent::Activation(id) => {
                                self.activation_event(token, id, event.flags)
                            }
                            SourceEvent::Client => self.client_event(token),
                            SourceEvent::LogWaiter => {
                                self.log_waiters.remove(&token);
                                self.remove_source(token);
                            }
                        }
                    }
                }
            }
            #[cfg(feature = "epoll-diagnostics")]
            if !epoll_diagnostics_reported
                && epoll_diagnostics_started.elapsed() >= Duration::from_secs(1)
            {
                epoll_diagnostics.report(
                    &self.graph,
                    epoll_diagnostics_started.elapsed().as_millis() as u64,
                );
                epoll_diagnostics_reported = true;
            }
            if let Some(error) = self.reexec_fatal.take() {
                return Err(io::Error::other(error));
            }
        }
    }

    #[cfg(feature = "epoll-diagnostics")]
    fn epoll_source_details(&self, token: u64) -> (&'static str, Option<usize>) {
        match token {
            SIGNAL => ("signal", None),
            TIMER => ("timer", None),
            LISTENER => ("control-listener", None),
            _ => match self.sources.get(&token) {
                Some(Source::Log(_)) => ("log", None),
                Some(Source::Exec(_)) => ("exec", None),
                Some(Source::Notify(_, id)) => ("notify", Some(*id)),
                Some(Source::Client(_)) => ("client", None),
                Some(Source::LogWaiter(_, _)) => ("log-waiter", None),
                Some(Source::Cgroup(_, id)) => ("cgroup", Some(*id)),
                Some(Source::Activation(_, id)) => ("activation", Some(*id)),
                None => ("missing", None),
            },
        }
    }

    fn read_signals(&mut self) {
        if let Ok(signals) = linux::wait_signals(self.signal.as_fd()) {
            for signal in signals {
                match signal as i32 {
                    libc::SIGCHLD => self.reap(),
                    #[cfg(feature = "pgo-dump")]
                    libc::SIGUSR2 => {
                        // This symbol is provided by LLVM's profile runtime in
                        // builds compiled with -C profile-generate. It is only
                        // linked into the explicitly instrumented training
                        // binary; normal releases do not include this branch.
                        // SAFETY: this runs in the single-threaded event loop,
                        // after signalfd consumed SIGUSR2, not in a signal
                        // handler. LLVM owns and synchronizes its profile map.
                        let result = unsafe { __llvm_profile_write_file() };
                        if result == 0 {
                            eprintln!("RYNIT_PGO_PROFILE_DUMP_COMPLETE");
                        } else {
                            eprintln!("rynit: LLVM profile dump failed ({result})");
                        }
                    }
                    libc::SIGHUP => {
                        if let Err(err) = self.reload() {
                            eprintln!("rynit: reload: {err}");
                        }
                    }
                    libc::SIGTERM | libc::SIGPWR | libc::SIGINT => {
                        let action = if !self.system {
                            Action::Exit
                        } else if signal as i32 == libc::SIGINT {
                            Action::Reboot
                        } else {
                            Action::Poweroff
                        };
                        self.begin_shutdown(action);
                    }
                    _ => {}
                }
            }
        }
    }
}

pub fn emergency_shell() -> ! {
    use std::process::{Command, Stdio};
    if std::process::id() == 1 {
        let _ = Command::new("/usr/bin/sulogin")
            .arg("/dev/console")
            .stdin(Stdio::inherit())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .status();
        loop {
            // SAFETY: pause has no arguments or memory accesses. The kernel
            // remains in control if the authenticated recovery program exits.
            unsafe {
                libc::pause();
            }
        }
    }
    std::process::exit(1);
}

pub fn user_config() -> io::Result<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".config")))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "XDG_CONFIG_HOME or HOME is required",
            )
        })?;
    Ok(base.join("rynit/user"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustix::buffer::spare_capacity;
    use rustix::event::epoll::EventData;
    use std::os::fd::AsRawFd;
    use std::os::unix::process::ExitStatusExt;
    use std::process::Command;

    #[test]
    fn manager_capacity_helpers_report_impossible_reservations() {
        assert!(try_vec_with_capacity::<u8>(usize::MAX).is_err());
        assert_eq!(try_filled_vec(8, false).unwrap(), vec![false; 8]);
        let names = [
            String::from("first.service"),
            String::from("second.service"),
        ];
        assert_eq!(try_clone_strings(names.iter()).unwrap(), names);
    }

    #[test]
    fn source_removal_unregisters_epoll_interest_while_a_duplicate_fd_is_open() {
        let (reader, writer) = rustix::pipe::pipe().unwrap();
        let duplicate = rustix::io::dup(&reader).unwrap();
        let epoll = epoll::create(epoll::CreateFlags::CLOEXEC).unwrap();
        epoll::add(&epoll, &reader, EventData::new_u64(1), E::IN).unwrap();
        rustix::io::write(&writer, b"ready").unwrap();

        let immediate = rustix::time::Timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        let mut events: Vec<epoll::Event> = Vec::with_capacity(1);
        assert_eq!(
            epoll::wait(&epoll, spare_capacity(&mut events), Some(&immediate)).unwrap(),
            1
        );

        unregister_source(&epoll, reader.as_fd());
        drop(reader);
        events.clear();
        assert_eq!(
            epoll::wait(&epoll, spare_capacity(&mut events), Some(&immediate)).unwrap(),
            0
        );
        let mut byte = [0; 1];
        assert_eq!(rustix::io::read(&duplicate, &mut byte).unwrap(), 1);
    }

    #[test]
    #[cfg(target_arch = "x86_64")]
    fn event_sources_keep_compact_log_severity() {
        assert_eq!(std::mem::size_of::<LogReader>(), 48);
        assert_eq!(std::mem::size_of::<Source>(), 48);
    }

    #[test]
    fn startup_source_capacity_counts_each_common_source_producer() {
        let simple = config::Unit::parse(
            "simple.service",
            "[Service]\nExecStart=/usr/bin/true\n",
            PathBuf::new(),
        )
        .unwrap();
        let notify = config::Unit::parse(
            "notifier.service",
            "[Service]\nType=notify\nExecStart=/usr/bin/true\nExecStartPost=/usr/bin/true\n",
            PathBuf::new(),
        )
        .unwrap();
        let timer =
            config::Unit::parse("timer.timer", "[Timer]\nOnBootSec=1s\n", PathBuf::new()).unwrap();
        let mut storage = simple.clone();
        storage.kind = config::Kind::Mount;

        let capacity = MAX_CLIENTS
            + source_capacity_for_unit(&simple, true, true)
            + source_capacity_for_unit(&notify, true, true)
            + source_capacity_for_unit(&timer, true, true)
            + source_capacity_for_unit(&storage, true, true);
        // 32 IPC clients, three simple-service sources, seven notify/hook
        // sources, one activation source, and two storage-worker sources.
        assert_eq!(capacity, 45);
        assert_eq!(source_capacity_for_unit(&simple, false, false), 2);
        assert_eq!(source_capacity_for_unit(&simple, true, false), 2);
        assert_eq!(source_capacity_for_unit(&simple, true, true), 3);
        assert_eq!(source_capacity_for_unit(&storage, true, false), 2);
    }

    #[test]
    fn mask_bitset_allocates_lazily_and_trims_after_unmask() {
        let mut index = Vec::new();
        set_mask_bit(&mut index, 129, true);
        set_mask_bit(&mut index, 63, true);
        assert_eq!(index.len(), 3);
        assert_ne!(index[2] & (1u64 << 1), 0);
        assert_ne!(index[0] & (1u64 << 63), 0);

        set_mask_bit(&mut index, 129, false);
        assert_eq!(index.len(), 1);
        set_mask_bit(&mut index, 63, false);
        assert!(index.is_empty());
    }

    #[test]
    fn packed_service_flags_update_independently_and_take_one_bit() {
        let mut state = Service::default();
        assert!(
            std::mem::size_of::<StopState>()
                < std::mem::size_of::<Option<StopRun>>()
                    + std::mem::size_of::<Option<StopPostRun>>()
        );
        assert!(!state.flag(SERVICE_DESIRED));
        state.set_flag(SERVICE_DESIRED, true);
        state.set_flag(SERVICE_START_SUCCEEDED, true);
        state.set_flag(SERVICE_STOP_TIMED_OUT, true);
        assert!(state.flag(SERVICE_DESIRED));
        assert!(state.flag(SERVICE_START_SUCCEEDED));
        assert!(state.take_flag(SERVICE_STOP_TIMED_OUT));
        assert!(!state.flag(SERVICE_STOP_TIMED_OUT));
        assert!(state.flag(SERVICE_DESIRED));
        assert!(state.flag(SERVICE_START_SUCCEEDED));
        state.set_flag(SERVICE_DESIRED, false);
        assert!(!state.flag(SERVICE_DESIRED));
        assert!(state.flag(SERVICE_START_SUCCEEDED));
    }

    #[test]
    fn stop_state_reuses_one_slot_and_returns_to_idle_after_post_hook() {
        let mut state = StopState::Exec(StopRun {
            result: None,
            hooks_done: false,
            main_exited: false,
        });
        assert!(state.is_exec());
        assert!(state.exec().is_some());
        assert!(state.post_mut().is_none());

        state = StopState::Post(StopPostRun {
            result: Some("stop hook failed".into()),
            stopped: true,
        });
        let post = state.take_post().expect("stop-post state is present");
        assert_eq!(post.result.as_deref(), Some("stop hook failed"));
        assert!(post.stopped);
        assert!(state.is_idle());
    }

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn x86_64_service_state_keeps_compact_lifecycle_layout() {
        assert_eq!(std::mem::size_of::<Option<StopRun>>(), 32);
        assert_eq!(std::mem::size_of::<Option<StopPostRun>>(), 32);
        assert_eq!(std::mem::size_of::<StopState>(), 40);
        assert_eq!(std::mem::size_of::<Option<u64>>(), 16);
        assert_eq!(std::mem::size_of::<Option<NonZeroU64>>(), 8);
        assert_eq!(std::mem::size_of::<Service>(), 352);
    }

    #[test]
    fn start_timestamp_presence_keeps_zero_distinct_from_missing() {
        let mut state = Service::default();
        assert_eq!(state.start_timestamp(), None);
        state.set_start_timestamp(Some(0));
        assert_eq!(state.start_timestamp(), Some(0));
        state.set_start_timestamp(Some(u64::MAX - 1));
        assert_eq!(state.start_timestamp(), Some(u64::MAX - 1));
        state.set_start_timestamp(None);
        assert_eq!(state.start_timestamp(), None);
    }

    #[test]
    fn deadline_presence_keeps_zero_distinct_from_missing() {
        let mut state = Service::default();
        assert_eq!(state.deadline_timestamp(), None);
        assert_eq!(state.reload_deadline_timestamp(), None);

        state.set_deadline_timestamp(Some(0));
        state.set_reload_deadline_timestamp(Some(u64::MAX - 1));
        assert_eq!(state.deadline_timestamp(), Some(0));
        assert_eq!(state.reload_deadline_timestamp(), Some(u64::MAX - 1));

        assert_eq!(state.take_deadline_timestamp(), Some(0));
        state.set_reload_deadline_timestamp(None);
        assert_eq!(state.deadline_timestamp(), None);
        assert_eq!(state.reload_deadline_timestamp(), None);
    }

    #[test]
    fn mask_index_uses_compact_words_across_unit_boundaries() {
        let units = (0..130)
            .map(|id| {
                crate::config::Unit::parse(
                    &format!("unit-{id:03}.service"),
                    "[Service]\nExecStart=/bin/true",
                    PathBuf::new(),
                )
                .unwrap()
            })
            .collect();
        let graph = Graph::compile(units).unwrap();
        let masked = [
            "unit-000.service",
            "unit-063.service",
            "unit-064.service",
            "unit-129.service",
            "missing.service",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect();

        let index = mask_index(&graph, &masked).unwrap();
        assert_eq!(index.len(), 3);
        assert!(index.capacity() >= graph.units.len().div_ceil(u64::BITS as usize));
        for name in [
            "unit-000.service",
            "unit-063.service",
            "unit-064.service",
            "unit-129.service",
        ] {
            let id = graph.lookup(name).unwrap();
            assert_ne!(
                index[id / u64::BITS as usize] & (1u64 << (id % u64::BITS as usize)),
                0
            );
        }
        assert_eq!(index.iter().map(|word| word.count_ones()).sum::<u32>(), 4);
    }

    #[test]
    fn accepted_socket_queue_is_lazily_boxed_and_preserves_fifo_order() {
        let mut state = Service::default();
        let inline_queue_size = std::mem::size_of::<VecDeque<OwnedFd>>();
        let lazy_slot_size = std::mem::size_of_val(&state.socket_connections);
        assert_eq!(lazy_slot_size, std::mem::size_of::<usize>());
        assert!(inline_queue_size >= lazy_slot_size + 2 * std::mem::size_of::<usize>());
        assert_eq!(state.accepted_connection_count(), 0);
        assert!(state.socket_connections.is_none());

        let (first, _first_peer) = rustix::pipe::pipe().expect("first connection fixture");
        let (second, _second_peer) = rustix::pipe::pipe().expect("second connection fixture");
        let first_fd = first.as_raw_fd();
        let second_fd = second.as_raw_fd();
        state.queue_accepted_connection(first);
        state.queue_accepted_connection(second);
        assert_eq!(state.accepted_connection_count(), 2);
        assert_eq!(
            state
                .take_accepted_connection()
                .expect("first queued descriptor")
                .as_raw_fd(),
            first_fd
        );
        assert_eq!(
            state
                .take_accepted_connection()
                .expect("second queued descriptor")
                .as_raw_fd(),
            second_fd
        );
        assert!(!state.has_accepted_connections());
        state.clear_accepted_connections();
        assert!(state.socket_connections.is_none());
    }

    #[test]
    fn sparse_result_messages_use_compact_service_slots() {
        let state = Service::default();
        assert_eq!(
            std::mem::size_of_val(&state.start_post_main_result),
            std::mem::size_of::<Option<Box<str>>>()
        );
        assert_eq!(
            std::mem::size_of_val(&state.reload_result),
            std::mem::size_of::<Option<(u8, Box<str>)>>()
        );
        assert!(
            std::mem::size_of_val(&state.start_post_main_result)
                < std::mem::size_of::<Option<String>>()
        );
        assert!(
            std::mem::size_of_val(&state.reload_result)
                < std::mem::size_of::<Option<(u8, String)>>()
        );
        assert!(std::mem::size_of_val(&state.failure) < std::mem::size_of::<Option<String>>());
    }

    #[test]
    fn activation_watch_token_uses_the_nonzero_niche() {
        assert_eq!(
            std::mem::size_of::<Option<NonZeroU64>>(),
            std::mem::size_of::<u64>()
        );
        assert_eq!(
            std::mem::size_of::<Option<u64>>(),
            2 * std::mem::size_of::<u64>()
        );
        assert_eq!(
            std::mem::size_of_val(&Service::default().watch),
            std::mem::size_of::<u64>()
        );
    }

    #[test]
    fn bounded_hook_indexes_use_one_byte_each() {
        assert!(MAX_HOOK_COMMANDS <= u8::MAX as usize);
        let state = Service::default();
        assert_eq!(std::mem::size_of_val(&state.start_pre_index), 1);
        assert_eq!(std::mem::size_of_val(&state.start_post_index), 1);
        assert_eq!(std::mem::size_of_val(&state.stop_index), 1);
        assert_eq!(std::mem::size_of_val(&state.stop_post_index), 1);
    }

    #[test]
    fn compact_timing_slots_preserve_presence_and_all_u64_values() {
        assert!(std::mem::size_of::<TimingData>() <= 4 * std::mem::size_of::<u64>());
        assert!(std::mem::size_of::<TimingData>() < 3 * std::mem::size_of::<Option<u64>>());
        if std::mem::size_of::<usize>() == 8 {
            assert_eq!(std::mem::size_of::<TimingData>(), 32);
            assert_eq!(3 * std::mem::size_of::<Option<u64>>(), 48);
        }
        let mut timings = TimingData::default();
        assert_eq!(timings.start_at_ms(), None);
        assert_eq!(timings.ready_at_ms(), None);
        assert_eq!(timings.observed_runtime_us(), None);

        for value in [0, 1, u64::MAX] {
            timings.set_start_at_ms(Some(value));
            timings.set_ready_at_ms(Some(value));
            timings.set_observed_runtime_us(Some(value));
            assert_eq!(timings.start_at_ms(), Some(value));
            assert_eq!(timings.ready_at_ms(), Some(value));
            assert_eq!(timings.observed_runtime_us(), Some(value));
        }

        timings.set_start_at_ms(None);
        timings.set_ready_at_ms(None);
        timings.set_observed_runtime_us(None);
        assert_eq!(timings.start_at_ms(), None);
        assert_eq!(timings.ready_at_ms(), None);
        assert_eq!(timings.observed_runtime_us(), None);
    }

    #[test]
    fn restart_backoff_doubles_configured_base_and_is_bounded() {
        assert_eq!(Manager::restart_delay(100, 1, 900_000), 100);
        assert_eq!(Manager::restart_delay(100, 2, 900_000), 200);
        assert_eq!(Manager::restart_delay(100, 6, 900_000), 3_200);
        assert_eq!(
            Manager::restart_delay(500_000, 2, 900_000),
            MAX_RESTART_DELAY_MS
        );
        assert_eq!(Manager::restart_delay(100, 4, 250), 250);
        assert_eq!(Manager::restart_delay(0, 1, 900_000), 1);
    }

    #[cfg(feature = "epoll-diagnostics")]
    #[test]
    fn epoll_diagnostics_counts_source_revisits_and_wait_results() {
        let mut diagnostic = EpollDiagnostics::default();
        diagnostic.record_wait(false, 1);
        diagnostic.record_wait(true, 0);
        diagnostic.record_event(7, "exec", Some(3), 0x01);
        diagnostic.record_event(7, "exec", Some(3), 0x11);
        diagnostic.record_event(8, "timer", None, 0x01);

        assert_eq!(diagnostic.waits, 2);
        assert_eq!(diagnostic.nonblocking_waits, 1);
        assert_eq!(diagnostic.empty_returns, 1);
        assert_eq!(diagnostic.returned_events, 1);
        assert_eq!(diagnostic.sources.len(), 2);
        assert_eq!(diagnostic.sources[&7].count, 2);
        assert_eq!(diagnostic.sources[&7].flags_or, 0x11);
        assert_eq!(diagnostic.sources[&7].last_flags, 0x11);
        assert_eq!(diagnostic.sources[&7].kind, "exec");
        assert_eq!(diagnostic.sources[&7].unit, Some(3));
    }

    #[test]
    fn forced_shutdown_kills_every_tracked_process_role() {
        let mut children = Vec::new();
        let mut states = Vec::with_capacity(6);
        for slot in 0..6 {
            let mut state = Service::default();
            let child = Command::new("/usr/bin/sleep")
                .arg("30")
                .spawn()
                .expect("spawn shutdown process fixture");
            let pid = Pid::from_raw(child.id() as i32).expect("child PID is nonzero");
            let process = Process::test_process(pid);
            match slot {
                0 => state.process = Some(process),
                1 | 3 | 4 => state.hook_process = Some(Box::new(process)),
                2 => state.start_post_process = Some(Box::new(process)),
                _ => state.reload_process = Some(Box::new(process)),
            }
            states.push(state);
            children.push(child);
        }

        for state in &states {
            kill_tracked_forced_shutdown(state);
        }
        for mut child in children {
            let status = child.wait().expect("reap killed shutdown fixture");
            assert_eq!(status.signal(), Some(libc::SIGKILL));
        }
    }
}
