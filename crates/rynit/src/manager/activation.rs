use super::automount::Automount;
use super::socket::{self, Listener};
use super::{Manager, Phase, Source};
use crate::config::{Calendar, Kind, PathMode, PathSpec, TimerSpec, Trigger};
use crate::reexec::{
    AutomountWatchRecord, MAX_PATH_NAME_BYTES, PATH_MONITOR_RECORD_LEN, PATH_ROUTE_RECORD_LEN,
    PATH_WATCH_RECORD_LEN, PathMonitorRecord, PathRouteRecord, PathWatchRecord, SocketWatchRecord,
    TimerWatchRecord,
};
use rustix::event::epoll::EventFlags as E;
use rustix::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
use rustix::fs::inotify::{self, ReadFlags as R, WatchFlags as W};
use rustix::fs::{self, AtFlags, Mode, OFlags, RawDir, SeekFrom};
use rustix::io::Errno;
use rustix::time::{
    self, ClockId, Itimerspec, TimerfdClockId, TimerfdFlags, TimerfdTimerFlags, Timespec,
};
use std::ffi::{CStr, CString, OsStr, OsString};
use std::fs::{self as std_fs, DirBuilder, File, OpenOptions};
use std::io::{self, Read, Write};
use std::mem::MaybeUninit;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

const NANOSECONDS_PER_MS: u64 = 1_000_000;
const NANOSECONDS_PER_SEC: u64 = 1_000_000_000;
const PATH_INTERVAL: Duration = Duration::from_millis(100);
const MAX_GLOB_WATCHES: usize = 1024;
const MAX_GLOB_DIRECTORIES: usize = 256;
const MAX_GLOB_ENTRIES: usize = 65_536;

pub(super) enum Watch {
    Timer(Timer),
    Path(PathWatch),
    Socket(Listener),
    Automount(Automount),
}

impl Watch {
    pub(super) fn fd(&self) -> BorrowedFd<'_> {
        match self {
            Self::Timer(timer) => timer.fd.as_fd(),
            Self::Path(path) => path.fd.as_fd(),
            Self::Socket(listener) => listener.fd(),
            Self::Automount(auto) => auto.fd(),
        }
    }

    pub(super) fn raw_fds(&self) -> [Option<std::os::fd::RawFd>; 2] {
        match self {
            Self::Timer(timer) => [Some(timer.fd.as_raw_fd()), None],
            Self::Path(path) => [Some(path.fd.as_raw_fd()), None],
            Self::Socket(listener) => [Some(listener.fd().as_raw_fd()), None],
            Self::Automount(auto) => [
                Some(auto.events.as_raw_fd()),
                Some(auto.control.as_raw_fd()),
            ],
        }
    }

    pub(super) fn descriptor_role(&self, index: usize) -> &'static str {
        if index == 0 && matches!(self, Self::Timer(_)) {
            "timer-watch"
        } else if index == 0 {
            "activation-watch"
        } else {
            "activation-control"
        }
    }

    pub(super) fn path_subject_fds(&self) -> impl Iterator<Item = (bool, std::os::fd::RawFd)> + '_ {
        self.path_subject_fds_inner()
    }

    pub(super) fn path_watch_snapshot(
        &self,
        source: u64,
        unit: u32,
        now_monotonic_ns: u64,
    ) -> io::Result<Option<PathWatchRecord>> {
        let Self::Path(path) = self else {
            return Ok(None);
        };
        if path.monitors.len() != path.observed.len() {
            return Err(io::Error::other(
                "path watcher monitor and observed-state counts differ",
            ));
        }
        path.handoff_snapshot_size()?;
        let last_fire_monotonic_ns = path
            .last_fire_timestamp()
            .map_or(u64::MAX, |last_fire| last_fire.min(now_monotonic_ns));
        let mut monitors = Vec::new();
        monitors
            .try_reserve_exact(path.monitors.len())
            .map_err(io::Error::other)?;
        for (monitor, observed) in path.monitors.iter().zip(&path.observed) {
            let subject_parent_fd = monitor
                .subject
                .as_ref()
                .map(|subject| {
                    u32::try_from(subject.parent.as_raw_fd())
                        .map_err(|_| io::Error::other("invalid path parent descriptor"))
                })
                .transpose()?;
            let subject_directory_fd = monitor
                .subject
                .as_ref()
                .and_then(|subject| subject.directory.as_ref())
                .map(|fd| {
                    u32::try_from(fd.as_raw_fd())
                        .map_err(|_| io::Error::other("invalid path directory descriptor"))
                })
                .transpose()?;
            let mut routes = Vec::new();
            routes
                .try_reserve_exact(monitor.routes.len())
                .map_err(io::Error::other)?;
            for route in &monitor.routes {
                routes.push(PathRouteRecord {
                    watch_descriptor: route.wd,
                    child: route
                        .child
                        .as_ref()
                        .map(|name| try_copy_bytes(name.as_bytes()))
                        .transpose()?,
                    glob: route
                        .glob
                        .as_ref()
                        .map(|pattern| try_copy_bytes(pattern.as_bytes()))
                        .transpose()?,
                    terminal: route.terminal,
                });
            }
            monitors.push(PathMonitorRecord {
                observed: *observed,
                subject_parent_fd,
                subject_directory_fd,
                routes,
            });
        }
        Ok(Some(PathWatchRecord {
            source,
            unit,
            last_fire_monotonic_ns,
            monitors,
        }))
    }

    pub(super) fn path_watch_snapshot_size(&self) -> io::Result<Option<(usize, usize, usize)>> {
        let Self::Path(path) = self else {
            return Ok(None);
        };
        path.handoff_snapshot_size().map(Some)
    }

    pub(super) fn socket_watch_snapshot(
        &self,
        source: u64,
        unit: u32,
        target: u32,
    ) -> Option<SocketWatchRecord> {
        let Self::Socket(listener) = self else {
            return None;
        };
        let (armed, bound_path) = listener.handoff_identity();
        Some(SocketWatchRecord {
            source,
            unit,
            target,
            armed,
            bound_path,
        })
    }

    pub(super) fn automount_watch_snapshot(
        &self,
        source: u64,
        unit: u32,
        now_monotonic_ns: u64,
    ) -> Option<AutomountWatchRecord> {
        let Self::Automount(automount) = self else {
            return None;
        };
        let (request, last_attempt) = automount.handoff_state();
        let (request_kind, request_token) = match request {
            None => (0, 0),
            Some(crate::autofs::Request::Mount(token)) => (1, token),
            Some(crate::autofs::Request::Expire(token)) => (2, token),
        };
        let last_attempt_monotonic_ns =
            last_attempt.map_or(u64::MAX, |timestamp| timestamp.min(now_monotonic_ns));
        Some(AutomountWatchRecord {
            source,
            unit,
            request_kind,
            request_token,
            last_attempt_monotonic_ns,
        })
    }

    pub(super) fn timer_watch_snapshot(
        &self,
        source: u64,
        unit: u32,
    ) -> io::Result<Option<TimerWatchRecord>> {
        let Self::Timer(timer) = self else {
            return Ok(None);
        };
        Ok(Some(timer.handoff_snapshot(source, unit)?))
    }

    fn path_subject_fds_inner(&self) -> impl Iterator<Item = (bool, std::os::fd::RawFd)> + '_ {
        self_path_subject_fds(self)
    }
}

fn self_path_subject_fds(watch: &Watch) -> impl Iterator<Item = (bool, std::os::fd::RawFd)> + '_ {
    watch.path_subjects().flat_map(|subject| {
        std::iter::once((false, subject.parent.as_raw_fd()))
            .chain(subject.directory.as_ref().map(|fd| (true, fd.as_raw_fd())))
    })
}

impl Watch {
    fn path_subjects(&self) -> impl Iterator<Item = &Subject> {
        let monitors = match self {
            Self::Path(path) => path.monitors.as_slice(),
            _ => &[],
        };
        monitors
            .iter()
            .filter_map(|monitor| monitor.subject.as_ref())
    }
}

pub(super) struct Timer {
    fd: OwnedFd,
    clock: ClockId,
    due: [Option<u64>; 3],
    interval: Option<u64>,
    calendar_based: bool,
    persistent: Option<(PathBuf, u32, Option<u64>)>,
    pending_stamp: Option<u64>,
}

impl Timer {
    fn handoff_snapshot(&self, source: u64, unit: u32) -> io::Result<TimerWatchRecord> {
        let clock = match self.clock {
            ClockId::Realtime => 1,
            ClockId::Boottime => 2,
            _ => return Err(io::Error::other("unsupported timer activation clock")),
        };
        let (flags, persistent_previous_ns) = self
            .persistent
            .as_ref()
            .map_or((0, u64::MAX), |(_, _, previous)| {
                (1, previous.unwrap_or(u64::MAX))
            });
        Ok(TimerWatchRecord {
            source,
            unit,
            clock,
            flags,
            due_ns: self.due.map(|due| due.unwrap_or(u64::MAX)),
            interval_ns: self.interval.unwrap_or(u64::MAX),
            persistent_previous_ns,
            pending_stamp_ns: self.pending_stamp.unwrap_or(u64::MAX),
        })
    }

    fn new(
        spec: &TimerSpec,
        system: bool,
        manager_age: Duration,
        state_path: Option<PathBuf>,
        owner: u32,
    ) -> io::Result<Self> {
        let (clock, clockfd) = if !spec.calendar.is_empty() {
            (ClockId::Realtime, TimerfdClockId::Realtime)
        } else {
            (ClockId::Boottime, TimerfdClockId::Boottime)
        };
        let fd = time::timerfd_create(clockfd, TimerfdFlags::CLOEXEC | TimerfdFlags::NONBLOCK)?;
        let now = clock_ns(clock);
        let origin = if system {
            0
        } else {
            now.saturating_sub(manager_age.as_nanos().min(u64::MAX.into()) as u64)
        };
        let future = |ms: u64| now.saturating_add(ms * NANOSECONDS_PER_MS);
        let interval = spec.interval_ms.map(|ms| ms * NANOSECONDS_PER_MS);
        let mut persistent = None;
        let mut pending_stamp = None;
        let due = if !spec.calendar.is_empty() {
            let mut next = next_calendar(&spec.calendar, now);
            if let Some(path) = state_path {
                let latest = previous_calendar(&spec.calendar, now);
                let stamp = read_timer_stamp(&path, owner)?;
                match stamp {
                    None => {
                        if let Some(latest) = latest {
                            write_timer_stamp(&path, owner, latest)?;
                        }
                        persistent = Some((path, owner, latest));
                    }
                    Some(previous) => {
                        if let Some(latest) = latest.filter(|latest| *latest > previous) {
                            next = Some(now.max(1));
                            pending_stamp = Some(latest);
                        }
                        persistent = Some((path, owner, Some(previous)));
                    }
                }
            }
            [next, None, None]
        } else {
            [
                spec.boot_ms
                    .map(|ms| origin.saturating_add(ms * NANOSECONDS_PER_MS).max(now)),
                spec.active_ms.map(future),
                if spec.boot_ms.is_none() && spec.active_ms.is_none() {
                    spec.interval_ms.map(future)
                } else {
                    None
                },
            ]
        };
        let timer = Self {
            fd,
            clock,
            due,
            interval,
            calendar_based: !spec.calendar.is_empty(),
            persistent,
            pending_stamp,
        };
        timer.arm()?;
        Ok(timer)
    }

    pub(super) fn restore_handoff(
        fd: OwnedFd,
        spec: &TimerSpec,
        record: TimerWatchRecord,
        state_path: Option<PathBuf>,
        owner: u32,
    ) -> io::Result<Self> {
        let clock = if spec.calendar.is_empty() {
            ClockId::Boottime
        } else {
            ClockId::Realtime
        };
        let expected_clock = if clock == ClockId::Realtime { 1 } else { 2 };
        let expected_interval = spec
            .interval_ms
            .map(|ms| ms.saturating_mul(NANOSECONDS_PER_MS))
            .unwrap_or(u64::MAX);
        let expected_flags = u32::from(spec.persistent);
        if record.clock != expected_clock
            || record.flags != expected_flags
            || record.interval_ns != expected_interval
            || (spec.calendar.is_empty() && spec.persistent)
            || (spec.calendar.is_empty()
                && (spec.boot_ms.is_none() && record.due_ns[0] != u64::MAX
                    || spec.active_ms.is_none() && record.due_ns[1] != u64::MAX
                    || spec.interval_ms.is_none() && record.due_ns[2] != u64::MAX
                    || spec.boot_ms.is_none()
                        && spec.active_ms.is_none()
                        && spec.interval_ms.is_some()
                        && record.due_ns[2] == u64::MAX))
            || (!spec.calendar.is_empty()
                && (record.due_ns[1..].iter().any(|due| *due != u64::MAX)
                    || record.interval_ns != u64::MAX))
            || (spec.persistent != state_path.is_some())
        {
            return Err(io::Error::other(
                "timer handoff state does not match the compiled timer definition",
            ));
        }
        if record.due_ns.contains(&0) {
            return Err(io::Error::other(
                "timer handoff contains a zero absolute deadline",
            ));
        }

        let persistent = if let Some(path) = state_path {
            let previous = (record.persistent_previous_ns != u64::MAX)
                .then_some(record.persistent_previous_ns);
            if read_timer_stamp(&path, owner)? != previous {
                return Err(io::Error::other(
                    "persistent timer stamp changed during handoff",
                ));
            }
            Some((path, owner, previous))
        } else {
            if record.persistent_previous_ns != u64::MAX || record.pending_stamp_ns != u64::MAX {
                return Err(io::Error::other(
                    "non-persistent timer carries persistent handoff state",
                ));
            }
            None
        };

        validate_inherited_timerfd(&fd, clock, &record)?;
        Ok(Self {
            fd,
            clock,
            due: record.due_ns.map(|due| (due != u64::MAX).then_some(due)),
            interval: (record.interval_ns != u64::MAX).then_some(record.interval_ns),
            calendar_based: !spec.calendar.is_empty(),
            persistent,
            pending_stamp: (record.pending_stamp_ns != u64::MAX).then_some(record.pending_stamp_ns),
        })
    }

    fn arm(&self) -> io::Result<()> {
        let value = self
            .due
            .into_iter()
            .flatten()
            .min()
            .map(|ns| ns.max(1))
            .unwrap_or(0);
        let mut flags = TimerfdTimerFlags::ABSTIME;
        if self.calendar_based {
            flags |= TimerfdTimerFlags::CANCEL_ON_SET;
        }
        time::timerfd_settime(
            &self.fd,
            flags,
            &Itimerspec {
                it_interval: Timespec::default(),
                it_value: Timespec {
                    tv_sec: (value / NANOSECONDS_PER_SEC) as i64,
                    tv_nsec: (value % NANOSECONDS_PER_SEC) as _,
                },
            },
        )?;
        Ok(())
    }

    fn expire(&mut self, calendar: &[Calendar]) -> io::Result<bool> {
        if self.calendar_based != !calendar.is_empty() {
            return Err(io::Error::other(
                "timer calendar definition changed while active",
            ));
        }
        let mut counter = [0; 8];
        match rustix::io::read(&self.fd, &mut counter[..]) {
            Ok(8) => {}
            Err(Errno::AGAIN | Errno::INTR) => return Ok(false),
            Err(Errno::CANCELED) if self.calendar_based => {
                let now = clock_ns(self.clock);
                let latest = previous_calendar(calendar, now);
                self.due[0] = {
                    if let Some((_, _, Some(last))) = &self.persistent
                        && latest.is_some_and(|latest| latest > *last)
                    {
                        self.pending_stamp = latest;
                        Some(now.max(1))
                    } else {
                        next_calendar(calendar, now)
                    }
                };
                self.arm()?;
                return Ok(false);
            }
            Err(err) => return Err(err.into()),
            Ok(_) => return Err(io::Error::other("incomplete timerfd expiration counter")),
        }
        let now = clock_ns(self.clock);
        let mut fired = false;
        for deadline in &mut self.due {
            if deadline.is_some_and(|at| at <= now) {
                *deadline = None;
                fired = true;
            }
        }
        if fired {
            if self.calendar_based {
                self.due[0] = next_calendar(calendar, now);
                if self.persistent.is_some() {
                    self.pending_stamp = previous_calendar(calendar, now);
                }
            } else {
                self.due[2] = self.interval.map(|delay| now.saturating_add(delay));
            }
        }
        self.arm()?;
        Ok(fired)
    }

    fn persist_expiration(&mut self, stamp: u64) -> io::Result<()> {
        let Some((path, owner, previous)) = self.persistent.as_mut() else {
            return Ok(());
        };
        if previous.is_none_or(|last| stamp > last) {
            write_timer_stamp(path, *owner, stamp)?;
            *previous = Some(stamp);
        }
        Ok(())
    }

    fn service_launched(&mut self) -> io::Result<()> {
        if let Some(interval) = self.interval {
            self.due[2] = Some(clock_ns(self.clock).saturating_add(interval));
            self.arm()?;
        }
        Ok(())
    }

    pub(super) fn remaining_ms(&self) -> Option<u64> {
        self.due.into_iter().flatten().min().map(|next| {
            next.saturating_sub(clock_ns(self.clock))
                .div_ceil(NANOSECONDS_PER_MS)
        })
    }
}

fn next_calendar(calendars: &[Calendar], now: u64) -> Option<u64> {
    calendars
        .iter()
        .filter_map(|calendar| calendar.next_after(now))
        .min()
}

fn previous_calendar(calendars: &[Calendar], now: u64) -> Option<u64> {
    calendars
        .iter()
        .filter_map(|calendar| calendar.previous_at_or_before(now))
        .max()
}

fn clock_ns(clock: ClockId) -> u64 {
    let time = time::clock_gettime(clock);
    (time.tv_sec.max(0) as u64)
        .saturating_mul(NANOSECONDS_PER_SEC)
        .saturating_add(time.tv_nsec as u64)
}

fn read_timer_stamp(path: &Path, owner: u32) -> io::Result<Option<u64>> {
    let mut file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err),
    };
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.uid() != owner || metadata.mode() & 0o077 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "unsafe persistent timer state file",
        ));
    }
    let mut text = String::new();
    Read::by_ref(&mut file).take(22).read_to_string(&mut text)?;
    if text.len() > 21 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "persistent timer state exceeds its size limit",
        ));
    }
    let value = text
        .trim_end()
        .parse::<u64>()
        .ok()
        .filter(|value| *value > 0)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid timer timestamp"))?;
    Ok(Some(value))
}

fn write_timer_stamp(path: &Path, owner: u32, value: u64) -> io::Result<()> {
    let directory = path
        .parent()
        .ok_or_else(|| io::Error::other("persistent timer state has no directory"))?;
    std_fs::create_dir_all(
        directory
            .parent()
            .ok_or_else(|| io::Error::other("persistent timer state has no parent directory"))?,
    )?;
    match DirBuilder::new().mode(0o700).create(directory) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
        Err(err) => return Err(err),
    }
    let metadata = std_fs::symlink_metadata(directory)?;
    if !metadata.is_dir() || metadata.uid() != owner || metadata.mode() & 0o077 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "unsafe persistent timer state directory",
        ));
    }
    let nonce = time::clock_gettime(ClockId::Realtime);
    let staging = directory.join(format!(
        ".timer-{}-{}-{}.tmp",
        std::process::id(),
        nonce.tv_sec,
        nonce.tv_nsec
    ));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&staging)?;
    let result = (|| {
        writeln!(file, "{value}")?;
        file.sync_all()?;
        std_fs::rename(&staging, path)?;
        File::open(directory)?.sync_all()
    })();
    if result.is_err() {
        let _ = std_fs::remove_file(staging);
    }
    result
}

struct Route {
    wd: i32,
    child: Option<OsString>,
    glob: Option<CString>,
    terminal: bool,
}

struct PathMonitor {
    routes: Vec<Route>,
    subject: Option<Subject>,
    mode: PathMode,
}

pub(super) struct PathWatch {
    fd: OwnedFd,
    monitors: Vec<PathMonitor>,
    observed: Vec<Option<(u64, u64)>>,
    last_fire_monotonic_ns: u64,
}

impl PathWatch {
    fn last_fire_timestamp(&self) -> Option<u64> {
        (self.last_fire_monotonic_ns != u64::MAX).then_some(self.last_fire_monotonic_ns)
    }

    fn set_last_fire_timestamp(&mut self, timestamp: Option<u64>) {
        debug_assert_ne!(timestamp, Some(u64::MAX));
        self.last_fire_monotonic_ns = timestamp.unwrap_or(u64::MAX);
    }
}

struct Subject {
    parent: OwnedFd,
    child: OsString,
    directory: Option<OwnedFd>,
}

fn watch_directory(inotify_fd: &OwnedFd, directory: &OwnedFd, flags: W) -> io::Result<i32> {
    // The directory descriptor was opened with O_NOFOLLOW. Referencing its
    // procfs entry pins the inode even if an unprivileged process renames it.
    Ok(inotify::add_watch(
        inotify_fd,
        format!("/proc/self/fd/{}", directory.as_raw_fd()),
        flags | W::ONLYDIR | W::MASK_ADD,
    )?)
}

fn component_has_glob(pattern: &OsStr) -> bool {
    let mut escaped = false;
    let mut has_escape = false;
    for byte in pattern.as_bytes() {
        if escaped {
            escaped = false;
            continue;
        }
        match *byte {
            b'\\' => {
                escaped = true;
                has_escape = true;
            }
            b'*' | b'?' | b'[' => return true,
            _ => {}
        }
    }
    has_escape
}

fn try_clone_os_str(value: &OsStr) -> io::Result<OsString> {
    let mut clone = OsString::new();
    clone.try_reserve(value.len()).map_err(io::Error::other)?;
    clone.push(value);
    Ok(clone)
}

fn try_copy_bytes(value: &[u8]) -> io::Result<Vec<u8>> {
    let mut clone = Vec::new();
    clone
        .try_reserve_exact(value.len())
        .map_err(io::Error::other)?;
    clone.extend_from_slice(value);
    Ok(clone)
}

fn try_cstring(bytes: &[u8]) -> io::Result<CString> {
    let capacity = bytes
        .len()
        .checked_add(1)
        .ok_or_else(|| io::Error::other("path glob pattern length overflow"))?;
    let mut storage = Vec::new();
    storage
        .try_reserve_exact(capacity)
        .map_err(io::Error::other)?;
    storage.extend_from_slice(bytes);
    storage.push(0);
    CString::from_vec_with_nul(storage)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "PathExistsGlob contains NUL"))
}

fn try_clone_cstring(value: &CStr) -> io::Result<CString> {
    try_cstring(value.to_bytes())
}

fn glob_component_matches(pattern: &CStr, name: &CStr) -> bool {
    // SAFETY: CString guarantees both pointers are NUL-terminated and remain
    // alive for the duration of fnmatch. The byte names came from the kernel.
    unsafe { libc::fnmatch(pattern.as_ptr(), name.as_ptr(), libc::FNM_PERIOD) == 0 }
}

fn glob_path_exists(
    inotify_fd: Option<&OwnedFd>,
    routes: &mut Vec<Route>,
    path: &Path,
) -> io::Result<bool> {
    let component_count = path
        .components()
        .skip(1)
        .filter(|component| matches!(component, Component::Normal(_)))
        .count();
    let mut components = super::try_vec_with_capacity(component_count)?;
    components.extend(
        path.components()
            .skip(1)
            .filter_map(|component| match component {
                Component::Normal(name) => Some(name),
                _ => None,
            }),
    );
    if components.is_empty() {
        return Ok(false);
    }

    let secure = OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::RDONLY;
    let mut directories = super::try_vec_with_capacity(1)?;
    directories.push(fs::open("/", secure, Mode::empty())?);
    let mut next = Vec::new();
    let structural = W::CREATE
        | W::DELETE
        | W::MOVED_FROM
        | W::MOVED_TO
        | W::MOVE_SELF
        | W::DELETE_SELF
        | W::ATTRIB;
    let mut entries_seen = 0usize;
    let mut found = false;

    for (index, component) in components.iter().enumerate() {
        let terminal = index + 1 == components.len();
        let has_glob = component_has_glob(component);
        let glob = if has_glob {
            Some(try_cstring(component.as_bytes())?)
        } else {
            None
        };
        for directory in directories.drain(..) {
            if let Some(inotify_fd) = inotify_fd {
                if routes.len() >= MAX_GLOB_WATCHES {
                    return Err(io::Error::other(
                        "PathExistsGlob exceeds directory-watch limit",
                    ));
                }
                routes.try_reserve(1).map_err(io::Error::other)?;
                let child = try_clone_os_str(component)?;
                let route_glob = glob.as_deref().map(try_clone_cstring).transpose()?;
                let wd = watch_directory(inotify_fd, &directory, structural)?;
                routes.push(Route {
                    wd,
                    child: Some(child),
                    glob: route_glob,
                    terminal,
                });
            }

            if has_glob {
                fs::seek(&directory, SeekFrom::Start(0))?;
                let mut bytes = [MaybeUninit::uninit(); 4096];
                let mut entries = RawDir::new(&directory, &mut bytes);
                while let Some(entry) = entries.next() {
                    let entry = entry?;
                    let name = entry.file_name();
                    entries_seen += 1;
                    if entries_seen > MAX_GLOB_ENTRIES {
                        return Err(io::Error::other(
                            "PathExistsGlob exceeds directory-entry scan limit",
                        ));
                    }
                    if matches!(name.to_bytes(), b"." | b"..")
                        || !glob
                            .as_ref()
                            .is_some_and(|pattern| glob_component_matches(pattern, name))
                    {
                        continue;
                    }
                    if terminal {
                        match fs::statat(&directory, name, AtFlags::SYMLINK_NOFOLLOW) {
                            Ok(_) => found = true,
                            Err(Errno::NOENT | Errno::NOTDIR) => {}
                            Err(error) => return Err(error.into()),
                        }
                    } else {
                        match fs::openat(&directory, name, secure, Mode::empty()) {
                            Ok(child) => {
                                if next.len() >= MAX_GLOB_DIRECTORIES {
                                    return Err(io::Error::other(
                                        "PathExistsGlob exceeds matching-directory limit",
                                    ));
                                }
                                next.try_reserve(1).map_err(io::Error::other)?;
                                next.push(child);
                            }
                            Err(Errno::NOENT | Errno::NOTDIR | Errno::LOOP) => {}
                            Err(error) => return Err(error.into()),
                        }
                    }
                }
            } else if terminal {
                match fs::statat(&directory, *component, AtFlags::SYMLINK_NOFOLLOW) {
                    Ok(_) => found = true,
                    Err(Errno::NOENT | Errno::NOTDIR) => {}
                    Err(error) => return Err(error.into()),
                }
            } else {
                match fs::openat(&directory, *component, secure, Mode::empty()) {
                    Ok(child) => {
                        if next.len() >= MAX_GLOB_DIRECTORIES {
                            return Err(io::Error::other(
                                "PathExistsGlob exceeds matching-directory limit",
                            ));
                        }
                        next.try_reserve(1).map_err(io::Error::other)?;
                        next.push(child);
                    }
                    Err(Errno::NOENT | Errno::NOTDIR | Errno::LOOP) => {}
                    Err(error) => return Err(error.into()),
                }
            }
        }
        if terminal {
            return Ok(found);
        }
        std::mem::swap(&mut directories, &mut next);
        next.clear();
        if directories.is_empty() {
            return Ok(false);
        }
    }
    Ok(found)
}

impl PathWatch {
    fn handoff_snapshot_size(&self) -> io::Result<(usize, usize, usize)> {
        if self.monitors.is_empty()
            || self.monitors.len() > crate::reexec::MAX_LIFECYCLE_UNITS
            || self.monitors.len() != self.observed.len()
        {
            return Err(io::Error::other("path watcher monitor count is invalid"));
        }
        let mut bytes = PATH_WATCH_RECORD_LEN;
        let mut routes = 0usize;
        for monitor in &self.monitors {
            bytes = bytes
                .checked_add(PATH_MONITOR_RECORD_LEN)
                .ok_or_else(|| io::Error::other("path-watch snapshot length overflow"))?;
            routes = routes
                .checked_add(monitor.routes.len())
                .ok_or_else(|| io::Error::other("path route count overflow"))?;
            for route in &monitor.routes {
                if route.wd <= 0
                    || route.child.as_ref().is_some_and(|name| {
                        name.is_empty()
                            || name.len() > MAX_PATH_NAME_BYTES
                            || name.as_bytes().contains(&0)
                    })
                    || route.glob.as_ref().is_some_and(|pattern| {
                        pattern.as_bytes().is_empty()
                            || pattern.as_bytes().len() > MAX_PATH_NAME_BYTES
                            || pattern.as_bytes().contains(&0)
                    })
                {
                    return Err(io::Error::other(
                        "path route descriptor or label is invalid",
                    ));
                }
                bytes = bytes
                    .checked_add(PATH_ROUTE_RECORD_LEN)
                    .and_then(|length| {
                        length.checked_add(route.child.as_ref().map_or(0, |name| name.len()))
                    })
                    .and_then(|length| {
                        length.checked_add(
                            route
                                .glob
                                .as_ref()
                                .map_or(0, |pattern| pattern.as_bytes().len()),
                        )
                    })
                    .ok_or_else(|| io::Error::other("path route length overflow"))?;
            }
        }
        Ok((bytes, self.monitors.len(), routes))
    }

    fn new(specs: &[PathSpec]) -> io::Result<Self> {
        let mut result = Self {
            fd: inotify::init(inotify::CreateFlags::CLOEXEC | inotify::CreateFlags::NONBLOCK)?,
            monitors: super::try_vec_with_capacity(specs.len())?,
            observed: super::try_filled_vec(specs.len(), None)?,
            last_fire_monotonic_ns: u64::MAX,
        };
        for spec in specs {
            result.monitors.push(PathMonitor::new(&result.fd, spec)?);
        }
        Ok(result)
    }

    pub(super) fn restore_handoff(
        fd: OwnedFd,
        specs: &[PathSpec],
        record: &PathWatchRecord,
        subject_fds: Vec<(Option<OwnedFd>, Option<OwnedFd>)>,
        last_fire_monotonic_ns: Option<u64>,
    ) -> io::Result<Self> {
        if specs.is_empty()
            || specs.len() != record.monitors.len()
            || specs.len() != subject_fds.len()
        {
            return Err(io::Error::other(
                "path handoff monitor count does not match its unit definition",
            ));
        }

        let mut monitors = super::try_vec_with_capacity(specs.len())?;
        let mut observed = super::try_vec_with_capacity(specs.len())?;
        for ((spec, snapshot), (parent, directory)) in
            specs.iter().zip(&record.monitors).zip(subject_fds)
        {
            let subject = match (parent, directory) {
                (Some(parent), directory) if spec.mode != PathMode::ExistsGlob => {
                    let child = spec.path.file_name().ok_or_else(|| {
                        io::Error::other("path handoff subject has no final component")
                    })?;
                    if fs::fstat(&parent)?.st_mode & libc::S_IFMT != libc::S_IFDIR {
                        return Err(io::Error::other(
                            "path handoff parent descriptor is not a directory",
                        ));
                    }
                    if let Some(directory) = &directory
                        && (spec.mode == PathMode::Exists
                            || fs::fstat(directory)?.st_mode & libc::S_IFMT != libc::S_IFDIR)
                    {
                        return Err(io::Error::other(
                            "path handoff subject directory is invalid for its mode",
                        ));
                    }
                    Some(Subject {
                        parent,
                        child: try_clone_os_str(child)?,
                        directory,
                    })
                }
                (None, None) => None,
                _ => {
                    return Err(io::Error::other(
                        "path handoff subject descriptors are incomplete or unexpected",
                    ));
                }
            };
            let routes = restore_path_routes(
                spec,
                &snapshot.routes,
                subject.is_some(),
                subject
                    .as_ref()
                    .is_some_and(|subject| subject.directory.is_some()),
            )?;
            monitors.push(PathMonitor {
                routes,
                subject,
                mode: spec.mode,
            });
            observed.push(snapshot.observed);
        }

        Ok(Self {
            fd,
            monitors,
            observed,
            last_fire_monotonic_ns: last_fire_monotonic_ns.unwrap_or(u64::MAX),
        })
    }

    fn check(&mut self, specs: &[PathSpec]) -> io::Result<bool> {
        self.check_with_changes(specs).map(|(activate, _)| activate)
    }

    fn check_with_changes(&mut self, specs: &[PathSpec]) -> io::Result<(bool, bool)> {
        if specs.len() != self.monitors.len() || specs.len() != self.observed.len() {
            return Err(io::Error::other("path watcher definition changed length"));
        }
        let mut activate = false;
        let mut changed = false;
        for (index, (monitor, spec)) in self.monitors.iter().zip(specs).enumerate() {
            let new = monitor.condition(spec)?;
            let previous = self.observed[index];
            activate |= !matches!(spec.mode, PathMode::Changed | PathMode::Modified)
                && new.is_some()
                && new != previous;
            changed |=
                matches!(spec.mode, PathMode::Changed | PathMode::Modified) && new != previous;
            self.observed[index] = new;
        }
        Ok((activate, changed))
    }

    fn events(&self) -> io::Result<PathEvents> {
        let mut bytes = [MaybeUninit::uninit(); 8 * 1024];
        let mut reader = inotify::Reader::new(&self.fd, &mut bytes);
        let mut outcome = PathEvents::default();
        loop {
            let event = match reader.next() {
                Ok(event) => event,
                Err(Errno::AGAIN | Errno::INTR) => break,
                Err(err) => return Err(err.into()),
            };
            let flags = event.events();
            if flags.contains(R::QUEUE_OVERFLOW) {
                outcome.rebuild = true;
                outcome.check = true;
                outcome.changed = true;
            }
            for monitor in &self.monitors {
                for route in monitor.routes.iter().filter(|route| event.wd() == route.wd) {
                    if flags.intersects(R::MOVE_SELF | R::DELETE_SELF | R::IGNORED | R::UNMOUNT) {
                        outcome.rebuild = true;
                        outcome.check = true;
                        continue;
                    }
                    let matches_name = match (&route.child, &route.glob, event.file_name()) {
                        (None, _, _) => true,
                        (Some(_), Some(pattern), Some(name)) => {
                            glob_component_matches(pattern, name)
                        }
                        (Some(child), None, Some(name)) => child.as_bytes() == name.to_bytes(),
                        _ => false,
                    };
                    if !matches_name {
                        continue;
                    }
                    let structural =
                        flags.intersects(R::CREATE | R::DELETE | R::MOVED_FROM | R::MOVED_TO);
                    let children_changed = route.child.is_none();
                    outcome.rebuild |= structural && !children_changed;
                    outcome.check = true;
                    outcome.changed |=
                        matches!(monitor.mode, PathMode::Changed | PathMode::Modified)
                            && route.terminal
                            && (structural
                                || flags.intersects(R::CLOSE_WRITE | R::ATTRIB)
                                || (monitor.mode == PathMode::Modified
                                    && flags.contains(R::MODIFY)));
                }
            }
            if reader.is_buffer_empty() {
                break;
            }
        }
        Ok(outcome)
    }
}

fn restore_path_routes(
    spec: &PathSpec,
    records: &[PathRouteRecord],
    has_subject: bool,
    has_subject_directory: bool,
) -> io::Result<Vec<Route>> {
    let component_count = spec
        .path
        .components()
        .skip(1)
        .filter(|component| matches!(component, Component::Normal(_)))
        .count();
    let mut components = super::try_vec_with_capacity(component_count)?;
    components.extend(
        spec.path
            .components()
            .skip(1)
            .filter_map(|component| match component {
                Component::Normal(name) => Some(name.as_bytes()),
                _ => None,
            }),
    );
    if components.is_empty() {
        return Err(io::Error::other(
            "path handoff definition has no components",
        ));
    }

    let mut component_index = 0usize;
    let mut routes = super::try_vec_with_capacity(records.len())?;
    for (index, record) in records.iter().enumerate() {
        if record.watch_descriptor <= 0 {
            return Err(io::Error::other("path handoff has an invalid watch ID"));
        }
        if record.child.is_none() {
            if spec.mode == PathMode::ExistsGlob
                || !has_subject_directory
                || index + 1 != records.len()
                || record.glob.is_some()
                || !record.terminal
            {
                return Err(io::Error::other(
                    "path handoff has an unexpected self-watch route",
                ));
            }
            routes.push(Route {
                wd: record.watch_descriptor,
                child: None,
                glob: None,
                terminal: true,
            });
            continue;
        }

        let Some(child) = record.child.as_deref() else {
            return Err(io::Error::other("path handoff route has no child label"));
        };
        let matched =
            components
                .iter()
                .enumerate()
                .skip(component_index)
                .find(|(component, expected)| {
                    let expected = **expected;
                    if expected != child {
                        return false;
                    }
                    let terminal = *component + 1 == components.len();
                    let expected_glob = (spec.mode == PathMode::ExistsGlob
                        && component_has_glob(OsStr::from_bytes(expected)))
                    .then_some(expected);
                    record.terminal == terminal && record.glob.as_deref() == expected_glob
                });
        let Some((matched_index, _)) = matched else {
            return Err(io::Error::other(
                "path handoff route does not match its compiled path definition",
            ));
        };
        component_index = matched_index;
        let child = try_clone_os_str(OsStr::from_bytes(child))?;
        let glob = record.glob.as_deref().map(try_cstring).transpose()?;
        routes.push(Route {
            wd: record.watch_descriptor,
            child: Some(child),
            glob,
            terminal: record.terminal,
        });
    }

    let saw_terminal = records
        .iter()
        .any(|record| record.terminal && record.child.is_some());
    if (has_subject && !saw_terminal)
        || (!has_subject && saw_terminal && spec.mode != PathMode::ExistsGlob)
        || (has_subject_directory && !records.last().is_some_and(|record| record.child.is_none()))
    {
        return Err(io::Error::other(
            "path handoff routes do not match the pinned subject descriptors",
        ));
    }
    Ok(routes)
}

impl PathMonitor {
    fn new(inotify_fd: &OwnedFd, spec: &PathSpec) -> io::Result<Self> {
        let mut result = Self {
            routes: Vec::new(),
            subject: None,
            mode: spec.mode,
        };
        if spec.mode == PathMode::ExistsGlob {
            let _ = glob_path_exists(Some(inotify_fd), &mut result.routes, &spec.path)?;
            return Ok(result);
        }
        let mut chain = spec.path.components().skip(1).peekable();
        let secure = OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let mut directory = fs::open("/", secure | OFlags::PATH, Mode::empty())?;
        let structural = W::CREATE
            | W::DELETE
            | W::MOVED_FROM
            | W::MOVED_TO
            | W::MOVE_SELF
            | W::DELETE_SELF
            | W::ATTRIB;
        while let Some(Component::Normal(child)) = chain.next() {
            let terminal = chain.peek().is_none();
            let flags = if terminal && matches!(spec.mode, PathMode::Changed | PathMode::Modified) {
                structural
                    | W::CLOSE_WRITE
                    | if spec.mode == PathMode::Modified {
                        W::MODIFY
                    } else {
                        W::empty()
                    }
            } else {
                structural
            };
            result.routes.try_reserve(1).map_err(io::Error::other)?;
            let wd = watch_directory(inotify_fd, &directory, flags)?;
            result.routes.push(Route {
                wd,
                child: Some(try_clone_os_str(child)?),
                glob: None,
                terminal,
            });
            if terminal {
                let observed = if spec.mode == PathMode::Exists {
                    None
                } else {
                    match fs::openat(
                        &directory,
                        child,
                        secure | OFlags::RDONLY | OFlags::NONBLOCK,
                        Mode::empty(),
                    ) {
                        Ok(fd) => {
                            let file_flags = structural
                                | W::CLOSE_WRITE
                                | if spec.mode == PathMode::Modified {
                                    W::MODIFY
                                } else {
                                    W::empty()
                                };
                            let wd = watch_directory(inotify_fd, &fd, file_flags)?;
                            result.routes.push(Route {
                                wd,
                                child: None,
                                glob: None,
                                terminal: true,
                            });
                            Some(fd)
                        }
                        Err(Errno::NOENT | Errno::NOTDIR | Errno::LOOP) => None,
                        Err(err) => return Err(err.into()),
                    }
                };
                result.subject = Some(Subject {
                    parent: directory,
                    child: child.to_owned(),
                    directory: observed,
                });
                break;
            }
            match fs::openat(&directory, child, secure | OFlags::PATH, Mode::empty()) {
                Ok(fd) => directory = fd,
                Err(Errno::NOENT | Errno::NOTDIR | Errno::LOOP) => break,
                Err(err) => return Err(err.into()),
            }
        }
        Ok(result)
    }

    fn condition(&self, spec: &PathSpec) -> io::Result<Option<(u64, u64)>> {
        if spec.mode == PathMode::ExistsGlob {
            return Ok(glob_path_exists(None, &mut Vec::new(), &spec.path)?.then_some((0, 0)));
        }
        let Some(subject) = &self.subject else {
            return Ok(None);
        };
        let meta = if spec.mode == PathMode::DirectoryNotEmpty {
            let Some(directory) = &subject.directory else {
                return Ok(None);
            };
            fs::seek(directory, SeekFrom::Start(0))?;
            let mut bytes = [MaybeUninit::uninit(); 1024];
            let mut entries = RawDir::new(directory, &mut bytes);
            let mut nonempty = false;
            while let Some(entry) = entries.next() {
                if !matches!(entry?.file_name().to_bytes(), b"." | b"..") {
                    nonempty = true;
                    break;
                }
            }
            if !nonempty {
                return Ok(None);
            }
            fs::fstat(directory)?
        } else {
            match fs::statat(&subject.parent, &subject.child, AtFlags::SYMLINK_NOFOLLOW) {
                Ok(meta) => meta,
                Err(Errno::NOENT | Errno::NOTDIR) => return Ok(None),
                Err(err) => return Err(err.into()),
            }
        };
        Ok(Some((meta.st_dev, meta.st_ino)))
    }
}

#[derive(Default)]
struct PathEvents {
    rebuild: bool,
    check: bool,
    changed: bool,
}

impl Manager {
    pub(super) fn timer_state_path(&self, id: usize) -> io::Result<Option<PathBuf>> {
        let spec = self.graph.units[id]
            .activation
            .as_ref()
            .and_then(|activation| match &activation.trigger {
                Trigger::Timer(spec) => Some(spec),
                _ => None,
            })
            .ok_or_else(|| io::Error::other("timer activation definition is unavailable"))?;
        if !spec.persistent {
            return Ok(None);
        }
        let root = crate::log_store::path(!self.system)?;
        let state = root
            .parent()
            .ok_or_else(|| io::Error::other("timer state root has no parent"))?
            .join("timers");
        Ok(Some(
            state.join(format!("{}.stamp", self.graph.units[id].name)),
        ))
    }

    pub(super) fn start_watch(&mut self, id: usize) -> io::Result<()> {
        let config = self.graph.units[id]
            .activation
            .as_ref()
            .ok_or_else(|| io::Error::other("missing activation definition"))?;
        let mut fire = false;
        let watch = match &config.trigger {
            Trigger::Timer(spec) => {
                let state_path = self.timer_state_path(id)?;
                Watch::Timer(Timer::new(
                    spec,
                    self.system,
                    self.started.elapsed(),
                    state_path,
                    self.uid,
                )?)
            }
            Trigger::Path(specs) => {
                let mut path = PathWatch::new(specs)?;
                fire = path.check(specs)?;
                Watch::Path(path)
            }
            Trigger::Socket(spec) => {
                if self.graph.trigger_target(id).is_some_and(|target| {
                    self.states[target].process.is_some() || self.states[target].cleanup.is_some()
                }) {
                    return Err(io::Error::other(
                        "stop the target service before opening another listener",
                    ));
                }
                Watch::Socket(Listener::new(spec, self.system, self.uid)?)
            }
            Trigger::Automount(_) => {
                return Err(io::Error::other("automount requires a setup worker"));
            }
        };
        self.install_watch(id, watch)?;
        self.mark_ready(id);
        if fire {
            self.fire_path(id);
        }
        Ok(())
    }

    pub(super) fn install_watch(&mut self, id: usize, watch: Watch) -> io::Result<()> {
        let interest = if matches!(watch, Watch::Socket(_)) {
            socket::INTEREST
        } else {
            E::IN
        };
        let new = self.add_source(Source::Activation(Box::new(watch), id), interest)?;
        let Some(new) = std::num::NonZeroU64::new(new) else {
            self.sources.remove(&new);
            return Err(io::Error::other("activation source token is zero"));
        };
        if let Some(old) = self.states[id].watch.replace(new) {
            self.sources.remove(&old.get());
        }
        Ok(())
    }

    pub(super) fn activation_event(&mut self, token: u64, id: usize, events: E) {
        let result = self.read_activation(token, id, events);
        if let Err(err) = result {
            self.fail_watch(id, err);
        }
    }

    fn read_activation(&mut self, token: u64, id: usize, readiness: E) -> io::Result<()> {
        let timer_fired = {
            let Some(Source::Activation(watch, _)) = self.sources.get_mut(&token) else {
                return Ok(());
            };
            if let Watch::Timer(timer) = watch.as_mut() {
                let Some(Trigger::Timer(spec)) = self.graph.units[id]
                    .activation
                    .as_ref()
                    .map(|activation| &activation.trigger)
                else {
                    return Err(io::Error::other("timer definition unavailable"));
                };
                if timer.expire(&spec.calendar)? {
                    Some(timer.pending_stamp.take())
                } else {
                    None
                }
            } else {
                match watch.as_mut() {
                    Watch::Timer(_) => {
                        return Err(io::Error::other(
                            "activation watch type changed while dispatching event",
                        ));
                    }
                    Watch::Path(path) => {
                        let Some(Trigger::Path(specs)) = self.graph.units[id]
                            .activation
                            .as_ref()
                            .map(|unit| &unit.trigger)
                        else {
                            return Err(io::Error::other("path definition unavailable"));
                        };
                        let events = path.events()?;
                        let mut replacement = None;
                        if events.rebuild {
                            let mut rebuilt = PathWatch::new(specs)?;
                            rebuilt.observed.clone_from(&path.observed);
                            rebuilt.last_fire_monotonic_ns = path.last_fire_monotonic_ns;
                            replacement = Some(rebuilt);
                        }
                        let current = replacement.as_mut().unwrap_or(path);
                        let (presence, changed_during_check) = if events.check {
                            current.check_with_changes(specs)?
                        } else {
                            (false, false)
                        };
                        let changed_rebuilt = events.rebuild && changed_during_check;
                        let changed = (events.changed
                            && specs.iter().any(|spec| {
                                matches!(spec.mode, PathMode::Changed | PathMode::Modified)
                            }))
                            || changed_rebuilt
                            || presence;
                        if let Some(rebuilt) = replacement {
                            self.install_watch(id, Watch::Path(rebuilt))?;
                        }
                        if changed {
                            self.fire_path(id);
                        }
                    }
                    Watch::Socket(_) => self.socket_event(id, token, readiness)?,
                    Watch::Automount(_) => self.automount_event(id)?,
                }
                None
            }
        };
        if let Some(stamp) = timer_fired {
            self.fire_trigger(id);
            if let Some(stamp) = stamp {
                let Some(Source::Activation(watch, _)) = self.sources.get_mut(&token) else {
                    return Err(io::Error::other("persistent timer watch disappeared"));
                };
                let Watch::Timer(timer) = watch.as_mut() else {
                    return Err(io::Error::other("persistent timer watch changed type"));
                };
                timer.persist_expiration(stamp)?;
            }
        }
        Ok(())
    }

    pub(super) fn fire_path(&mut self, id: usize) {
        let Some(token) = self.states[id].watch else {
            return;
        };
        let now = Instant::now();
        let now_ns = self.monotonic_ns_at(now);
        let Some(Source::Activation(watch, _)) = self.sources.get_mut(&token.get()) else {
            return;
        };
        let Watch::Path(path) = watch.as_mut() else {
            return;
        };
        if let Some(last_ns) = path.last_fire_timestamp()
            && now_ns < last_ns.saturating_add(PATH_INTERVAL.as_nanos() as u64)
        {
            let remaining_ns = last_ns
                .saturating_add(PATH_INTERVAL.as_nanos() as u64)
                .saturating_sub(now_ns);
            self.deadline(id, Some(remaining_ns.div_ceil(NANOSECONDS_PER_MS).max(1)));
            return;
        }
        path.set_last_fire_timestamp(Some(now_ns));
        self.deadline(id, None);
        self.fire_trigger(id);
    }

    fn fire_trigger(&mut self, watcher: usize) {
        if self.shutdown.is_some() {
            return;
        }
        if let Some(id) = self.graph.trigger_target(watcher) {
            match (self.graph.units[id].kind, self.states[id].phase) {
                (Kind::Oneshot, Phase::Active) => {
                    // A retained oneshot has no process left to stop.
                    self.stop_single(id, true);
                    self.activate(id);
                }
                (Kind::Oneshot, Phase::Starting | Phase::Cleaning) => {
                    self.states[id].set_flag(super::SERVICE_ACTIVATION_PENDING, true);
                }
                (_, Phase::Inactive | Phase::Failed) => self.activate(id),
                _ => {}
            }
        }
    }

    pub(super) fn notify_service_launch(&mut self, service: usize) {
        let (start, end) = self.graph.triggered_by_bounds(service);
        for position in start..end {
            let id = self.graph.triggered_by_at(position);
            if let Some(token) = self.states[id].watch
                && let Some(Source::Activation(watch, _)) = self.sources.get_mut(&token.get())
                && let Watch::Timer(timer) = watch.as_mut()
                && let Err(err) = timer.service_launched()
            {
                self.fail_watch(id, err);
            }
        }
    }

    pub(super) fn fail_watch(&mut self, id: usize, error: io::Error) {
        self.states[id].store_failure(format!("activation watch: {error}"));
        self.stop_single(id, false);
        self.propagate_loss(id);
    }
}

fn validate_inherited_timerfd(
    fd: &OwnedFd,
    clock: ClockId,
    record: &TimerWatchRecord,
) -> io::Result<()> {
    let info = std::fs::read_to_string(format!("/proc/self/fdinfo/{}", fd.as_raw_fd()))?;
    let expected_clock_id = if clock == ClockId::Realtime { 0 } else { 7 };
    let clock_id = info
        .lines()
        .find_map(|line| line.strip_prefix("clockid:")?.trim().parse::<i32>().ok());
    let settime_flags = info
        .lines()
        .find_map(|line| u32::from_str_radix(line.strip_prefix("settime flags:")?.trim(), 16).ok());
    let expected_settime_flags = if clock == ClockId::Realtime { 3 } else { 1 };
    if clock_id != Some(expected_clock_id) || settime_flags != Some(expected_settime_flags) {
        return Err(io::Error::other(
            "inherited timerfd clock or absolute-time flags do not match the timer snapshot",
        ));
    }

    let timer = time::timerfd_gettime(fd)?;
    if timer.it_interval.tv_sec != 0 || timer.it_interval.tv_nsec != 0 {
        return Err(io::Error::other(
            "inherited timerfd has an unexpected repeating interval",
        ));
    }
    let actual_remaining = timespec_ns(timer.it_value)?;
    let due = record
        .due_ns
        .iter()
        .copied()
        .filter(|due| *due != u64::MAX)
        .min();
    let expected_remaining = due.map(|due| due.saturating_sub(clock_ns(clock)));
    match expected_remaining {
        None if actual_remaining == 0 => Ok(()),
        Some(expected) if actual_remaining.abs_diff(expected) <= 20 * NANOSECONDS_PER_MS => Ok(()),
        _ => Err(io::Error::other(
            "inherited timerfd deadline differs from the timer snapshot",
        )),
    }
}

fn timespec_ns(value: Timespec) -> io::Result<u64> {
    if value.tv_sec < 0 || value.tv_nsec < 0 || value.tv_nsec >= NANOSECONDS_PER_SEC as _ {
        return Err(io::Error::other(
            "timerfd returned an invalid remaining time",
        ));
    }
    (value.tv_sec as u64)
        .checked_mul(NANOSECONDS_PER_SEC)
        .and_then(|seconds| seconds.checked_add(value.tv_nsec as u64))
        .ok_or_else(|| io::Error::other("timerfd remaining time overflow"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn calendar(expression: &str) -> Calendar {
        Calendar::parse(expression).unwrap()
    }

    #[test]
    fn calendar_boundaries_are_strictly_future_utc() {
        let sec = NANOSECONDS_PER_SEC;
        let hourly = calendar("hourly");
        let daily = calendar("daily");
        let weekly = calendar("weekly");
        assert_eq!(hourly.next_after(3_600 * sec), Some(7_200 * sec));
        assert_eq!(daily.next_after(86_400 * sec - 1), Some(86_400 * sec));
        assert_eq!(weekly.next_after(0), Some(4 * 86_400 * sec));
        assert_eq!(weekly.next_after(4 * 86_400 * sec), Some(11 * 86_400 * sec));
        assert_eq!(hourly.previous_at_or_before(3_600 * sec), Some(3_600 * sec));
        assert_eq!(
            weekly.previous_at_or_before(4 * 86_400 * sec),
            Some(4 * 86_400 * sec)
        );
    }

    #[test]
    fn multiple_calendar_rules_union_and_coalesce_simultaneous_occurrences() {
        let sec = NANOSECONDS_PER_SEC;
        let calendars = [calendar("hourly"), calendar("daily")];
        assert_eq!(
            next_calendar(&calendars, 3_600 * sec),
            Some(7_200 * sec),
            "the earliest of all rules is armed"
        );
        assert_eq!(
            previous_calendar(&calendars, 86_400 * sec),
            Some(86_400 * sec),
            "the latest simultaneous occurrence is persisted once"
        );
    }

    fn temporary_state_dir() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "rynit-timer-test-{}-{}",
            std::process::id(),
            clock_ns(ClockId::Realtime)
        ));
        DirBuilder::new().mode(0o700).create(&path).unwrap();
        path
    }

    #[test]
    fn path_check_reports_changed_identity_without_copying_observations() {
        let root = temporary_state_dir();
        let watched = root.join("changed");
        std_fs::write(&watched, b"before").unwrap();
        let specs = [PathSpec {
            path: watched.clone(),
            mode: PathMode::Changed,
        }];
        let mut path = PathWatch::new(&specs).unwrap();

        assert_eq!(path.check_with_changes(&specs).unwrap(), (false, true));
        assert_eq!(path.check_with_changes(&specs).unwrap(), (false, false));
        std_fs::remove_file(watched).unwrap();
        assert_eq!(path.check_with_changes(&specs).unwrap(), (false, true));

        drop(path);
        std_fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn path_handoff_restores_inotify_routes_and_pinned_subjects() {
        #[cfg(target_arch = "x86_64")]
        assert_eq!(std::mem::size_of::<PathWatch>(), 64);
        let root = temporary_state_dir();
        let watched = root.join("watched");
        let globbed = watched.join("jobs");
        std_fs::create_dir_all(&globbed).unwrap();
        std_fs::write(watched.join("changed"), b"before").unwrap();
        let specs = vec![
            PathSpec {
                path: watched.join("appeared"),
                mode: PathMode::Exists,
            },
            PathSpec {
                path: watched.join("changed"),
                mode: PathMode::Modified,
            },
            PathSpec {
                path: globbed.join("*.ready"),
                mode: PathMode::ExistsGlob,
            },
            PathSpec {
                path: globbed.clone(),
                mode: PathMode::DirectoryNotEmpty,
            },
        ];
        let mut original = PathWatch::new(&specs).unwrap();
        let source = 41;
        let unit = 7;
        let now_ns = clock_ns(ClockId::Monotonic);
        assert_eq!(original.last_fire_timestamp(), None);
        original.set_last_fire_timestamp(Some(0));
        assert_eq!(original.last_fire_timestamp(), Some(0));
        original.set_last_fire_timestamp(Some(now_ns));
        let (watch_bytes, monitor_count, route_count) = original.handoff_snapshot_size().unwrap();
        let watch = Watch::Path(original);
        let record = watch
            .path_watch_snapshot(source, unit, now_ns)
            .unwrap()
            .unwrap();
        assert_eq!(record.monitors.len(), monitor_count);
        assert_eq!(
            record
                .monitors
                .iter()
                .map(|monitor| monitor.routes.len())
                .sum::<usize>(),
            route_count
        );
        let snapshot = crate::reexec::PathWatchSnapshot {
            graph_digest: [0; 32],
            target: 0,
            unit_count: 8,
            watches: vec![record.clone()],
        };
        assert_eq!(
            snapshot.encode().unwrap().len(),
            crate::reexec::PATH_WATCH_HEADER_LEN + watch_bytes
        );
        let Watch::Path(original) = watch else {
            unreachable!();
        };
        let PathWatch {
            fd,
            monitors,
            observed: _,
            last_fire_monotonic_ns,
        } = original;
        let subject_fds = monitors
            .into_iter()
            .map(|monitor| {
                monitor.subject.map_or((None, None), |subject| {
                    (Some(subject.parent), subject.directory)
                })
            })
            .collect();
        let mut restored = PathWatch::restore_handoff(
            fd,
            &specs,
            &record,
            subject_fds,
            Some(last_fire_monotonic_ns),
        )
        .unwrap();
        assert_eq!(restored.last_fire_timestamp(), Some(now_ns));
        assert_eq!(
            restored.observed,
            record
                .monitors
                .iter()
                .map(|monitor| monitor.observed)
                .collect::<Vec<_>>()
        );
        assert!(
            restored
                .monitors
                .iter()
                .zip(&record.monitors)
                .all(|(monitor, saved)| {
                    monitor.routes.len() == saved.routes.len()
                        && monitor
                            .routes
                            .iter()
                            .zip(&saved.routes)
                            .all(|(route, saved)| {
                                route.wd == saved.watch_descriptor
                                    && route.child.as_ref().map(|child| child.as_bytes())
                                        == saved.child.as_deref()
                                    && route.glob.as_ref().map(|glob| glob.as_bytes())
                                        == saved.glob.as_deref()
                                    && route.terminal == saved.terminal
                            })
                })
        );

        std_fs::write(watched.join("appeared"), b"created").unwrap();
        std_fs::write(watched.join("changed"), b"after").unwrap();
        std_fs::write(globbed.join("job.ready"), b"ready").unwrap();
        let events = restored.events().unwrap();
        assert!(events.check);
        assert!(restored.check(&specs).unwrap());
        drop(restored);
        std_fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn path_handoff_rejects_routes_from_another_compiled_definition() {
        let spec = PathSpec {
            path: PathBuf::from("/run/rynit/expected"),
            mode: PathMode::Exists,
        };
        let route = PathRouteRecord {
            watch_descriptor: 1,
            child: Some(b"unexpected".to_vec()),
            glob: None,
            terminal: true,
        };
        assert!(restore_path_routes(&spec, &[route], true, false).is_err());
    }

    #[test]
    fn persistent_calendar_timer_catches_up_once_and_commits_after_fire() {
        let root = temporary_state_dir();
        let path = root.join("timers/backup.timer.stamp");
        let owner = rustix::process::geteuid().as_raw();
        let now = clock_ns(ClockId::Realtime);
        let calendars = vec![calendar("hourly"), calendar("daily")];
        let latest = previous_calendar(&calendars, now).unwrap();
        let old = latest.saturating_sub(2 * 3_600 * NANOSECONDS_PER_SEC);
        write_timer_stamp(&path, owner, old).unwrap();
        let spec = TimerSpec {
            calendar: calendars,
            persistent: true,
            ..TimerSpec::default()
        };
        let mut timer = Timer::new(&spec, true, Duration::ZERO, Some(path.clone()), owner).unwrap();
        assert!(timer.due[0].is_some_and(|due| due <= clock_ns(ClockId::Realtime)));
        let missed = timer.pending_stamp.take().unwrap();
        assert!(missed > old);
        timer.persist_expiration(missed).unwrap();
        assert_eq!(read_timer_stamp(&path, owner).unwrap(), Some(missed));

        let restarted = Timer::new(&spec, true, Duration::ZERO, Some(path.clone()), owner).unwrap();
        assert!(restarted.pending_stamp.is_none());
        assert!(restarted.due[0].is_some_and(|due| due > clock_ns(ClockId::Realtime)));
        std_fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn persistent_calendar_first_activation_records_a_baseline_without_catchup() {
        let root = temporary_state_dir();
        let path = root.join("timers/backup.timer.stamp");
        let owner = rustix::process::geteuid().as_raw();
        let spec = TimerSpec {
            calendar: vec![calendar("daily")],
            persistent: true,
            ..TimerSpec::default()
        };
        let timer = Timer::new(&spec, true, Duration::ZERO, Some(path.clone()), owner).unwrap();
        assert!(timer.pending_stamp.is_none());
        assert_eq!(
            read_timer_stamp(&path, owner).unwrap(),
            Some(
                calendar("daily")
                    .previous_at_or_before(clock_ns(ClockId::Realtime))
                    .unwrap(),
            )
        );
        let metadata = std_fs::metadata(&path).unwrap();
        assert_eq!(metadata.mode() & 0o777, 0o600);
        std_fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn persistent_timer_state_rejects_symlinks_and_corrupt_timestamps() {
        let root = temporary_state_dir();
        let path = root.join("timer.stamp");
        std::os::unix::fs::symlink("/etc/passwd", &path).unwrap();
        let owner = rustix::process::geteuid().as_raw();
        assert!(read_timer_stamp(&path, owner).is_err());
        std_fs::remove_file(&path).unwrap();
        std_fs::write(&path, b"not-a-timestamp\n").unwrap();
        std_fs::set_permissions(&path, std_fs::Permissions::from_mode(0o600)).unwrap();
        assert!(read_timer_stamp(&path, owner).is_err());
        std_fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn monotonic_timer_handoff_keeps_its_armed_deadline() {
        let spec = TimerSpec {
            active_ms: Some(30_000),
            ..TimerSpec::default()
        };
        let timer = Timer::new(&spec, true, Duration::ZERO, None, 0).unwrap();
        let record = timer.handoff_snapshot(17, 3).unwrap();
        let due = timer.due;
        let Timer { fd, .. } = timer;
        let restored = Timer::restore_handoff(fd, &spec, record, None, 0).unwrap();

        assert_eq!(restored.clock, ClockId::Boottime);
        assert_eq!(restored.due, due);
        assert_eq!(restored.handoff_snapshot(17, 3).unwrap(), record);
    }

    #[test]
    fn persistent_calendar_timer_handoff_keeps_realtime_deadline_and_stamp() {
        let root = temporary_state_dir();
        let path = root.join("timers/daily.timer.stamp");
        let owner = rustix::process::geteuid().as_raw();
        let spec = TimerSpec {
            calendar: vec![calendar("daily")],
            persistent: true,
            ..TimerSpec::default()
        };
        let timer = Timer::new(&spec, true, Duration::ZERO, Some(path.clone()), owner).unwrap();
        let record = timer.handoff_snapshot(18, 4).unwrap();
        let due = timer.due;
        let stamp = read_timer_stamp(&path, owner).unwrap();
        let Timer { fd, .. } = timer;
        let restored =
            Timer::restore_handoff(fd, &spec, record, Some(path.clone()), owner).unwrap();

        assert_eq!(restored.clock, ClockId::Realtime);
        assert_eq!(restored.due, due);
        assert_eq!(read_timer_stamp(&path, owner).unwrap(), stamp);
        assert_eq!(restored.handoff_snapshot(18, 4).unwrap(), record);
        drop(restored);
        std_fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn persistent_calendar_handoff_keeps_pending_catchup_stamp() {
        let root = temporary_state_dir();
        let path = root.join("timers/hourly.timer.stamp");
        let owner = rustix::process::geteuid().as_raw();
        let calendars = vec![calendar("hourly")];
        let latest = previous_calendar(&calendars, clock_ns(ClockId::Realtime)).unwrap();
        let old = latest.saturating_sub(2 * 3_600 * NANOSECONDS_PER_SEC);
        write_timer_stamp(&path, owner, old).unwrap();
        let spec = TimerSpec {
            calendar: calendars,
            persistent: true,
            ..TimerSpec::default()
        };
        let timer = Timer::new(&spec, true, Duration::ZERO, Some(path.clone()), owner).unwrap();
        let record = timer.handoff_snapshot(21, 7).unwrap();
        assert_eq!(record.pending_stamp_ns, latest);
        let Timer { fd, .. } = timer;

        let mut restored =
            Timer::restore_handoff(fd, &spec, record, Some(path.clone()), owner).unwrap();
        assert_eq!(restored.pending_stamp, Some(latest));
        assert_eq!(read_timer_stamp(&path, owner).unwrap(), Some(old));
        assert_eq!(restored.handoff_snapshot(21, 7).unwrap(), record);

        let deadline = Instant::now() + Duration::from_secs(1);
        loop {
            if restored.expire(&spec.calendar).unwrap() {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "restored catch-up timer did not expire"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        let fired_stamp = restored.pending_stamp.take().unwrap();
        assert!(fired_stamp >= latest);
        restored.persist_expiration(fired_stamp).unwrap();
        assert_eq!(read_timer_stamp(&path, owner).unwrap(), Some(fired_stamp));
        drop(restored);
        std_fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn timer_handoff_rejects_a_deadline_that_does_not_match_its_timerfd() {
        let spec = TimerSpec {
            active_ms: Some(30_000),
            ..TimerSpec::default()
        };
        let timer = Timer::new(&spec, true, Duration::ZERO, None, 0).unwrap();
        let mut record = timer.handoff_snapshot(20, 6).unwrap();
        record.due_ns[1] = record.due_ns[1].saturating_add(100 * NANOSECONDS_PER_MS);
        let Timer { fd, .. } = timer;

        assert!(Timer::restore_handoff(fd, &spec, record, None, 0).is_err());
    }

    #[test]
    fn timer_handoff_rejects_a_changed_persistent_stamp() {
        let root = temporary_state_dir();
        let path = root.join("timers/daily.timer.stamp");
        let owner = rustix::process::geteuid().as_raw();
        let spec = TimerSpec {
            calendar: vec![calendar("daily")],
            persistent: true,
            ..TimerSpec::default()
        };
        let timer = Timer::new(&spec, true, Duration::ZERO, Some(path.clone()), owner).unwrap();
        let mut record = timer.handoff_snapshot(19, 5).unwrap();
        record.persistent_previous_ns = record.persistent_previous_ns.saturating_add(1);
        let Timer { fd, .. } = timer;

        assert!(Timer::restore_handoff(fd, &spec, record, Some(path), owner).is_err());
        std_fs::remove_dir_all(root).unwrap();
    }
}
