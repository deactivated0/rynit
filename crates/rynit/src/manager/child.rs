use super::{Manager, Source, launch, monotonic_ns_from_anchor};
use crate::{
    cgroup::Group,
    config::{Kind, MAX_SERVICE_SOCKETS, MAX_SUPPLEMENTARY_GROUPS, ServiceOutput},
    linux,
    logs::{Logs, MAX_LINE},
    mount_namespace,
};
use rustix::event::epoll::EventFlags as E;
use rustix::fd::{AsRawFd, OwnedFd};
use rustix::net::{AddressFamily, SocketFlags, SocketType};
use rustix::process::{self, Gid, Pid, Signal, Uid};
use rustix::thread::CpuSet;
use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::mem::MaybeUninit;
use std::num::NonZeroU64;
use std::ops::Deref;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::Instant;

const PROCESS_SOURCE_CAPACITY: usize = 4;

fn decimal_bytes(mut value: u128, buffer: &mut [u8; 39]) -> &[u8] {
    let mut start = buffer.len();
    loop {
        start -= 1;
        buffer[start] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            return &buffer[start..];
        }
    }
}

fn command_arg_u128(command: &mut Command, value: u128) {
    let mut buffer = [0; 39];
    command.arg(OsStr::from_bytes(decimal_bytes(value, &mut buffer)));
}

fn command_env_u128(command: &mut Command, key: &str, value: u128) {
    let mut buffer = [0; 39];
    command.env(key, OsStr::from_bytes(decimal_bytes(value, &mut buffer)));
}

fn hex_bytes(mut value: u128, buffer: &mut [u8; 32]) -> &[u8] {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for byte in buffer.iter_mut().rev() {
        *byte = HEX[(value & 0xf) as usize];
        value >>= 4;
    }
    buffer
}

fn command_arg_hex_u128(command: &mut Command, value: u128) {
    let mut buffer = [0; 32];
    command.arg(OsStr::from_bytes(hex_bytes(value, &mut buffer)));
}

fn cpu_set_from_mask(bits: &[u64; 16]) -> io::Result<CpuSet> {
    let mut set = CpuSet::new();
    for (word_index, word) in bits.iter().copied().enumerate() {
        let mut remaining = word;
        while remaining != 0 {
            let cpu = word_index * u64::BITS as usize + remaining.trailing_zeros() as usize;
            if cpu >= CpuSet::MAX_CPU {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "CPU affinity is outside the supported CPU-set range",
                ));
            }
            set.set(cpu);
            remaining &= remaining - 1;
        }
    }
    Ok(set)
}

fn validate_supplementary_groups(groups: &[u32]) -> io::Result<()> {
    if groups.len() > MAX_SUPPLEMENTARY_GROUPS {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "too many supplementary groups in service configuration",
        ));
    }
    if groups.contains(&u32::MAX) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid supplementary group ID in service configuration",
        ));
    }
    Ok(())
}

fn set_supplementary_groups(groups: &[u32]) -> io::Result<()> {
    // SAFETY: Linux `gid_t` is `u32` on supported targets. `groups` points to
    // a live, readable slice for the whole synchronous syscall, and an empty
    // slice is valid with a count of zero.
    if unsafe { libc::setgroups(groups.len(), groups.as_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct ProcessTokens {
    values: [u64; PROCESS_SOURCE_CAPACITY],
}

impl ProcessTokens {
    pub(super) fn try_push(&mut self, token: u64) -> bool {
        // Source IDs begin above zero; zero marks the unused tail and avoids
        // storing a separate length byte (and its alignment padding).
        if token == 0 {
            return false;
        }
        let Some(slot) = self.values.iter_mut().find(|slot| **slot == 0) else {
            return false;
        };
        *slot = token;
        true
    }

    pub(super) fn retain(&mut self, mut keep: impl FnMut(&u64) -> bool) {
        let mut len = 0;
        for index in 0..PROCESS_SOURCE_CAPACITY {
            let token = self.values[index];
            if token == 0 {
                break;
            }
            if keep(&token) {
                self.values[len] = token;
                len += 1;
            }
        }
        self.values[len..].fill(0);
    }

    fn len(&self) -> usize {
        self.values
            .iter()
            .position(|token| *token == 0)
            .unwrap_or(PROCESS_SOURCE_CAPACITY)
    }
}

impl Deref for ProcessTokens {
    type Target = [u64];

    fn deref(&self) -> &Self::Target {
        &self.values[..self.len()]
    }
}

pub struct Process {
    pub pid: Pid,
    pub spawned_at_monotonic_ns: u64,
    pub pidfd: Option<OwnedFd>,
    pub group: Option<Group>,
    pub(super) tokens: ProcessTokens,
    pub mount_job: Option<MountJob>,
    pub handoff: Option<Box<super::forking::PidFileSnapshot>>,
    // Epoll source tokens start above zero and advance with checked_add, so
    // the niche keeps this optional identifier pointer-sized.
    pub(super) exec_status: Option<NonZeroU64>,
    isolated_group: bool,
}

// Until a successful spawn transfers ownership to Process, every early
// return must remove the empty service cgroup. The kernel refuses removal of
// a populated cgroup, so this cannot delete a live process tree.
struct PendingGroup(Option<Group>);

impl Drop for PendingGroup {
    fn drop(&mut self) {
        if let Some(group) = &self.0 {
            let _ = group.remove_if_empty();
        }
    }
}

pub(super) enum MountCommand {
    Start,
    Detach(u128),
    Expire(OwnedFd),
}

pub(super) enum MountJob {
    Attach(OwnedFd),
    CryptAttach(OwnedFd),
    Automount { reply: OwnedFd, events: OwnedFd },
    Detach,
    Expire,
}

#[derive(Clone, Copy)]
enum Hook {
    Reload,
    StartPre(usize),
    StartPost(usize),
    Stop(usize),
    StopPost(usize),
}

impl Process {
    pub(super) fn from_handoff(
        pid: Pid,
        spawned_at_monotonic_ns: u64,
        pidfd: OwnedFd,
        group: Option<Group>,
        tokens: ProcessTokens,
        isolated_group: bool,
    ) -> Self {
        Self {
            pid,
            spawned_at_monotonic_ns,
            pidfd: Some(pidfd),
            group,
            tokens,
            mount_job: None,
            handoff: None,
            exec_status: None,
            isolated_group,
        }
    }

    #[cfg(test)]
    pub(super) fn test_process(pid: Pid) -> Self {
        Self {
            pid,
            spawned_at_monotonic_ns: 0,
            pidfd: None,
            group: None,
            tokens: ProcessTokens::default(),
            mount_job: None,
            handoff: None,
            exec_status: None,
            isolated_group: false,
        }
    }

    pub(super) fn become_daemon(&mut self, pid: Pid, pidfd: OwnedFd) {
        self.pid = pid;
        self.pidfd = Some(pidfd);
        // The launcher group ID is no longer pinned after reaping it.
        self.isolated_group = false;
    }

    pub fn signal(&self, signal: Signal) {
        if let Some(pidfd) = &self.pidfd {
            let _ = process::pidfd_send_signal(pidfd, signal);
        } else {
            let _ = process::kill_process(self.pid, signal);
        }
        // The manager only calls this method before reaping the group leader.
        if self.isolated_group {
            let _ = process::kill_process_group(self.pid, signal);
        }
        if let Some(group) = &self.group {
            if signal == Signal::KILL {
                let _ = group.kill();
            }
            if signal == Signal::TERM {
                group.terminate();
            }
        }
    }

    pub(super) fn kill_descendants_after_exit(&self) {
        // `reap` calls this after waitid(WEXITED | WNOWAIT) has confirmed that
        // the leader exited, but before the specific waitid reaps it. Its PID
        // is still pinned, and a pidfd signal can only target that dead leader;
        // kill the process group and service cgroup directly instead.
        if self.isolated_group {
            let _ = process::kill_process_group(self.pid, Signal::KILL);
        }
        if let Some(group) = &self.group {
            let _ = group.kill();
        }
    }

    pub fn signal_main(&self, signal: Signal) -> io::Result<()> {
        if let Some(pidfd) = &self.pidfd {
            match process::pidfd_send_signal(pidfd, signal) {
                Ok(()) => return Ok(()),
                Err(rustix::io::Errno::NOSYS) => {}
                Err(error) => return Err(error.into()),
            }
        }
        process::kill_process(self.pid, signal).map_err(Into::into)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum LogLevel {
    Info = 0,
    Error = 1,
}

impl LogLevel {
    fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Error => "err",
        }
    }
}

pub struct LogReader {
    pub fd: OwnedFd,
    pub unit: usize,
    pub(super) level: LogLevel,
    pub line: Vec<u8>,
    pub dropped: bool,
    pub tokens: u8,
    pub refill_monotonic_ns: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LogRead {
    Retry,
    Progress,
    Closed,
}

pub(super) fn read_log_event(
    logs: &mut Logs,
    reader: &mut LogReader,
    started: Instant,
    started_monotonic_ns: u64,
) -> LogRead {
    let mut buffer = [MaybeUninit::uninit(); 4096];
    let bytes = match rustix::io::read(&reader.fd, &mut buffer[..]) {
        Ok((bytes, _)) => bytes,
        Err(rustix::io::Errno::AGAIN) => return LogRead::Retry,
        Err(rustix::io::Errno::INTR) => return LogRead::Progress,
        Err(_) => &mut [],
    };
    let close = bytes.is_empty();
    let now = Instant::now();
    let now_ns = monotonic_ns_from_anchor(started, started_monotonic_ns, now);
    let at = now.saturating_duration_since(started).as_millis() as u64;
    if now_ns.saturating_sub(reader.refill_monotonic_ns) >= 1_000_000_000 {
        reader.tokens = 32;
        reader.refill_monotonic_ns = now_ns;
    }
    // Fragments and rate-limited reads may produce no records. Sample wall
    // time only if a record is emitted, and share it across this read.
    let mut wall_ms = None;
    consume_log_bytes_with_wall_ms(logs, reader, bytes, at, &mut wall_ms);
    if close {
        finish_log_stream_with_wall_ms(logs, reader, at, &mut wall_ms);
        LogRead::Closed
    } else {
        LogRead::Progress
    }
}

fn emit_log_line(logs: &mut Logs, reader: &mut LogReader, at: u64, wall_ms: &mut Option<u128>) {
    push_log_line(
        logs,
        reader.unit,
        reader.level.as_str(),
        &mut reader.tokens,
        at,
        wall_ms,
        (!reader.dropped).then_some(reader.line.as_slice()),
    );
    reader.line.clear();
    reader.dropped = false;
}

fn push_log_line(
    logs: &mut Logs,
    unit: usize,
    level: &'static str,
    tokens: &mut u8,
    at: u64,
    wall_ms: &mut Option<u128>,
    line: Option<&[u8]>,
) {
    if *tokens > 0 {
        let wall_ms = *wall_ms.get_or_insert_with(crate::logs::wall_clock_ms);
        if let Some(line) = line {
            logs.push_with_wall_ms(at, wall_ms, unit, level, line);
        } else {
            logs.push_with_wall_ms(
                at,
                wall_ms,
                unit,
                "warning",
                b"service log line dropped (oversized or rate limited)",
            );
        }
        *tokens -= 1;
        if *tokens == 0 {
            logs.push_with_wall_ms(at, wall_ms, unit, "warning", b"log rate limited");
        }
    }
}

fn consume_log_bytes_with_wall_ms(
    logs: &mut Logs,
    reader: &mut LogReader,
    bytes: &[u8],
    at: u64,
    wall_ms: &mut Option<u128>,
) {
    for chunk in bytes.split_inclusive(|&byte| byte == b'\n') {
        if reader.tokens == 0 {
            // Nothing can be emitted before the next refill. A partial tail
            // still needs to be discarded through its next newline.
            reader.line.clear();
            reader.dropped = bytes.last() != Some(&b'\n');
            break;
        }
        let line = chunk.strip_suffix(b"\n");
        if let Some(line) = line
            && reader.line.is_empty()
            && !reader.dropped
        {
            push_log_line(
                logs,
                reader.unit,
                reader.level.as_str(),
                &mut reader.tokens,
                at,
                wall_ms,
                (line.len() <= MAX_LINE).then_some(line),
            );
            continue;
        }
        let content = line.unwrap_or(chunk);
        if !reader.dropped {
            let available = MAX_LINE - reader.line.len();
            reader
                .line
                .extend_from_slice(&content[..content.len().min(available)]);
            reader.dropped = content.len() > available;
        }
        if line.is_some() {
            emit_log_line(logs, reader, at, wall_ms);
        }
    }
}

fn finish_log_stream_with_wall_ms(
    logs: &mut Logs,
    reader: &mut LogReader,
    at: u64,
    wall_ms: &mut Option<u128>,
) {
    if !reader.line.is_empty() || reader.dropped {
        emit_log_line(logs, reader, at, wall_ms);
    }
}

impl LogReader {
    fn new(fd: OwnedFd, unit: usize, level: LogLevel, refill_monotonic_ns: u64) -> Self {
        Self {
            fd,
            unit,
            level,
            line: Vec::new(),
            dropped: false,
            tokens: 32,
            refill_monotonic_ns,
        }
    }

    pub(super) fn from_handoff(
        fd: OwnedFd,
        unit: usize,
        level: LogLevel,
        line: Vec<u8>,
        dropped: bool,
        tokens: u8,
        refill_monotonic_ns: u64,
    ) -> Self {
        Self {
            fd,
            unit,
            level,
            line,
            dropped,
            tokens,
            refill_monotonic_ns,
        }
    }
}

fn log_pipe() -> io::Result<(OwnedFd, OwnedFd)> {
    let (read, write) = rustix::pipe::pipe_with(rustix::pipe::PipeFlags::CLOEXEC)?;
    rustix::fs::fcntl_setfl(&read, rustix::fs::OFlags::NONBLOCK)?;
    Ok((read, write))
}

impl Manager {
    pub(super) fn add_source(&mut self, source: Source, flags: E) -> io::Result<u64> {
        let token = self.next_token;
        self.next_token = self
            .next_token
            .checked_add(1)
            .ok_or_else(|| io::Error::other("epoll token exhaustion"))?;
        linux::watch(&self.epoll, source.fd(), token, flags)?;
        self.sources.insert(token, source);
        Ok(token)
    }

    fn add_process_source(
        &mut self,
        tokens: &mut ProcessTokens,
        source: Source,
    ) -> io::Result<u64> {
        let token = match self.add_source(source, E::IN) {
            Ok(token) => token,
            Err(error) => {
                self.remove_sources(tokens);
                return Err(error);
            }
        };
        if !tokens.try_push(token) {
            self.sources.remove(&token);
            self.remove_sources(tokens);
            return Err(io::Error::other("process has too many event sources"));
        }
        Ok(token)
    }

    pub(super) fn spawn(&mut self, id: usize) -> io::Result<Process> {
        let connection =
            if self.accept_service(id) {
                Some(self.states[id].take_accepted_connection().ok_or_else(|| {
                    io::Error::other("Accept=yes service has no queued connection")
                })?)
            } else {
                None
            };
        if connection.is_some() {
            self.arm_service_sockets(id);
        }
        self.spawn_job_with(id, MountCommand::Start, None, connection)
    }

    pub(super) fn spawn_reload(&mut self, id: usize) -> io::Result<Process> {
        self.spawn_job_with(id, MountCommand::Start, Some(Hook::Reload), None)
    }

    pub(super) fn spawn_start_pre(&mut self, id: usize, index: usize) -> io::Result<Process> {
        self.spawn_job_with(id, MountCommand::Start, Some(Hook::StartPre(index)), None)
    }

    pub(super) fn spawn_start_post(&mut self, id: usize, index: usize) -> io::Result<Process> {
        self.spawn_job_with(id, MountCommand::Start, Some(Hook::StartPost(index)), None)
    }

    pub(super) fn spawn_exec_stop(&mut self, id: usize, index: usize) -> io::Result<Process> {
        self.spawn_job_with(id, MountCommand::Start, Some(Hook::Stop(index)), None)
    }

    pub(super) fn spawn_stop_post(&mut self, id: usize, index: usize) -> io::Result<Process> {
        self.spawn_job_with(id, MountCommand::Start, Some(Hook::StopPost(index)), None)
    }

    pub(super) fn spawn_job(&mut self, id: usize, operation: MountCommand) -> io::Result<Process> {
        self.spawn_job_with(id, operation, None, None)
    }

    fn spawn_job_with(
        &mut self,
        id: usize,
        operation: MountCommand,
        hook: Option<Hook>,
        connection: Option<OwnedFd>,
    ) -> io::Result<Process> {
        let unit = &self.graph.units[id];
        let simple = unit.kind == Kind::Simple;
        let is_reload = matches!(hook, Some(Hook::Reload));
        let is_start_pre = matches!(hook, Some(Hook::StartPre(_)));
        let is_start_post = matches!(hook, Some(Hook::StartPost(_)));
        let is_stop = matches!(hook, Some(Hook::Stop(_)));
        let is_stop_post = matches!(hook, Some(Hook::StopPost(_)));
        let is_hook = hook.is_some();
        let namespace = if let Some(policy) = &unit.mount_namespace {
            if !self.system {
                return Err(io::Error::other(
                    "mount namespace directives require the system manager",
                ));
            }
            Some(mount_namespace::Setup::new(
                policy,
                unit.directory.as_deref(),
            )?)
        } else {
            None
        };
        let capabilities = unit.capabilities;
        let capability_policy = capabilities.configured();
        if capability_policy && !self.system {
            return Err(io::Error::other(
                "capability directives require the system manager",
            ));
        }
        let handoff = if !is_hook && let Some(path) = &unit.pid_file {
            if self.cgroup_root.is_none() {
                return Err(io::Error::other(
                    "forking services require a system cgroup v2 hierarchy",
                ));
            }
            Some(Box::new(super::forking::PidFileSnapshot::new(
                path,
                unit.uid.unwrap_or(0),
            )?))
        } else {
            None
        };
        let mut mount_job = None;
        let mut worker_input = None;
        let mut worker_output = None;
        let mut isolated_group = true;
        let mut reload_main_pid = None;
        let mut command = if let Some(hook) = hook {
            let arguments = match hook {
                Hook::Reload => Some(&unit.reload_command),
                Hook::StartPre(index) => unit.start_pre.get(index),
                Hook::StartPost(index) => unit.start_post.get(index),
                Hook::Stop(index) => unit.stop_command.get(index),
                Hook::StopPost(index) => unit.stop_post.get(index),
            }
            .ok_or_else(|| io::Error::other("missing hook command"))?;
            let executable = arguments
                .first()
                .ok_or_else(|| io::Error::other("missing hook program"))?;
            let mut command = if is_reload || is_stop {
                let main_pid = self.states[id]
                    .process
                    .as_ref()
                    .map_or(0, |process| process.pid.as_raw_pid())
                    .to_string();
                let executable = executable
                    .replace("${MAINPID}", &main_pid)
                    .replace("$MAINPID", &main_pid);
                reload_main_pid = Some(main_pid);
                Command::new(executable)
            } else {
                Command::new(executable)
            };
            if is_reload || is_stop {
                let main_pid = reload_main_pid.as_deref().unwrap_or("0");
                command.args(arguments[1..].iter().map(|argument| {
                    argument
                        .replace("${MAINPID}", main_pid)
                        .replace("$MAINPID", main_pid)
                }));
            } else {
                command.args(&arguments[1..]);
            }
            command
        } else if let Some(spec) = &unit.crypt {
            if !self.system {
                return Err(io::Error::other("LUKS units require the system manager"));
            }
            let mut command = Command::new("/usr/lib/rynit/rynit-mount");
            match operation {
                MountCommand::Start if !self.mounts.contains_key(&id) => {
                    let (reply, writer) = log_pipe()?;
                    command
                        .arg("crypt-open")
                        .arg(&spec.name)
                        .arg(&spec.device)
                        .arg(&spec.key)
                        .arg(if spec.read_only { "1" } else { "0" });
                    worker_output = Some(writer);
                    mount_job = Some(MountJob::CryptAttach(reply));
                }
                MountCommand::Detach(identity) => {
                    command.arg("crypt-close").arg(&spec.name);
                    command_arg_hex_u128(&mut command, identity);
                    mount_job = Some(MountJob::Detach);
                }
                _ => {
                    return Err(io::Error::other(
                        "LUKS unit has an incompatible storage operation",
                    ));
                }
            }
            command
        } else if let Some(spec) = &unit.swap {
            if !self.system {
                return Err(io::Error::other("swap units require the system manager"));
            }
            let mut command = Command::new("/usr/lib/rynit/rynit-mount");
            match operation {
                MountCommand::Start if !self.mounts.contains_key(&id) => {
                    let (reply, writer) = log_pipe()?;
                    command.arg("swap-on").arg(&spec.path);
                    if let Some(priority) = spec.priority {
                        command_arg_u128(&mut command, u128::from(priority));
                    } else {
                        command.arg("-1");
                    }
                    if let Some(bytes) = spec.zram_bytes {
                        command_arg_u128(&mut command, u128::from(bytes));
                    }
                    worker_output = Some(writer);
                    mount_job = Some(MountJob::Attach(reply));
                }
                MountCommand::Detach(identity) => {
                    command.arg("swap-off").arg(&spec.path);
                    command_arg_u128(&mut command, identity);
                    if let Some(bytes) = spec.zram_bytes {
                        command_arg_u128(&mut command, u128::from(bytes));
                    }
                    mount_job = Some(MountJob::Detach);
                }
                _ => {
                    return Err(io::Error::other(
                        "swap has an incompatible storage operation",
                    ));
                }
            }
            command
        } else if unit.kind.is_storage_job() {
            if !self.system {
                return Err(io::Error::other("mount units require the system manager"));
            }
            let trigger = unit.automount_spec();
            let beneath = self
                .graph
                .automount_for(id)
                .and_then(|id| self.mounts.get(&id))
                .copied();
            isolated_group = trigger.is_none() && beneath.is_none();
            // The kernel may start PID 1 in group zero, so establish a real
            // group before arming autofs when this manager is not PID 1.
            if !isolated_group && process::getpgrp().as_raw_pid() != 1 {
                process::setsid()?;
            }
            let mut command = Command::new("/usr/lib/rynit/rynit-mount");
            let path = unit
                .mount
                .as_ref()
                .map(|spec| &spec.where_)
                .or_else(|| trigger.map(|spec| &spec.path))
                .ok_or_else(|| io::Error::other("missing mount path"))?;
            match operation {
                MountCommand::Detach(identity) => {
                    command.arg("detach").arg(path);
                    command_arg_u128(&mut command, identity);
                    command_arg_u128(&mut command, beneath.unwrap_or(0));
                    mount_job = Some(MountJob::Detach);
                }
                MountCommand::Expire(control) => {
                    command.arg("expire");
                    worker_input = Some(control);
                    mount_job = Some(MountJob::Expire);
                }
                MountCommand::Start => {
                    if self.mounts.contains_key(&id) {
                        return Err(io::Error::other(
                            "stop the managed mount before retrying startup",
                        ));
                    }
                    if let Some(spec) = trigger {
                        let (events, writer) = log_pipe()?;
                        let (reply, child) = rustix::net::socketpair(
                            AddressFamily::UNIX,
                            SocketType::SEQPACKET,
                            SocketFlags::CLOEXEC,
                            None,
                        )?;
                        command.arg("automount").arg(path);
                        command_arg_u128(&mut command, u128::from(spec.idle_secs));
                        worker_input = Some(writer);
                        worker_output = Some(child);
                        mount_job = Some(MountJob::Automount { reply, events });
                    } else if let Some(spec) = &unit.mount {
                        command
                            .args(["attach", &spec.what])
                            .arg(path)
                            .args([&spec.filesystem, &spec.options]);
                        command_arg_u128(&mut command, beneath.unwrap_or(0));
                        let (reply, child) = log_pipe()?;
                        worker_output = Some(child);
                        mount_job = Some(MountJob::Attach(reply));
                    }
                }
            }
            command
        } else {
            let executable = unit
                .command
                .first()
                .ok_or_else(|| io::Error::other("missing program"))?;
            let mut command = Command::new(executable);
            command.args(&unit.command[1..]);
            command
        };
        let environment_files = crate::config::load_environment_files(
            &unit.environment_files,
            if self.system { 0 } else { self.uid },
        )?;
        if self.system {
            command
                .env_clear()
                .env("PATH", "/usr/bin:/usr/sbin")
                .env("HOME", "/")
                .env("LANG", "C.UTF-8");
        }
        command.envs(&environment_files);
        if let Some(main_pid) = &reload_main_pid {
            command
                .env("MAINPID", main_pid)
                .env("RYNIT_MAINPID", main_pid);
        }
        command.envs(&unit.env);
        if !self.system {
            command.env_remove("RYNIT_NOTIFY_FD");
        }
        if !self.system || unit.env.contains_key("RYNIT_WATCHDOG_USEC") {
            command.env_remove("RYNIT_WATCHDOG_USEC");
        }
        let mut listener_fds = [0; MAX_SERVICE_SOCKETS];
        let mut listener_manifest = None;
        let count = if is_hook {
            0
        } else {
            self.inherited_listeners(id, &mut listener_manifest, &mut listener_fds)?
        };
        if count != 0 {
            let manifest = listener_manifest
                .ok_or_else(|| io::Error::other("inherited listener manifest is missing"))?;
            command.env("RYNIT_LISTEN_FDS", manifest);
        } else if !self.system {
            command.env_remove("RYNIT_LISTEN_FDS");
        }
        if namespace.is_none()
            && let Some(path) = &unit.directory
        {
            command.current_dir(path);
        }
        let mut stdout_log = None;
        let mut stderr_log = None;
        if connection.is_some() && unit.output == ServiceOutput::Console {
            return Err(io::Error::other(
                "Accept=yes services cannot use Console=yes",
            ));
        }
        if unit.output == ServiceOutput::Console {
            if !self.system {
                return Err(io::Error::other("Console=yes requires the system manager"));
            }
            let serial = File::options()
                .read(true)
                .write(true)
                .open("/dev/console")?;
            command
                .stdin(Stdio::from(serial.try_clone()?))
                .stdout(Stdio::from(serial.try_clone()?))
                .stderr(Stdio::from(serial));
        } else {
            let log_refill = (unit.output == ServiceOutput::Capture)
                .then(|| self.monotonic_ns_at(Instant::now()));
            let has_connection = connection.is_some();
            if let Some(connection) = connection {
                let input = File::from(connection);
                let output = input.try_clone()?;
                command
                    .stdin(Stdio::from(input))
                    .stdout(Stdio::from(output));
            } else {
                command.stdin(worker_input.map_or_else(Stdio::null, Stdio::from));
            }
            if !has_connection && let Some(reply) = worker_output {
                command.stdout(Stdio::from(reply));
            } else if !has_connection {
                if let Some(refill) = log_refill.filter(|_| !unit.kind.is_storage_job()) {
                    let (stdout, out) = log_pipe()?;
                    command.stdout(Stdio::from(out));
                    stdout_log = Some(LogReader::new(stdout, id, LogLevel::Info, refill));
                } else {
                    command.stdout(Stdio::null());
                }
            }
            if let Some(refill) = log_refill {
                let (stderr, err) = log_pipe()?;
                command.stderr(Stdio::from(err));
                stderr_log = Some(LogReader::new(stderr, id, LogLevel::Error, refill));
            } else {
                command.stderr(Stdio::null());
            }
        }
        // The packaged mount worker issues system calls directly and has no
        // descendants. A cgroup would add filesystem work to every operation.
        if unit.cgroup_limits.configured() && self.cgroup_root.is_none() {
            return Err(io::Error::other(
                "configured cgroup controls require the system cgroup v2 manager",
            ));
        }
        if unit.delegate && self.cgroup_root.is_none() {
            return Err(io::Error::other(
                "Delegate requires the system cgroup v2 manager",
            ));
        }
        if unit.delegate && !self.system {
            return Err(io::Error::other(
                "Delegate requires the system cgroup v2 manager",
            ));
        }
        let retained_group = if is_start_pre || !is_hook {
            self.states[id].start_pre_group.take()
        } else {
            None
        };
        let mut group = PendingGroup(
            if is_reload || is_start_post || unit.kind.is_storage_job() {
                None
            } else if let Some(group) = retained_group {
                Some(*group)
            } else {
                self.cgroup_root
                    .as_ref()
                    .map(|root| {
                        let name;
                        let cgroup_name = if is_stop {
                            name = format!("{}.stop-{}", unit.name, self.states[id].stop_index);
                            &name
                        } else if is_stop_post {
                            name = format!(
                                "{}.stop-post-{}",
                                unit.name, self.states[id].stop_post_index
                            );
                            &name
                        } else {
                            &unit.name
                        };
                        let delegation = unit.delegate.then_some((
                            Uid::from_raw(unit.uid.unwrap_or(0)),
                            Gid::from_raw(unit.gid.unwrap_or(0)),
                        ));
                        Group::open(
                            root,
                            cgroup_name,
                            unit.pids_max,
                            unit.cgroup_limits,
                            delegation,
                        )
                    })
                    .transpose()?
            },
        );
        if unit.delegate {
            let delegated_path = group
                .0
                .as_ref()
                .and_then(|group| group.delegation_path())
                .or_else(|| {
                    self.states[id]
                        .process
                        .as_ref()
                        .and_then(|process| process.group.as_ref())
                        .and_then(Group::delegation_path)
                })
                .ok_or_else(|| io::Error::other("service delegation cgroup is unavailable"))?;
            command.env("RYNIT_CGROUP", delegated_path);
        }
        let membership = if is_reload || is_start_post {
            self.states[id]
                .process
                .as_ref()
                .and_then(|process| process.group.as_ref())
                .map(Group::membership)
                .transpose()?
        } else {
            group.0.as_ref().map(Group::membership).transpose()?
        };
        if handoff.is_some()
            && let Some(group) = &group.0
        {
            group.verify_kill_available()?;
        }
        let notifier = if unit.kind == Kind::Notify && !is_hook {
            let (read, write) = rustix::net::socketpair(
                AddressFamily::UNIX,
                SocketType::DGRAM,
                SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
                None,
            )?;
            let notify_fd = u32::try_from(write.as_raw_fd())
                .map_err(|_| io::Error::other("invalid notification file descriptor"))?;
            command_env_u128(&mut command, "RYNIT_NOTIFY_FD", u128::from(notify_fd));
            if let Some(ms) = unit.watchdog_ms {
                let usec = ms
                    .checked_mul(1000)
                    .ok_or_else(|| io::Error::other("invalid watchdog interval"))?;
                command_env_u128(&mut command, "RYNIT_WATCHDOG_USEC", u128::from(usec));
            }
            Some((read, write))
        } else {
            None
        };
        let notify_fd = notifier.as_ref().map(|pair| pair.1.as_raw_fd());
        let member_fd = membership.as_ref().map(AsRawFd::as_raw_fd);
        let credentials = match (unit.uid, unit.gid) {
            (None, None) => None,
            (Some(uid), Some(gid)) => Some((uid, gid)),
            (None, Some(gid)) => Some((0, gid)),
            (Some(_), None) => {
                return Err(io::Error::other(
                    "User requires an explicit or primary Group",
                ));
            }
        };
        let supplementary_groups = unit.supplementary_groups.clone();
        let group_ids = supplementary_groups.as_slice();
        if !self.system && (credentials.is_some() || !group_ids.is_empty()) {
            return Err(io::Error::other(
                "User/Group/SupplementaryGroups require the system manager",
            ));
        }
        validate_supplementary_groups(group_ids)?;
        let no_new_privileges = unit.no_new_privileges;
        let seccomp_profile = unit.seccomp_profile;
        let resource_limits = unit.resource_limits.as_array();
        let affinity = unit
            .cpu_affinity
            .as_ref()
            .map(|bits| cpu_set_from_mask(bits))
            .transpose()?;
        let exec = if (self.async_launch && (unit.kind != Kind::Simple || is_hook))
            || unit.kind == Kind::Exec
        {
            Some(launch::Status::pipe(id)?)
        } else {
            None
        };

        let mut tokens = ProcessTokens::default();
        for reader in [stdout_log, stderr_log].into_iter().flatten() {
            self.add_process_source(&mut tokens, Source::Log(reader))?;
        }
        let _notify_sender = if let Some((read, write)) = notifier {
            self.add_process_source(&mut tokens, Source::Notify(read, id))?;
            Some(write)
        } else {
            None
        };
        let exec = if let Some((status, writer)) = exec {
            let reader = status.fd.as_raw_fd();
            let token = self.add_process_source(&mut tokens, Source::Exec(status))?;
            Some((token, reader, writer))
        } else {
            None
        };
        let exec_writer = exec.as_ref().map(|(_, _, writer)| writer.as_raw_fd());

        // SAFETY: these inherited descriptors remain open through spawn. The
        // post-fork closure only calls async-signal-safe Linux operations and
        // uses stack data. It never allocates or changes state in the parent.
        // Rustix's thread credential syscalls are process-equivalent here:
        // clone/fork leaves this child as a single-threaded process.
        unsafe {
            command.pre_exec(move || {
                if let Some(requested) = &affinity {
                    rustix::thread::sched_setaffinity(None, requested).map_err(io::Error::from)?;
                    let effective =
                        rustix::thread::sched_getaffinity(None).map_err(io::Error::from)?;
                    if effective != *requested {
                        return Err(io::Error::from_raw_os_error(libc::EINVAL));
                    }
                }
                for (resource, limit) in [
                    rustix::process::Resource::Nofile,
                    rustix::process::Resource::Core,
                    rustix::process::Resource::As,
                    rustix::process::Resource::Nproc,
                ]
                .into_iter()
                .zip(resource_limits)
                {
                    if let Some((soft, hard)) = limit {
                        rustix::process::setrlimit(
                            resource,
                            rustix::process::Rlimit {
                                current: Some(soft),
                                maximum: Some(hard),
                            },
                        )
                        .map_err(io::Error::from)?;
                    }
                }
                if isolated_group {
                    rustix::process::setsid().map_err(io::Error::from)?;
                }
                if let Some(fd) = member_fd
                    && libc::write(fd, b"0".as_ptr().cast(), 1) != 1
                {
                    return Err(io::Error::last_os_error());
                }
                if let Some(namespace) = &namespace {
                    namespace.install()?;
                }
                if let Some(fd) = notify_fd
                    && libc::fcntl(fd, libc::F_SETFD, 0) < 0
                {
                    return Err(io::Error::last_os_error());
                }
                for &fd in &listener_fds[..count] {
                    if libc::fcntl(fd, libc::F_SETFD, 0) < 0 {
                        return Err(io::Error::last_os_error());
                    }
                }
                let kept_capabilities = if capability_policy {
                    capabilities.prepare(credentials.map(|(uid, _)| uid))?
                } else {
                    false
                };
                let supplementary_groups = supplementary_groups.as_slice();
                if let Some((uid, gid)) = credentials {
                    set_supplementary_groups(supplementary_groups)?;
                    rustix::thread::set_thread_gid(Gid::from_raw(gid)).map_err(io::Error::from)?;
                    rustix::thread::set_thread_uid(Uid::from_raw(uid)).map_err(io::Error::from)?;
                } else if !supplementary_groups.is_empty() {
                    set_supplementary_groups(supplementary_groups)?;
                }
                if capability_policy {
                    capabilities.finish(kept_capabilities)?;
                }
                if no_new_privileges {
                    rustix::thread::set_no_new_privs(true).map_err(io::Error::from)?;
                }
                if let Some(namespace) = &namespace {
                    namespace.enter_working_dir()?;
                }
                let mut empty = std::mem::zeroed();
                libc::sigemptyset(&mut empty);
                if libc::sigprocmask(libc::SIG_SETMASK, &empty, std::ptr::null_mut()) == -1 {
                    return Err(io::Error::last_os_error());
                }
                if let Some(profile) = seccomp_profile {
                    profile.install()?;
                }
                if let Some(writer) = exec_writer {
                    launch::report(writer, 0)?;
                }
                Ok(())
            });
        }
        let exec_status = exec
            .as_ref()
            .map(|(token, _, _)| {
                NonZeroU64::new(*token)
                    .ok_or_else(|| io::Error::other("exec source token cannot be zero"))
            })
            .transpose()?;
        let spawned_at_monotonic_ns = self.monotonic_ns_at(Instant::now());
        let result = if let Some((_, reader, writer)) = exec {
            launch::spawn(command, reader, writer)
        } else if simple && !is_hook {
            launch::spawn_unconfirmed(command)
        } else {
            command.spawn().map(|child| launch::Spawned {
                pid: Pid::from_child(&child),
                pidfd: None,
            })
        };
        let launch::Spawned { pid, pidfd } = match result {
            Ok(spawned) => spawned,
            Err(err) => {
                self.remove_sources(&tokens);
                return Err(err);
            }
        };
        let pidfd = pidfd
            .or_else(|| process::pidfd_open(pid, process::PidfdFlags::NONBLOCK).ok())
            .or_else(|| process::pidfd_open(pid, process::PidfdFlags::empty()).ok());
        // The retained pidfd is for identity-safe signalling. Reaping is
        // driven by signalfd so adopted children are covered as well.
        Ok(Process {
            pid,
            spawned_at_monotonic_ns,
            pidfd,
            group: group.0.take(),
            tokens,
            mount_job,
            handoff,
            exec_status,
            isolated_group,
        })
    }

    pub(super) fn remove_sources(&mut self, tokens: &[u64]) {
        for token in tokens {
            self.sources.remove(token);
        }
    }

    pub(super) fn finish_process_sources(&mut self, tokens: &[u64]) {
        for &token in tokens {
            for _ in 0..4 {
                if !self.log_event(token) {
                    break;
                }
            }
            self.sources.remove(&token);
        }
    }

    /// Returns whether another bounded read may make progress now.
    pub(super) fn log_event(&mut self, token: u64) -> bool {
        let started = self.started;
        let started_monotonic_ns = self.started_monotonic_ns;
        let read = {
            let logs = &mut self.logs;
            let Some(Source::Log(reader)) = self.sources.get_mut(&token) else {
                return false;
            };
            read_log_event(logs, reader, started, started_monotonic_ns)
        };
        if read == LogRead::Closed {
            self.sources.remove(&token);
        }
        read == LogRead::Progress
    }
}

#[cfg(test)]
mod tests {
    use super::{
        LogLevel, LogReader, Process, ProcessTokens, consume_log_bytes_with_wall_ms,
        cpu_set_from_mask, decimal_bytes, finish_log_stream_with_wall_ms, hex_bytes,
        validate_supplementary_groups,
    };
    use crate::logs::{Logs, MAX_LINE};
    use rustix::process::Pid;

    #[test]
    fn decimal_command_values_cover_u128_boundaries() {
        let mut buffer = [0; 39];
        for (value, expected) in [
            (0, "0"),
            (9, "9"),
            (10, "10"),
            (u64::MAX as u128, "18446744073709551615"),
            (u128::MAX, "340282366920938463463374607431768211455"),
        ] {
            assert_eq!(decimal_bytes(value, &mut buffer), expected.as_bytes());
        }
    }

    #[test]
    fn hexadecimal_command_values_are_fixed_width_and_lowercase() {
        let mut buffer = [0; 32];
        assert_eq!(
            hex_bytes(0, &mut buffer),
            b"00000000000000000000000000000000"
        );
        assert_eq!(
            hex_bytes(0x1234, &mut buffer),
            b"00000000000000000000000000001234"
        );
        assert_eq!(
            hex_bytes(u128::MAX, &mut buffer),
            b"ffffffffffffffffffffffffffffffff"
        );
    }

    #[test]
    fn log_reads_only_buffer_fragments_and_keep_rate_limited_tail_state() {
        let (fd, _writer) = rustix::pipe::pipe().unwrap();
        let mut reader = LogReader::new(fd, 0, LogLevel::Info, 0);
        reader.tokens = 2;
        let mut logs = Logs::new();

        consume_log_bytes_with_wall_ms(&mut logs, &mut reader, b"complete\nfrag", 1, &mut Some(1));
        assert_eq!(reader.line, b"frag");
        consume_log_bytes_with_wall_ms(
            &mut logs,
            &mut reader,
            b"ment\nignored\ntail",
            2,
            &mut Some(2),
        );
        assert!(reader.line.is_empty());
        assert!(reader.dropped);
        assert_eq!(reader.tokens, 0);

        reader.tokens = 32;
        consume_log_bytes_with_wall_ms(&mut logs, &mut reader, b" end\nnew\n", 3, &mut Some(3));
        let snapshot = logs.snapshot().unwrap();
        let messages: Vec<_> = snapshot.records.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(
            messages,
            [
                "complete",
                "fragment",
                "log rate limited",
                "service log line dropped (oversized or rate limited)",
                "new",
            ]
        );
        assert!(!reader.dropped);
    }

    #[test]
    fn overlong_service_log_line_is_dropped_as_a_whole() {
        let (fd, _writer) = rustix::pipe::pipe().unwrap();
        let mut reader = LogReader::new(fd, 0, LogLevel::Info, 0);
        reader.tokens = 2;
        let mut logs = Logs::new();
        let mut oversized = vec![b'x'; MAX_LINE + 1];
        oversized.push(b'\n');

        consume_log_bytes_with_wall_ms(&mut logs, &mut reader, &oversized, 7, &mut Some(7));

        let record = logs.snapshot().unwrap().records.pop().unwrap();
        assert_eq!(record.level, 2);
        assert_eq!(
            record.text,
            "service log line dropped (oversized or rate limited)"
        );
        assert!(reader.line.is_empty());
        assert!(!reader.dropped);
        assert_eq!(reader.tokens, 1);
    }

    #[test]
    fn wall_clock_is_sampled_only_for_emitted_records() {
        let (fd, _writer) = rustix::pipe::pipe().unwrap();
        let mut reader = LogReader::new(fd, 0, LogLevel::Info, 0);
        let mut logs = Logs::new();
        let mut wall = None;

        consume_log_bytes_with_wall_ms(&mut logs, &mut reader, b"fragment", 1, &mut wall);
        assert_eq!(wall, None);
        consume_log_bytes_with_wall_ms(&mut logs, &mut reader, b"\n", 2, &mut wall);
        assert!(wall.is_some());
        assert_eq!(logs.snapshot().unwrap().records.len(), 1);

        reader.tokens = 0;
        wall = None;
        consume_log_bytes_with_wall_ms(&mut logs, &mut reader, b"discarded\n", 3, &mut wall);
        assert_eq!(wall, None);
        finish_log_stream_with_wall_ms(&mut logs, &mut reader, 3, &mut wall);
        assert_eq!(wall, None);
    }

    #[test]
    fn records_from_one_log_read_share_its_wall_clock_sample() {
        let (fd, _writer) = rustix::pipe::pipe().unwrap();
        let mut reader = LogReader::new(fd, 0, LogLevel::Info, 0);
        reader.tokens = 2;
        let mut logs = Logs::new();

        consume_log_bytes_with_wall_ms(
            &mut logs,
            &mut reader,
            b"first\nsecond\nthird\n",
            9,
            &mut Some(1234),
        );

        let snapshot = logs.snapshot().unwrap();
        assert_eq!(snapshot.records.len(), 3);
        assert!(snapshot.records.iter().all(|record| record.wall_ms == 1234));
    }

    #[test]
    fn valid_partial_service_log_line_is_kept_when_stream_closes() {
        let (fd, _writer) = rustix::pipe::pipe().unwrap();
        let mut reader = LogReader::new(fd, 0, LogLevel::Error, 0);
        reader.line.extend_from_slice(b"complete before eof");
        let mut logs = Logs::new();

        finish_log_stream_with_wall_ms(&mut logs, &mut reader, 9, &mut Some(9));

        let record = logs.snapshot().unwrap().records.pop().unwrap();
        assert_eq!(record.level, 1);
        assert_eq!(record.text, "complete before eof");
        assert!(reader.line.is_empty());
    }

    #[test]
    fn overlong_partial_service_log_line_is_dropped_when_stream_closes() {
        let (fd, _writer) = rustix::pipe::pipe().unwrap();
        let mut reader = LogReader::new(fd, 0, LogLevel::Info, 0);
        reader.tokens = 2;
        let mut logs = Logs::new();
        let oversized = vec![b'x'; MAX_LINE + 1];

        consume_log_bytes_with_wall_ms(&mut logs, &mut reader, &oversized, 11, &mut Some(11));
        finish_log_stream_with_wall_ms(&mut logs, &mut reader, 11, &mut Some(11));

        let record = logs.snapshot().unwrap().records.pop().unwrap();
        assert_eq!(record.level, 2);
        assert_eq!(
            record.text,
            "service log line dropped (oversized or rate limited)"
        );
        assert!(reader.line.is_empty());
        assert!(!reader.dropped);
    }

    #[test]
    fn handed_off_process_keeps_its_process_group_ownership() {
        let (pidfd, _peer) = rustix::pipe::pipe().unwrap();
        let pid = Pid::from_raw(2).unwrap();
        let foreground = Process::from_handoff(pid, 0, pidfd, None, ProcessTokens::default(), true);
        assert!(foreground.isolated_group);

        let (pidfd, _peer) = rustix::pipe::pipe().unwrap();
        let daemon = Process::from_handoff(pid, 0, pidfd, None, ProcessTokens::default(), false);
        assert!(!daemon.isolated_group);
    }

    #[test]
    fn process_source_tokens_are_inline_bounded_and_retainable() {
        let mut tokens = ProcessTokens::default();
        assert!(tokens.try_push(11));
        assert!(tokens.try_push(12));
        assert!(tokens.try_push(13));
        assert!(tokens.try_push(14));
        assert!(!tokens.try_push(15));
        tokens.retain(|token| *token % 2 == 0);
        assert_eq!(&*tokens, [12, 14]);
        assert!(tokens.try_push(16));
        assert_eq!(&*tokens, [12, 14, 16]);
        assert!(!tokens.try_push(0));
        assert_eq!(std::mem::size_of::<ProcessTokens>(), 32);
    }

    #[test]
    fn cpu_affinity_conversion_visits_the_full_validated_mask() {
        let mut mask = [0; 16];
        for cpu in [0, 2, 63, 64, 127, 512, 1023] {
            mask[cpu / 64] |= 1u64 << (cpu % 64);
        }
        let set = cpu_set_from_mask(&mask).unwrap();
        for cpu in 0..1024 {
            let actual = set.is_set(cpu);
            assert_eq!(actual, mask[cpu / 64] & (1u64 << (cpu % 64)) != 0);
        }
    }

    #[test]
    fn supplementary_group_validation_rejects_invalid_cached_values() {
        let too_many = vec![1; crate::config::MAX_SUPPLEMENTARY_GROUPS + 1];
        assert_eq!(
            validate_supplementary_groups(&too_many).unwrap_err().kind(),
            std::io::ErrorKind::InvalidInput
        );
        assert_eq!(
            validate_supplementary_groups(&[u32::MAX])
                .unwrap_err()
                .kind(),
            std::io::ErrorKind::InvalidInput
        );
    }
}
