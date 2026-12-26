use crate::config::CgroupLimits;
use rustix::process::{self, Gid, Pid, PidfdFlags, Signal, Uid};
use std::fs::{self, File};
use std::io::{self, Write};
use std::mem::MaybeUninit;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

pub struct Group {
    pub path: PathBuf,
    pub events: File,
    pub(crate) delegated: bool,
}

pub struct GamingDelegation {
    pub path: PathBuf,
    pub events: File,
    pub pidfd: rustix::fd::OwnedFd,
}

pub fn initialize() -> io::Result<PathBuf> {
    let base = Path::new("/sys/fs/cgroup");
    fs::write(base.join("cgroup.subtree_control"), b"+pids")?;
    let root = base.join("rynit");
    fs::create_dir_all(&root)?;
    fs::write(root.join("cgroup.subtree_control"), b"+pids")?;
    Ok(root)
}

/// Move an authenticated IPC peer into a private, per-launch cgroup subtree.
/// The peer's launcher child lives in `runner`; its game cgroup is created as
/// a sibling under `path`, where delegated controller files are available.
pub fn delegate_gaming(
    root: &Path,
    pid: Pid,
    pidfd: rustix::fd::OwnedFd,
    uid: Uid,
    gid: Gid,
    token: u64,
    cpuset: bool,
) -> io::Result<GamingDelegation> {
    if pid.as_raw_pid() <= 1 || uid.as_raw() == 0 || !root.starts_with("/sys/fs/cgroup/rynit") {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "invalid gaming delegation identity or cgroup root",
        ));
    }
    // The broker supplies SO_PEERPIDFD from the authenticated Unix socket.
    // This pins the peer identity before its numeric PID is written to
    // cgroup.procs, closing the credential-to-pidfd reuse window.
    verify_process_uid(pid, uid)?;
    for controller in ["cpu", "io", "memory", "pids"] {
        enable(root, controller)?;
    }
    if cpuset {
        enable(root, "cpuset")?;
    }
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let path = root.join(format!(
        "gaming-{}-{}-{token}-{nonce:x}",
        uid.as_raw(),
        pid.as_raw_pid()
    ));
    fs::create_dir(&path)?;
    let result = (|| {
        for controller in ["cpu", "io", "memory", "pids"] {
            enable(&path, controller)?;
        }
        if cpuset {
            enable(&path, "cpuset")?;
        }
        fs::write(path.join("cgroup.max.depth"), b"4")?;
        fs::write(path.join("cgroup.max.descendants"), b"16")?;
        let runner = path.join("runner");
        fs::create_dir(&runner)?;
        for delegated in [&path, &runner] {
            rustix::fs::chown(delegated, Some(uid), Some(gid))?;
            rustix::fs::chown(delegated.join("cgroup.procs"), Some(uid), Some(gid))?;
        }
        rustix::fs::chown(path.join("cgroup.subtree_control"), Some(uid), Some(gid))?;
        let events = File::open(path.join("cgroup.events"))?;
        fs::write(runner.join("cgroup.procs"), pid.as_raw_pid().to_string())?;
        Ok(GamingDelegation {
            path: path.clone(),
            events,
            pidfd,
        })
    })();
    if result.is_err() {
        let _ = remove_empty_cgroup_tree(&path, 0, &mut 0);
    }
    result
}

pub fn remove_empty_cgroup_tree(path: &Path, depth: usize, count: &mut usize) -> io::Result<()> {
    if depth > 5 || *count >= 18 {
        return Err(io::Error::other("gaming cgroup cleanup exceeded bounds"));
    }
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(io::Error::other(
            "gaming cgroup tree contains a non-directory",
        ));
    }
    *count += 1;
    let mut events = [0u8; 64];
    let event_file = File::open(path.join("cgroup.events"))?;
    let bytes = event_file.read_at(&mut events, 0)?;
    if !std::str::from_utf8(&events[..bytes])
        .map_err(io::Error::other)?
        .lines()
        .any(|line| line == "populated 0")
    {
        return Err(io::Error::other("gaming cgroup is still populated"));
    }
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let child = entry.path();
        if entry.file_type()?.is_dir() {
            remove_empty_cgroup_tree(&child, depth + 1, count)?;
        }
    }
    fs::remove_dir(path)
}

fn verify_process_uid(pid: Pid, uid: Uid) -> io::Result<()> {
    let status = fs::read_to_string(format!("/proc/{pid}/status"))?;
    let actual = status
        .lines()
        .find_map(|line| line.strip_prefix("Uid:")?.split_ascii_whitespace().next())
        .and_then(|value| value.parse::<u32>().ok())
        .ok_or_else(|| io::Error::other("cannot verify gaming launcher UID"))?;
    if actual != uid.as_raw() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "gaming launcher UID changed during delegation",
        ));
    }
    Ok(())
}

impl Group {
    pub fn open(
        root: &Path,
        unit: &str,
        max: u32,
        limits: CgroupLimits,
        delegate: Option<(Uid, Gid)>,
    ) -> io::Result<Self> {
        let path = root.join(unit);
        let created = match fs::create_dir(&path) {
            Ok(()) => true,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => false,
            Err(error) => return Err(error),
        };
        let result = (|| {
            let events = File::open(path.join("cgroup.events"))?;
            // A newly created kernel cgroup starts empty. Only reused groups
            // need a population read before stale policy is reset or the
            // group is assigned to another service start.
            if !created && read_populated(&events)? {
                return Err(io::Error::other("previous service cgroup still populated"));
            }
            if !created {
                cleanup_delegation(&path)?;
            }
            let cpu_weight = limits.cpu_weight();
            let io_weight = limits.io_weight();
            let memory_max = limits.memory_max();
            let memory_high = limits.memory_high();
            let memory_low = limits.memory_low();
            let memory_swap_max = limits.memory_swap_max();
            if cpu_weight.is_some() {
                enable(root, "cpu")?;
            }
            if io_weight.is_some() {
                enable(root, "io")?;
            }
            if memory_max.is_some()
                || memory_high.is_some()
                || memory_low.is_some()
                || memory_swap_max.is_some()
            {
                enable(root, "memory")?;
            }
            if delegate.is_some() {
                for controller in DELEGATE_CONTROLLERS {
                    enable(root, controller)?;
                }
            }
            let mut digits = [0; 20];
            write_control(
                &path.join("pids.max"),
                decimal_bytes(u64::from(max), &mut digits),
            )?;
            for (file, value, default) in [
                ("cpu.weight", cpu_weight.map(u64::from), "100"),
                ("io.weight", io_weight.map(u64::from), "100"),
                ("memory.max", memory_max, "max"),
                ("memory.high", memory_high, "max"),
                ("memory.low", memory_low, "0"),
                ("memory.swap.max", memory_swap_max, "max"),
            ] {
                if let Some(value) = value {
                    let file = path.join(file);
                    if value == u64::MAX {
                        write_control(&file, b"max")?;
                    } else {
                        write_control(&file, decimal_bytes(value, &mut digits))?;
                    }
                } else if !created {
                    // An abandoned empty group can retain an earlier policy.
                    reset_if_present(&path.join(file), default)?;
                }
            }
            if let Some((uid, gid)) = delegate {
                prepare_delegation(&path, uid, gid)?;
            }
            Ok((events, delegate.is_some()))
        })();
        match result {
            Ok((events, delegated)) => Ok(Self {
                path,
                events,
                delegated,
            }),
            Err(error) => {
                let _ = cleanup_delegation(&path);
                if created {
                    let _ = fs::remove_dir(&path);
                }
                Err(error)
            }
        }
    }

    pub fn membership(&self) -> io::Result<File> {
        File::options().write(true).open(self.membership_path())
    }

    fn membership_path(&self) -> PathBuf {
        if self.delegated {
            self.path.join("delegate/init/cgroup.procs")
        } else {
            self.path.join("cgroup.procs")
        }
    }

    pub fn delegation_path(&self) -> Option<PathBuf> {
        self.delegated.then(|| self.path.join("delegate"))
    }

    pub fn populated(&self) -> io::Result<bool> {
        read_populated(&self.events)
    }

    pub fn remove_if_empty(&self) -> io::Result<bool> {
        if self.populated()? {
            return Ok(false);
        }
        if self.delegated {
            cleanup_delegation(&self.path)?;
        }
        fs::remove_dir(&self.path)?;
        Ok(true)
    }

    pub fn kill(&self) -> io::Result<()> {
        fs::write(self.path.join("cgroup.kill"), b"1")
    }

    pub fn contains(&self, pid: Pid) -> io::Result<bool> {
        let mut path_bytes = [0; 23];
        let file = File::open(proc_cgroup_path(pid, &mut path_bytes)?)?;
        let unit = self
            .path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| io::Error::other("invalid service cgroup name"))?;
        let mut membership = CgroupMembership::new(unit.as_bytes());
        let mut buffer = [MaybeUninit::uninit(); 4096];
        let mut consumed = 0;
        while consumed < buffer.len() {
            let remaining = buffer.len() - consumed;
            let bytes = match rustix::io::read(&file, &mut buffer[..remaining]) {
                Ok((bytes, _)) => bytes,
                Err(rustix::io::Errno::INTR) => continue,
                Err(error) => return Err(error.into()),
            };
            if bytes.is_empty() {
                break;
            }
            consumed += bytes.len();
            if membership.push(bytes) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn verify_kill_available(&self) -> io::Result<()> {
        // Validate availability without signaling the service cgroup.
        File::options()
            .write(true)
            .open(self.path.join("cgroup.kill"))?;
        Ok(())
    }

    pub fn processes(&self) -> io::Result<Vec<Pid>> {
        let mut processes = Vec::new();
        self.for_each_process(|pid| processes.push(pid))?;
        Ok(processes)
    }

    fn for_each_process(&self, mut visit: impl FnMut(Pid)) -> io::Result<()> {
        let mut count = 0;
        for_each_process_tree(&self.path, 0, &mut count, &mut |pid| {
            visit(pid);
            Ok(())
        })
    }

    pub fn terminate(&self) {
        let _ = self.for_each_process(|pid| {
            if let Ok(fd) = process::pidfd_open(pid, process::PidfdFlags::empty()) {
                // Membership may change while taking the snapshot. Check identity
                // after opening the pidfd and before signalling an adopted task.
                if self.contains(pid).is_ok_and(|member| member) {
                    let _ = process::pidfd_send_signal(fd, Signal::TERM);
                }
            }
        });
    }
}

const DELEGATE_CONTROLLERS: [&str; 4] = ["cpu", "io", "memory", "pids"];

fn prepare_delegation(path: &Path, uid: Uid, gid: Gid) -> io::Result<()> {
    let delegated = path.join("delegate");
    fs::create_dir(&delegated)?;
    let init = delegated.join("init");
    fs::create_dir(&init)?;
    write_control(&delegated.join("cgroup.max.depth"), b"4")?;
    write_control(&delegated.join("cgroup.max.descendants"), b"16")?;
    for controller in DELEGATE_CONTROLLERS {
        enable(&delegated, controller)?;
    }
    grant_delegation_access(&delegated, &init, uid, gid)
}

fn grant_delegation_access(delegated: &Path, init: &Path, uid: Uid, gid: Gid) -> io::Result<()> {
    for directory in [delegated, init] {
        rustix::fs::chown(directory, Some(uid), Some(gid))?;
        for name in ["cgroup.procs", "cgroup.threads", "cgroup.subtree_control"] {
            rustix::fs::chown(directory.join(name), Some(uid), Some(gid))?;
        }
    }
    Ok(())
}

fn cleanup_delegation(path: &Path) -> io::Result<()> {
    let delegated = path.join("delegate");
    if delegated.exists() {
        remove_empty_cgroup_tree(&delegated, 0, &mut 0)?;
    }
    Ok(())
}

fn for_each_process_tree(
    path: &Path,
    depth: usize,
    count: &mut usize,
    visit: &mut impl FnMut(Pid) -> io::Result<()>,
) -> io::Result<()> {
    if depth > 4 || *count >= 18 {
        return Err(io::Error::other("cgroup process scan exceeded bounds"));
    }
    *count += 1;
    for_each_process_at(path, &mut *visit)?;
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            for_each_process_tree(&entry.path(), depth + 1, count, visit)?;
        }
    }
    Ok(())
}

fn read_populated(events: &File) -> io::Result<bool> {
    let mut buffer = [MaybeUninit::uninit(); 256];
    let (data, _) = rustix::io::pread(events, &mut buffer[..], 0)?;
    let data = std::str::from_utf8(data).map_err(io::Error::other)?;
    data.lines()
        .find_map(|line| match line {
            "populated 0" => Some(false),
            "populated 1" => Some(true),
            _ => None,
        })
        .ok_or_else(|| io::Error::other("missing cgroup populated flag"))
}

/// Visit process IDs from a cgroup's `cgroup.procs` file without allocating a
/// process-list string or vector. Records are parsed incrementally in 4 KiB
/// chunks, malformed or incomplete records are skipped, and callback errors
/// stop the read immediately.
pub fn for_each_process_at(
    path: &Path,
    mut visit: impl FnMut(Pid) -> io::Result<()>,
) -> io::Result<()> {
    let file = File::open(path.join("cgroup.procs"))?;
    let mut buffer = [MaybeUninit::uninit(); 4096];
    let mut line = ProcessLine::default();
    loop {
        let bytes = match rustix::io::read(&file, &mut buffer[..]) {
            Ok((bytes, _)) => bytes,
            Err(rustix::io::Errno::INTR) => continue,
            Err(error) => return Err(error.into()),
        };
        if bytes.is_empty() {
            return Ok(());
        }
        visit_process_bytes(bytes, &mut line, &mut visit)?;
    }
}

struct ProcessLine {
    pid: i32,
    has_digits: bool,
    valid: bool,
}

impl Default for ProcessLine {
    fn default() -> Self {
        Self {
            pid: 0,
            has_digits: false,
            valid: true,
        }
    }
}

impl ProcessLine {
    fn push(&mut self, byte: u8) -> Option<Option<Pid>> {
        if byte == b'\n' {
            let pid = if self.valid && self.has_digits && self.pid > 0 {
                Pid::from_raw(self.pid)
            } else {
                None
            };
            *self = Self::default();
            return Some(pid);
        }

        if !self.valid {
            return None;
        }

        if byte.is_ascii_digit() {
            let digit = i32::from(byte - b'0');
            if let Some(pid) = self
                .pid
                .checked_mul(10)
                .and_then(|pid| pid.checked_add(digit))
            {
                self.pid = pid;
                self.has_digits = true;
            } else {
                self.valid = false;
            }
        } else {
            self.valid = false;
        }
        None
    }
}

fn visit_process_bytes(
    bytes: &[u8],
    line: &mut ProcessLine,
    visit: &mut impl FnMut(Pid) -> io::Result<()>,
) -> io::Result<()> {
    for &byte in bytes {
        if let Some(Some(pid)) = line.push(byte) {
            visit(pid)?;
        }
    }
    Ok(())
}

#[cfg(test)]
fn visit_processes(bytes: &[u8], visit: impl FnMut(Pid)) {
    let mut line = ProcessLine::default();
    let mut visit = visit;
    let mut callback = |pid| {
        visit(pid);
        Ok(())
    };
    visit_process_bytes(bytes, &mut line, &mut callback).unwrap();
}

fn reset_if_present(path: &Path, value: &str) -> io::Result<()> {
    match write_control(path, value.as_bytes()) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn write_control(path: &Path, value: &[u8]) -> io::Result<()> {
    let mut file = fs::OpenOptions::new().write(true).open(path)?;
    file.write_all(value)
}

fn decimal_bytes(value: u64, buffer: &mut [u8; 20]) -> &[u8] {
    let mut value = value;
    let mut start = buffer.len();
    loop {
        start -= 1;
        buffer[start] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    &buffer[start..]
}

fn proc_cgroup_path(pid: Pid, buffer: &mut [u8; 23]) -> io::Result<&Path> {
    const PREFIX: &[u8] = b"/proc/";
    const SUFFIX: &[u8] = b"/cgroup";
    let pid = u64::try_from(pid.as_raw_pid())
        .map_err(|_| io::Error::other("invalid PID for cgroup membership check"))?;
    let mut digits = [0; 20];
    let number = decimal_bytes(pid, &mut digits);
    buffer[..PREFIX.len()].copy_from_slice(PREFIX);
    let number_end = PREFIX.len() + number.len();
    buffer[PREFIX.len()..number_end].copy_from_slice(number);
    let end = number_end + SUFFIX.len();
    buffer[number_end..end].copy_from_slice(SUFFIX);
    Ok(Path::new(std::ffi::OsStr::from_bytes(&buffer[..end])))
}

#[cfg(test)]
fn membership_has_unit(membership: &[u8], unit: &[u8]) -> bool {
    membership
        .split_inclusive(|&byte| byte == b'\n')
        .any(|line| {
            line.strip_prefix(b"0::/rynit/")
                .and_then(|path| path.strip_suffix(b"\n"))
                .is_some_and(|path| {
                    path == unit
                        || path
                            .strip_prefix(unit)
                            .is_some_and(|rest| rest.starts_with(b"/"))
                })
        })
}

struct CgroupMembership<'a> {
    unit: &'a [u8],
    offset: usize,
    candidate: bool,
    descendant: bool,
}

impl<'a> CgroupMembership<'a> {
    fn new(unit: &'a [u8]) -> Self {
        Self {
            unit,
            offset: 0,
            candidate: true,
            descendant: false,
        }
    }

    fn push(&mut self, bytes: &[u8]) -> bool {
        const PREFIX: &[u8] = b"0::/rynit/";
        for &byte in bytes {
            if byte == b'\n' {
                if self.candidate
                    && (self.offset == PREFIX.len() + self.unit.len() || self.descendant)
                {
                    return true;
                }
                self.offset = 0;
                self.candidate = true;
                self.descendant = false;
                continue;
            }
            if !self.candidate {
                continue;
            }
            let base = PREFIX.len() + self.unit.len();
            if self.offset == base {
                if byte == b'/' {
                    self.descendant = true;
                    self.offset += 1;
                } else {
                    self.candidate = false;
                }
                continue;
            }
            if self.descendant {
                self.offset += 1;
                continue;
            }
            let expected = if self.offset < PREFIX.len() {
                Some(PREFIX[self.offset])
            } else {
                self.unit.get(self.offset - PREFIX.len()).copied()
            };
            if expected == Some(byte) {
                self.offset += 1;
            } else {
                self.candidate = false;
            }
        }
        false
    }
}

fn enable(root: &Path, controller: &str) -> io::Result<()> {
    let parent = root
        .parent()
        .ok_or_else(|| io::Error::other("invalid cgroup root"))?;
    for path in [parent, root] {
        let control = path.join("cgroup.subtree_control");
        if !controller_enabled(&control, controller)? {
            let mut request = [0; 16];
            let request_length = controller.len() + 1;
            if request_length > request.len() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "cgroup controller name exceeds the command buffer",
                ));
            }
            request[0] = b'+';
            request[1..request_length].copy_from_slice(controller.as_bytes());
            write_control(&control, &request[..request_length]).map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!(
                        "cannot enable cgroup controller {controller} at {}: {error}",
                        path.display()
                    ),
                )
            })?;
        }
    }
    Ok(())
}

fn controller_enabled(path: &Path, controller: &str) -> io::Result<bool> {
    let file = File::open(path)?;
    let mut buffer = [MaybeUninit::uninit(); 128];
    let (value, _) = rustix::io::pread(&file, &mut buffer[..], 0)?;
    if value.len() == 128 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "cgroup subtree control exceeds the fixed read buffer",
        ));
    }
    let value = std::str::from_utf8(value).map_err(io::Error::other)?;
    Ok(value
        .split_ascii_whitespace()
        .any(|enabled| enabled == controller))
}

#[cfg(test)]
mod tests {
    use super::{
        CgroupMembership, Group, Pid, ProcessLine, controller_enabled, decimal_bytes,
        for_each_process_at, for_each_process_tree, grant_delegation_access, membership_has_unit,
        proc_cgroup_path, reset_if_present, visit_process_bytes, visit_processes,
    };
    use crate::config::CgroupLimits;
    use std::fs;
    use std::io;
    use std::os::unix::ffi::OsStrExt;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

    fn fixture_path() -> PathBuf {
        let sequence = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "rynit-cgroup-reset-{}-{sequence}",
            std::process::id()
        ))
    }

    #[test]
    fn reset_writes_existing_controls_and_ignores_missing_controls() {
        let path = fixture_path();
        fs::write(&path, "old").unwrap();

        reset_if_present(&path, "100").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "100");

        let missing = path.with_extension("missing");
        assert!(!missing.exists());
        reset_if_present(&missing, "max").unwrap();
        assert!(!missing.exists());

        fs::remove_file(path).unwrap();
    }

    #[test]
    fn decimal_control_values_cover_zero_and_the_full_u64_range() {
        let mut buffer = [0; 20];
        for (value, expected) in [
            (0, b"0".as_slice()),
            (256, b"256".as_slice()),
            (u64::MAX - 1, b"18446744073709551614".as_slice()),
        ] {
            assert_eq!(decimal_bytes(value, &mut buffer), expected);
        }
    }

    #[test]
    fn proc_cgroup_path_formats_pid_without_heap_storage() {
        let mut path = [0; 23];
        assert_eq!(
            proc_cgroup_path(Pid::from_raw(1).unwrap(), &mut path)
                .unwrap()
                .as_os_str()
                .as_bytes(),
            b"/proc/1/cgroup"
        );
        assert_eq!(
            proc_cgroup_path(Pid::from_raw(i32::MAX).unwrap(), &mut path)
                .unwrap()
                .as_os_str()
                .as_bytes(),
            b"/proc/2147483647/cgroup"
        );
    }

    #[test]
    fn membership_check_matches_a_service_and_its_delegated_descendants() {
        assert!(membership_has_unit(
            b"0::/rynit/web.service\n",
            b"web.service"
        ));
        assert!(membership_has_unit(
            b"0::/other\n0::/rynit/web.service\n",
            b"web.service"
        ));
        for input in [
            &b"0::/rynit/web.service-extra\n"[..],
            &b"0::/rynit/web.service"[..],
            &b"0::/rynit/worker.service\n"[..],
        ] {
            assert!(!membership_has_unit(input, b"web.service"));
        }
        assert!(membership_has_unit(
            b"0::/rynit/web.service/delegate/init/worker\n",
            b"web.service"
        ));
    }

    #[test]
    fn streaming_membership_check_matches_across_every_read_boundary() {
        let unit = b"web.service";
        for input in [
            &b"0::/rynit/web.service\n"[..],
            &b"2:cpu:/other\n0::/rynit/web.service\n"[..],
            &b"0::/rynit/web.service/child\n"[..],
            &b"0::/rynit/web.service-extra\n"[..],
            &b"0::/rynit/web.service"[..],
            &b"0::/other\n"[..],
        ] {
            let expected = membership_has_unit(input, unit);
            for chunk_size in 1..=input.len().max(1) {
                let mut matcher = CgroupMembership::new(unit);
                let actual = input.chunks(chunk_size).any(|chunk| matcher.push(chunk));
                assert_eq!(actual, expected, "chunk size {chunk_size}: {input:?}");
            }
        }
    }

    #[test]
    fn delegated_process_scan_visits_nested_cgroups_within_fixed_bounds() {
        let root = fixture_path();
        fs::create_dir_all(root.join("delegate/init/worker")).unwrap();
        let delegate = root.join("delegate");
        let init = delegate.join("init");
        let worker = init.join("worker");
        for path in [
            root.as_path(),
            delegate.as_path(),
            init.as_path(),
            worker.as_path(),
        ] {
            fs::write(path.join("cgroup.procs"), "42\n").unwrap();
        }
        let mut pids = Vec::new();
        let mut count = 0;
        for_each_process_tree(&root, 0, &mut count, &mut |pid| {
            pids.push(pid.as_raw_pid());
            Ok(())
        })
        .unwrap();
        assert_eq!(pids, [42, 42, 42, 42]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn delegation_grants_only_cgroup_management_files_to_the_service_account() {
        use rustix::process::{Gid, Uid};
        use std::os::unix::fs::MetadataExt;

        let root = fixture_path();
        let delegated = root.join("delegate");
        let init = delegated.join("init");
        fs::create_dir_all(&init).unwrap();
        for directory in [&delegated, &init] {
            for file in ["cgroup.procs", "cgroup.threads", "cgroup.subtree_control"] {
                fs::write(directory.join(file), "").unwrap();
            }
            fs::write(directory.join("cpu.max"), "max 100000").unwrap();
        }
        let uid = Uid::from_raw(rustix::process::geteuid().as_raw());
        let gid = Gid::from_raw(rustix::process::getegid().as_raw());

        grant_delegation_access(&delegated, &init, uid, gid).unwrap();

        for directory in [&delegated, &init] {
            assert_eq!(fs::metadata(directory).unwrap().uid(), uid.as_raw());
            assert_eq!(fs::metadata(directory).unwrap().gid(), gid.as_raw());
            for file in ["cgroup.procs", "cgroup.threads", "cgroup.subtree_control"] {
                let metadata = fs::metadata(directory.join(file)).unwrap();
                assert_eq!(metadata.uid(), uid.as_raw());
                assert_eq!(metadata.gid(), gid.as_raw());
            }
        }
        let controller_file = fs::metadata(init.join("cpu.max")).unwrap();
        assert_eq!(controller_file.uid(), rustix::process::geteuid().as_raw());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn delegated_cgroup_cleanup_refuses_a_populated_tree() {
        let root = fixture_path();
        let delegated = root.join("delegate");
        let child = delegated.join("init/worker");
        fs::create_dir_all(&child).unwrap();
        let init = delegated.join("init");
        fs::write(delegated.join("cgroup.events"), "populated 1\n").unwrap();
        fs::write(init.join("cgroup.events"), "populated 1\n").unwrap();
        fs::write(child.join("cgroup.events"), "populated 1\n").unwrap();
        let error = super::cleanup_delegation(&root).unwrap_err();
        assert!(error.to_string().contains("still populated"));
        assert!(delegated.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn process_iteration_skips_invalid_and_truncated_pid_records() {
        let mut pids = Vec::new();
        visit_processes(b"12\ninvalid\n0\n-1\n34", |pid| pids.push(pid.as_raw_pid()));
        assert_eq!(pids, [12]);

        pids.clear();
        visit_processes(b"12\n34\n", |pid| pids.push(pid.as_raw_pid()));
        assert_eq!(pids, [12, 34]);
    }

    #[test]
    fn process_iteration_keeps_records_across_read_boundaries_and_large_lists() {
        let mut pids = Vec::new();
        let mut line = ProcessLine::default();
        visit_process_bytes(b"123", &mut line, &mut |pid| {
            pids.push(pid.as_raw_pid());
            Ok(())
        })
        .unwrap();
        visit_process_bytes(b"45\n678\n", &mut line, &mut |pid| {
            pids.push(pid.as_raw_pid());
            Ok(())
        })
        .unwrap();
        assert_eq!(pids, [12_345, 678]);

        let mut input = Vec::with_capacity(40_000);
        for pid in 1..=5_000 {
            input.extend_from_slice(pid.to_string().as_bytes());
            input.push(b'\n');
        }

        pids.clear();
        line = ProcessLine::default();
        for chunk in input.chunks(4096) {
            visit_process_bytes(chunk, &mut line, &mut |pid| {
                pids.push(pid.as_raw_pid());
                Ok(())
            })
            .unwrap();
        }
        assert_eq!(pids.len(), 5_000);
        assert_eq!(pids.first(), Some(&1));
        assert_eq!(pids.last(), Some(&5_000));
    }

    #[test]
    fn cgroup_process_file_iteration_streams_and_propagates_callback_errors() {
        let path = fixture_path();
        fs::create_dir(&path).unwrap();
        fs::write(path.join("cgroup.procs"), b"123\ninvalid\n456\n").unwrap();

        let mut pids = Vec::new();
        for_each_process_at(&path, |pid| {
            pids.push(pid.as_raw_pid());
            Ok(())
        })
        .unwrap();
        assert_eq!(pids, [123, 456]);

        let error = for_each_process_at(&path, |_| Err(io::Error::other("stop"))).unwrap_err();
        assert_eq!(error.to_string(), "stop");
        fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn controller_state_matches_complete_whitespace_tokens() {
        let path = fixture_path();
        fs::write(&path, "cpu io\n").unwrap();

        assert!(controller_enabled(&path, "cpu").unwrap());
        assert!(controller_enabled(&path, "io").unwrap());
        assert!(!controller_enabled(&path, "i").unwrap());

        fs::remove_file(path).unwrap();
    }

    #[test]
    fn failed_group_setup_removes_only_new_directories() {
        let root = fixture_path();
        fs::create_dir(&root).unwrap();
        let fresh = root.join("fresh");
        assert!(Group::open(&root, "fresh", 4096, CgroupLimits::default(), None).is_err());
        assert!(!fresh.exists());

        let reused = root.join("reused");
        fs::create_dir(&reused).unwrap();
        fs::write(reused.join("cgroup.events"), "populated 1\n").unwrap();
        fs::write(reused.join("pids.max"), "256").unwrap();
        let error = match Group::open(&root, "reused", 4096, CgroupLimits::default(), None) {
            Ok(_) => panic!("accepted a populated group"),
            Err(error) => error,
        };
        assert!(error.to_string().contains("still populated"));
        assert_eq!(fs::read_to_string(reused.join("pids.max")).unwrap(), "256");
        assert!(reused.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn reusing_an_empty_group_resets_present_stale_policy_without_creating_controls() {
        let root = fixture_path();
        let path = root.join("service");
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("cgroup.events"), "populated 0\n").unwrap();
        fs::write(path.join("pids.max"), "256").unwrap();
        fs::write(path.join("memory.max"), "1").unwrap();

        let group = Group::open(&root, "service", 4096, CgroupLimits::default(), None).unwrap();

        assert_eq!(fs::read_to_string(path.join("memory.max")).unwrap(), "max");
        assert!(!path.join("cpu.weight").exists());
        assert_eq!(fs::read_to_string(path.join("pids.max")).unwrap(), "4096");

        drop(group);
        fs::remove_dir_all(root).unwrap();
    }
}
