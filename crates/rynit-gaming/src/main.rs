use rustix::event::epoll::{self, CreateFlags, EventData, EventFlags};
use rustix::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd};
use rustix::net::{self, SocketFlags};
use rustix::process::{self, Pid, PidfdFlags, Signal, WaitOptions};
use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::mem::MaybeUninit;
use std::os::unix::fs::{DirBuilderExt, FileExt, MetadataExt, OpenOptionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

struct BrokerGroup {
    delegation: rynit::cgroup::GamingDelegation,
    exited: bool,
    pid_token: u64,
    cgroup_token: u64,
}

enum BrokerSource {
    Pidfd(u64),
    Cgroup(u64),
    Recovered(PathBuf, File),
    Client(PendingClient),
}

struct PendingClient {
    stream: std::os::unix::net::UnixStream,
    peer: rustix::net::UCred,
    peer_pidfd: OwnedFd,
    request: RequestReader,
    deadline: Instant,
}

struct BrokerRequest {
    stream: std::os::unix::net::UnixStream,
    peer: rustix::net::UCred,
    peer_pidfd: OwnedFd,
    cpuset: bool,
}

#[derive(Default)]
struct RequestReader {
    bytes: [u8; 24],
    length: usize,
}

#[derive(Debug, PartialEq, Eq)]
enum RequestProgress {
    Pending,
    Invalid,
    Valid(bool),
}

fn delegation_name(name: &str) -> bool {
    let mut fields = name.split('-');
    if fields.next() != Some("gaming") {
        return false;
    }
    for max in [u32::MAX as u64, i32::MAX as u64, u64::MAX] {
        let Some(field) = fields.next() else {
            return false;
        };
        if field.starts_with('0')
            || !field.bytes().all(|b| b.is_ascii_digit())
            || !field.parse::<u64>().is_ok_and(|n| n <= max)
        {
            return false;
        }
    }
    fields.next().is_some_and(|nonce| {
        !nonce.is_empty()
            && nonce.len() <= 32
            && nonce
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    }) && fields.next().is_none()
}

fn recover_delegations(
    poll: &OwnedFd,
    next: &mut u64,
    sources: &mut std::collections::HashMap<u64, BrokerSource>,
) -> io::Result<()> {
    // Only the broker can create immediate children here. Never signal a PID
    // parsed from an old name, since the launcher may have exited long ago.
    for entry in fs::read_dir("/sys/fs/cgroup/rynit")? {
        let entry = entry?;
        if !entry.file_name().to_str().is_some_and(delegation_name) || !entry.file_type()?.is_dir()
        {
            continue;
        }
        let path = entry.path();
        let events = File::open(path.join("cgroup.events"))?;
        let token = take_token(next)?;
        epoll::add(poll, &events, EventData::new_u64(token), EventFlags::PRI)?;
        // Register before sampling to cover an exit during discovery.
        if cgroup_populated(&events)? {
            if sources.len() >= 64 {
                return Err(io::Error::other("too many recovered gaming groups"));
            }
            sources.insert(token, BrokerSource::Recovered(path, events));
        } else {
            rynit::cgroup::remove_empty_cgroup_tree(&path, 0, &mut 0)?;
        }
    }
    Ok(())
}

fn run_broker() -> io::Result<u8> {
    if process::geteuid().as_raw() != 0 || std::process::id() == 1 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "gaming broker must run as a root service outside PID 1",
        ));
    }
    let manifest = std::env::var("RYNIT_LISTEN_FDS").map_err(io::Error::other)?;
    let raw_fd = manifest
        .split(',')
        .find_map(|entry| {
            let (name, fd) = entry.split_once('=')?;
            (name == "gaming-control.socket")
                .then(|| fd.parse::<i32>().ok())
                .flatten()
        })
        .filter(|fd| *fd >= 3)
        .ok_or_else(|| io::Error::other("gaming-control.socket listener was not inherited"))?;
    // SAFETY: Rynit passes this live listening descriptor through exec and names it in the
    // validated RYNIT_LISTEN_FDS manifest. This process takes ownership of the descriptor.
    let listener = unsafe { OwnedFd::from_raw_fd(raw_fd) };
    let poll = epoll::create(CreateFlags::CLOEXEC)?;
    let (signals, _) = signal_fd()?;
    epoll::add(&poll, &listener, EventData::new_u64(0), EventFlags::IN)?;
    epoll::add(
        &poll,
        &signals,
        EventData::new_u64(u64::MAX),
        EventFlags::IN,
    )?;
    let mut sources = std::collections::HashMap::new();
    let mut groups: std::collections::HashMap<u64, BrokerGroup> = std::collections::HashMap::new();
    let mut next_token = 1u64;
    recover_delegations(&poll, &mut next_token, &mut sources)?;
    let mut shutting_down = false;
    let mut events = Vec::with_capacity(64);
    loop {
        // An automatic restart may have only empty groups and no client.
        let timeout = if sources.is_empty() {
            Some(Duration::ZERO)
        } else {
            next_client_timeout(&sources, Instant::now())
        }
        .map(|duration| rustix::time::Timespec::try_from(duration).map_err(io::Error::other))
        .transpose()?;
        match epoll::wait(
            &poll,
            rustix::buffer::spare_capacity(&mut events),
            timeout.as_ref(),
        ) {
            Ok(_) => {}
            Err(rustix::io::Errno::INTR) => continue,
            Err(error) => return Err(error.into()),
        }
        for event in events.drain(..) {
            let token = event.data.u64();
            if token == u64::MAX {
                let mut record = [0; std::mem::size_of::<libc::signalfd_siginfo>()];
                if rustix::io::read(&signals, &mut record[..]) == Ok(record.len()) {
                    let signal = u32::from_ne_bytes(record[..4].try_into().unwrap());
                    if broker_signal_requests_shutdown(signal) {
                        shutting_down = true;
                        let _ = epoll::delete(&poll, &listener);
                        for source in sources.values() {
                            if let BrokerSource::Recovered(path, _) = source {
                                let _ = fs::write(path.join("cgroup.kill"), b"1");
                            }
                        }
                        for group in groups.values() {
                            let _ = fs::write(group.delegation.path.join("cgroup.kill"), b"1");
                        }
                    }
                }
                continue;
            }
            if token == 0 {
                // The event may have been queued in the same epoll batch as a stop signal.
                // Once shutdown begins, never admit another game into cgroups being drained.
                if !broker_accepts_connections(shutting_down) {
                    continue;
                }
                for _ in 0..1 {
                    let fd = match net::accept_with(
                        &listener,
                        SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
                    ) {
                        Ok(fd) => fd,
                        Err(rustix::io::Errno::AGAIN) => break,
                        Err(error) => return Err(error.into()),
                    };
                    let Ok(peer) = net::sockopt::socket_peercred(&fd) else {
                        eprintln!("rynit-gaming: cannot authenticate broker client");
                        continue;
                    };
                    let peer_pidfd = match socket_peer_pidfd(fd.as_raw_fd()) {
                        Ok(pidfd) => pidfd,
                        Err(error) => {
                            let mut stream = std::os::unix::net::UnixStream::from(fd);
                            write_broker_response(
                                &mut stream,
                                1,
                                &format!(
                                    "gaming launch refused: kernel did not provide a race-free peer pidfd: {error}\n"
                                ),
                            );
                            continue;
                        }
                    };
                    if peer.uid.as_raw() == 0
                        || peer.pid.as_raw_pid() <= 1
                        || pending_client_count(&sources) >= 32
                    {
                        let mut stream = std::os::unix::net::UnixStream::from(fd);
                        write_broker_response(&mut stream, 1, "gaming authorization denied\n");
                        continue;
                    }
                    let stream = std::os::unix::net::UnixStream::from(fd);
                    let token = take_token(&mut next_token)?;
                    epoll::add(
                        &poll,
                        stream.as_fd(),
                        EventData::new_u64(token),
                        EventFlags::IN,
                    )?;
                    sources.insert(
                        token,
                        BrokerSource::Client(PendingClient {
                            stream,
                            peer,
                            peer_pidfd,
                            request: RequestReader::default(),
                            deadline: Instant::now() + Duration::from_millis(500),
                        }),
                    );
                }
                continue;
            }
            let Some(source) = sources.remove(&token) else {
                continue;
            };
            match source {
                BrokerSource::Recovered(path, events) => {
                    if cgroup_populated(&events)? {
                        sources.insert(token, BrokerSource::Recovered(path, events));
                    } else {
                        rynit::cgroup::remove_empty_cgroup_tree(&path, 0, &mut 0)?;
                    }
                }
                BrokerSource::Pidfd(id) => {
                    if let Some(group) = groups.get_mut(&id) {
                        group.exited = true;
                        let _ = epoll::delete(&poll, &group.delegation.pidfd);
                    }
                    sources.insert(token, BrokerSource::Pidfd(id));
                    cleanup_group(id, &poll, &mut groups, &mut sources);
                }
                BrokerSource::Cgroup(id) => {
                    sources.insert(token, BrokerSource::Cgroup(id));
                    cleanup_group(id, &poll, &mut groups, &mut sources);
                }
                BrokerSource::Client(mut client) => {
                    if shutting_down || Instant::now() >= client.deadline {
                        let _ = epoll::delete(&poll, client.stream.as_fd());
                        continue;
                    }
                    match client.request.read(&mut client.stream)? {
                        RequestProgress::Pending => {
                            sources.insert(token, BrokerSource::Client(client));
                        }
                        RequestProgress::Invalid => {
                            let _ = epoll::delete(&poll, client.stream.as_fd());
                            write_broker_response(
                                &mut client.stream,
                                2,
                                "invalid gaming broker request\n",
                            );
                        }
                        RequestProgress::Valid(cpuset) => {
                            let _ = epoll::delete(&poll, client.stream.as_fd());
                            handle_broker_request(
                                BrokerRequest {
                                    stream: client.stream,
                                    peer: client.peer,
                                    peer_pidfd: client.peer_pidfd,
                                    cpuset,
                                },
                                &poll,
                                &mut next_token,
                                &mut groups,
                                &mut sources,
                            )?;
                        }
                    }
                }
            }
        }
        expire_pending_clients(Instant::now(), &poll, &mut sources);
        if shutting_down {
            discard_pending_clients(&poll, &mut sources);
        }
        if groups.is_empty() && sources.is_empty() {
            return Ok(0);
        }
    }
}

fn socket_peer_pidfd(fd: std::os::fd::RawFd) -> io::Result<OwnedFd> {
    let mut raw = std::mem::MaybeUninit::<libc::c_int>::uninit();
    let mut length = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
    // SAFETY: the accepted Unix socket is open, both output pointers refer to
    // writable stack storage of the sizes described to getsockopt, and the
    // kernel returns a new owned pidfd when SO_PEERPIDFD succeeds.
    let result = unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_PEERPIDFD,
            raw.as_mut_ptr().cast(),
            &mut length,
        )
    };
    if result < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a successful SO_PEERPIDFD call initialized the returned fd.
    let raw = unsafe { raw.assume_init() };
    if raw < 0 {
        return Err(io::Error::other("kernel returned an invalid peer pidfd"));
    }
    // SAFETY: SO_PEERPIDFD returned a fresh descriptor owned by this process.
    let pidfd = unsafe { OwnedFd::from_raw_fd(raw) };
    if length != std::mem::size_of::<libc::c_int>() as libc::socklen_t {
        return Err(io::Error::other("kernel returned a malformed peer pidfd"));
    }
    Ok(pidfd)
}

fn broker_signal_requests_shutdown(signal: u32) -> bool {
    matches!(
        signal,
        value if value == libc::SIGTERM as u32
            || value == libc::SIGINT as u32
            || value == libc::SIGHUP as u32
    )
}

fn broker_accepts_connections(shutting_down: bool) -> bool {
    !shutting_down
}

fn pending_client_count(sources: &std::collections::HashMap<u64, BrokerSource>) -> usize {
    sources
        .values()
        .filter(|source| matches!(source, BrokerSource::Client(_)))
        .count()
}

fn next_client_timeout(
    sources: &std::collections::HashMap<u64, BrokerSource>,
    now: Instant,
) -> Option<Duration> {
    sources
        .values()
        .filter_map(|source| match source {
            BrokerSource::Client(client) => Some(client.deadline.saturating_duration_since(now)),
            BrokerSource::Pidfd(_) | BrokerSource::Cgroup(_) | BrokerSource::Recovered(..) => None,
        })
        .min()
}

fn expire_pending_clients(
    now: Instant,
    poll: &OwnedFd,
    sources: &mut std::collections::HashMap<u64, BrokerSource>,
) {
    let mut expired = [0u64; 32];
    let mut length = 0;
    for (&token, source) in sources.iter() {
        if matches!(source, BrokerSource::Client(client) if client.deadline <= now) {
            expired[length] = token;
            length += 1;
        }
    }
    for token in &expired[..length] {
        if let Some(BrokerSource::Client(client)) = sources.remove(token) {
            let _ = epoll::delete(poll, client.stream.as_fd());
        }
    }
}

fn discard_pending_clients(
    poll: &OwnedFd,
    sources: &mut std::collections::HashMap<u64, BrokerSource>,
) {
    let mut pending = [0u64; 32];
    let mut length = 0;
    for (&token, source) in sources.iter() {
        if matches!(source, BrokerSource::Client(_)) {
            pending[length] = token;
            length += 1;
        }
    }
    for token in &pending[..length] {
        if let Some(BrokerSource::Client(client)) = sources.remove(token) {
            let _ = epoll::delete(poll, client.stream.as_fd());
        }
    }
}

fn handle_broker_request(
    request: BrokerRequest,
    poll: &OwnedFd,
    next_token: &mut u64,
    groups: &mut std::collections::HashMap<u64, BrokerGroup>,
    sources: &mut std::collections::HashMap<u64, BrokerSource>,
) -> io::Result<()> {
    let BrokerRequest {
        mut stream,
        peer,
        peer_pidfd,
        cpuset,
    } = request;
    if groups.len()
        + sources
            .values()
            .filter(|s| matches!(s, BrokerSource::Recovered(..)))
            .count()
        >= 64
    {
        write_broker_response(&mut stream, 1, "too many active gaming launches\n");
        return Ok(());
    }
    let id = take_token(next_token)?;
    let root = Path::new("/sys/fs/cgroup/rynit");
    match rynit::cgroup::delegate_gaming(root, peer.pid, peer_pidfd, peer.uid, peer.gid, id, cpuset)
    {
        Ok(delegation) => {
            let pid_token = take_token(next_token)?;
            let cgroup_token = take_token(next_token)?;
            epoll::add(
                poll,
                &delegation.pidfd,
                EventData::new_u64(pid_token),
                EventFlags::IN,
            )?;
            epoll::add(
                poll,
                &delegation.events,
                EventData::new_u64(cgroup_token),
                // cgroup.events is always readable. Subscribe only to changes.
                EventFlags::PRI,
            )?;
            sources.insert(pid_token, BrokerSource::Pidfd(id));
            sources.insert(cgroup_token, BrokerSource::Cgroup(id));
            let path = delegation.path.clone();
            groups.insert(
                id,
                BrokerGroup {
                    delegation,
                    exited: false,
                    pid_token,
                    cgroup_token,
                },
            );
            write_broker_response(&mut stream, 0, &format!("{}\n", path.display()));
        }
        Err(error) => {
            eprintln!("rynit-gaming: delegation failed: {error}");
            write_broker_response(&mut stream, 1, &format!("{error}\n"));
        }
    }
    Ok(())
}

impl RequestReader {
    fn read(&mut self, stream: &mut std::os::unix::net::UnixStream) -> io::Result<RequestProgress> {
        loop {
            if self.length == self.bytes.len() {
                return Ok(RequestProgress::Invalid);
            }
            match stream.read(&mut self.bytes[self.length..]) {
                Ok(0) => return Ok(RequestProgress::Invalid),
                Ok(length) => {
                    self.length += length;
                    let request = &self.bytes[..self.length];
                    if request.iter().filter(|byte| **byte == b'\n').count() >= 2 {
                        return Ok(match request {
                            b"R1\nenter\n" => RequestProgress::Valid(false),
                            b"R1\nenter-cpuset\n" => RequestProgress::Valid(true),
                            _ => RequestProgress::Invalid,
                        });
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    return Ok(RequestProgress::Pending);
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::UnexpectedEof
                            | io::ErrorKind::ConnectionReset
                            | io::ErrorKind::BrokenPipe
                    ) =>
                {
                    return Ok(RequestProgress::Invalid);
                }
                Err(error) => return Err(error),
            }
        }
    }
}

fn write_broker_response(stream: &mut std::os::unix::net::UnixStream, code: u8, body: &str) {
    let _ = stream.write_all(format!("R1\n{code}\n{body}").as_bytes());
}

fn take_token(next: &mut u64) -> io::Result<u64> {
    let token = *next;
    *next = next
        .checked_add(1)
        .ok_or_else(|| io::Error::other("gaming broker token space exhausted"))?;
    Ok(token)
}

fn cleanup_group(
    id: u64,
    poll: &OwnedFd,
    groups: &mut std::collections::HashMap<u64, BrokerGroup>,
    sources: &mut std::collections::HashMap<u64, BrokerSource>,
) {
    let Some(group) = groups.get(&id) else { return };
    // Reading acknowledges a pending change even while the launcher lives.
    // Short-circuiting on exited first would leave epoll continuously ready.
    if cgroup_populated(&group.delegation.events).unwrap_or(true) || !group.exited {
        return;
    }
    let Some(group) = groups.remove(&id) else {
        return;
    };
    let _ = epoll::delete(poll, &group.delegation.pidfd);
    let _ = epoll::delete(poll, &group.delegation.events);
    sources.remove(&group.pid_token);
    sources.remove(&group.cgroup_token);
    let path = group.delegation.path.clone();
    drop(group);
    let mut count = 0;
    if let Err(error) = rynit::cgroup::remove_empty_cgroup_tree(&path, 0, &mut count) {
        eprintln!("rynit-gaming: delegated cgroup cleanup failed: {error}");
    }
}

fn cgroup_populated(events: &File) -> io::Result<bool> {
    let mut buffer = [MaybeUninit::uninit(); 256];
    let (buffer, _) = rustix::io::pread(events, &mut buffer[..], 0)?;
    let text = std::str::from_utf8(buffer).map_err(io::Error::other)?;
    text.lines()
        .find_map(|line| match line {
            "populated 0" => Some(false),
            "populated 1" => Some(true),
            _ => None,
        })
        .ok_or_else(|| io::Error::other("missing gaming cgroup populated state"))
}

#[derive(Clone, Copy, Default)]
enum Profile {
    #[default]
    Balanced,
    Performance,
    Latency,
}

impl Profile {
    fn parse(value: &str) -> io::Result<Self> {
        match value {
            "balanced" => Ok(Self::Balanced),
            "performance" => Ok(Self::Performance),
            "latency" => Ok(Self::Latency),
            _ => Err(io::Error::other(
                "expected balanced, performance, or latency",
            )),
        }
    }
    fn settings(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Balanced => ("balanced", "100", "100"),
            Self::Performance => ("performance", "300", "200"),
            Self::Latency => ("latency", "600", "300"),
        }
    }

    fn memory_low(self, total_bytes: u64, page_size: u64) -> u64 {
        let (divisor, cap) = match self {
            Self::Balanced => return 0,
            Self::Performance => (32, 256 * MEBIBYTE),
            Self::Latency => (16, 512 * MEBIBYTE),
        };
        let page_size = page_size.max(1);
        let requested = (total_bytes / divisor).min(cap);
        requested / page_size * page_size
    }
}

const MEBIBYTE: u64 = 1024 * 1024;
const CPU_WORDS: usize = 16;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct CpuMask([u64; CPU_WORDS]);

impl CpuMask {
    fn parse(value: &str) -> io::Result<Self> {
        let mut mask = Self::default();
        for item in value.split(',') {
            let (first, last) = match item.split_once('-') {
                Some((first, last)) if !last.contains('-') => (first, last),
                Some(_) => return Err(io::Error::other("invalid CPU range")),
                None => (item, item),
            };
            let first = first
                .parse::<usize>()
                .map_err(|_| io::Error::other("CPU list must contain nonnegative CPU IDs"))?;
            let last = last
                .parse::<usize>()
                .map_err(|_| io::Error::other("CPU list must contain nonnegative CPU IDs"))?;
            if first > last || last >= CPU_WORDS * u64::BITS as usize {
                return Err(io::Error::other("CPU range is reversed or out of bounds"));
            }
            for cpu in first..=last {
                let bit = 1u64 << (cpu % u64::BITS as usize);
                let word = &mut mask.0[cpu / u64::BITS as usize];
                if *word & bit != 0 {
                    return Err(io::Error::other("CPU list contains duplicates"));
                }
                *word |= bit;
            }
        }
        if mask.0.iter().all(|word| *word == 0) {
            return Err(io::Error::other("CPU list must not be empty"));
        }
        Ok(mask)
    }

    fn contains(self, cpu: usize) -> bool {
        self.0
            .get(cpu / u64::BITS as usize)
            .is_some_and(|word| word & (1u64 << (cpu % u64::BITS as usize)) != 0)
    }

    fn insert(&mut self, cpu: usize) {
        self.0[cpu / u64::BITS as usize] |= 1u64 << (cpu % u64::BITS as usize);
    }

    fn intersects(self, other: Self) -> bool {
        self.0
            .iter()
            .zip(other.0)
            .any(|(left, right)| left & right != 0)
    }

    fn format(self) -> String {
        let cpus: Vec<_> = (0..CPU_WORDS * u64::BITS as usize)
            .filter(|cpu| self.contains(*cpu))
            .collect();
        let mut output = String::new();
        let mut index = 0;
        while index < cpus.len() {
            let first = cpus[index];
            let mut last = first;
            while index + 1 < cpus.len() && cpus[index + 1] == last + 1 {
                index += 1;
                last = cpus[index];
            }
            if !output.is_empty() {
                output.push(',');
            }
            if first == last {
                output.push_str(&first.to_string());
            } else {
                output.push_str(&format!("{first}-{last}"));
            }
            index += 1;
        }
        output
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CpuSelection {
    Explicit(CpuMask),
    PhysicalCores,
}

struct ProfileOptions {
    profile: Profile,
    game: Option<OsString>,
    memory_max: Option<u64>,
    cpus: Option<CpuSelection>,
}

impl CpuSelection {
    fn parse(value: &str) -> io::Result<Self> {
        if value == "physical-cores" {
            Ok(Self::PhysicalCores)
        } else {
            CpuMask::parse(value).map(Self::Explicit)
        }
    }

    fn format(self) -> String {
        match self {
            Self::Explicit(mask) => mask.format(),
            Self::PhysicalCores => "physical-cores".to_owned(),
        }
    }
}

#[derive(Default)]
struct Settings {
    enabled: bool,
    profile: Profile,
    memory_max: Option<u64>,
    cpus: Option<CpuSelection>,
}

#[derive(Clone, Copy, Default)]
struct GameProfile {
    profile: Profile,
    memory_max: Option<u64>,
    cpus: Option<CpuSelection>,
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code.into(),
        Err(err) => {
            eprintln!("rynit-gaming: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> io::Result<u8> {
    let mut args = std::env::args_os().skip(1);
    let action = args.next().unwrap_or_else(|| "status".into());
    let rest: Vec<_> = args.collect();
    if action == "--broker" {
        if !rest.is_empty() {
            return Err(io::Error::other("unexpected gaming broker arguments"));
        }
        return run_broker();
    }
    if action == "--cleanup-on-parent-exit" {
        let [fd, path] = rest.as_slice() else {
            return Err(io::Error::other("invalid internal cleanup arguments"));
        };
        let fd = fd
            .to_str()
            .and_then(|value| value.parse::<i32>().ok())
            .filter(|fd| *fd >= 3)
            .ok_or_else(|| io::Error::other("invalid inherited parent pidfd"))?;
        cleanup_after_parent_exit(fd, Path::new(path))?;
        return Ok(0);
    }
    if action == "--help" {
        println!(
            "Usage: rynctl gaming on|off|status\n       rynctl gaming profile PROFILE [--game ID] [--memory-max SIZE] [--cpus LIST|physical-cores]\n       rynctl gaming run [--game ID] [--gamemode] -- PROGRAM [ARGS...]\nSIZE accepts bytes or KiB/MiB/GiB (K/M/G); LIST is explicit CPU affinity such as 2-5,7 and must be allowed by the current session. physical-cores selects one allowed logical CPU per physical core from Linux thread-sibling topology at launch time. A hard memory limit is never set unless requested. Active runs require the enabled gaming-control.socket system unit. --gamemode composes the launch with Feral GameMode when installed."
        );
        return Ok(0);
    }
    if process::geteuid().as_raw() == 0 {
        return Err(io::Error::other("start games from an unprivileged session"));
    }
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")))
        .ok_or_else(|| io::Error::other("XDG_STATE_HOME or HOME is required"))?
        .join("rynit");
    let global = state.join("gaming.conf");
    let mut settings = load(&global)?;
    let profile_path = |id: &OsString| game_profile_path(&state, id);
    match (action.to_str(), rest.as_slice()) {
        (Some("status"), []) => {
            println!(
                "{} ({})",
                if settings.enabled {
                    "enabled"
                } else {
                    "disabled"
                },
                settings.profile.settings().0
            );
            if let Some(limit) = settings.memory_max {
                println!("Hard memory limit: {} bytes", limit);
            }
            if let Some(cpus) = settings.cpus {
                println!("CPU affinity: {}", cpus.format());
            }
            if settings.enabled {
                println!("Delegated subtree: allocated per launch by the system manager");
            }
        }
        (Some("on" | "off"), []) => {
            settings.enabled = action == "on";
            save_settings(&global, &settings)?;
        }
        (Some("profile"), profile_args) if !profile_args.is_empty() => {
            let ProfileOptions {
                profile,
                game,
                memory_max,
                cpus,
            } = parse_profile_args(profile_args)?;
            if let Some(id) = game {
                save_profile(
                    &profile_path(&id)?,
                    &GameProfile {
                        profile,
                        memory_max,
                        cpus,
                    },
                )?;
            } else {
                settings.profile = profile;
                settings.memory_max = memory_max;
                settings.cpus = cpus;
                save_settings(&global, &settings)?;
            }
        }
        (Some("run"), args) => {
            let parsed = parse_run_args(args)?;
            let mut profile_path_for_game = None;
            if let Some(id) = parsed.game.as_ref() {
                profile_path_for_game = Some(profile_path(id)?);
            }
            let mut launch_program = parsed.program.clone();
            let mut launch_args = parsed.args.to_vec();
            if parsed.gamemode {
                launch_program = find_executable(OsStr::new("gamemoderun"))
                    .ok_or_else(|| {
                        io::Error::new(
                            io::ErrorKind::NotFound,
                            "--gamemode requires Feral GameMode's gamemoderun in PATH",
                        )
                    })?
                    .into_os_string();
                launch_args.insert(0, parsed.program.clone());
            }
            if settings.enabled {
                let mut profile = GameProfile {
                    profile: settings.profile,
                    memory_max: settings.memory_max,
                    cpus: settings.cpus,
                };
                if let Some(path) = profile_path_for_game
                    && let Some(text) = read_state(&path)?
                {
                    profile = parse_profile(&text)?;
                }
                let delegated = rynit::ipc::gaming_enter(profile.cpus.is_some())?;
                return launch(&launch_program, &launch_args, profile, &delegated);
            }
            return Err(Command::new(&launch_program).args(&launch_args).exec());
        }
        _ => {
            return Err(io::Error::other(
                "expected on, off, status, profile or run (see --help)",
            ));
        }
    }
    Ok(0)
}

struct ParsedRun<'a> {
    game: Option<OsString>,
    gamemode: bool,
    program: &'a OsString,
    args: &'a [OsString],
}

fn parse_run_args(args: &[OsString]) -> io::Result<ParsedRun<'_>> {
    let usage = "expected run [--game ID] [--gamemode] -- PROGRAM [ARGS...]";
    let separator = args
        .iter()
        .position(|argument| argument == "--")
        .ok_or_else(|| io::Error::other(usage))?;
    let mut game = None;
    let mut gamemode = false;
    let mut index = 0;
    while index < separator {
        match args[index].to_str() {
            Some("--game") if game.is_none() && index + 1 < separator => {
                game_profile_path(Path::new("/"), &args[index + 1])?;
                game = Some(args[index + 1].clone());
                index += 2;
            }
            Some("--gamemode") if !gamemode => {
                gamemode = true;
                index += 1;
            }
            _ => return Err(io::Error::other(usage)),
        }
    }
    let program = args
        .get(separator + 1)
        .filter(|program| !program.is_empty())
        .ok_or_else(|| io::Error::other(usage))?;
    Ok(ParsedRun {
        game,
        gamemode,
        program,
        args: &args[separator + 2..],
    })
}

fn find_executable(name: &OsStr) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|directory| directory.join(name))
        .find(|candidate| {
            candidate
                .metadata()
                .is_ok_and(|metadata| metadata.is_file() && metadata.mode() & 0o111 != 0)
        })
}

fn game_profile_path(dir: &Path, id: &OsString) -> io::Result<PathBuf> {
    let id = id.to_str().unwrap_or_default();
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(io::Error::other(
            "game ID must be 1–64 ASCII letters, digits, hyphens or underscores",
        ));
    }
    Ok(dir.join(format!("game-{id}.conf")))
}

fn read_state(path: &Path) -> io::Result<Option<String>> {
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err),
    };
    let meta = file.metadata()?;
    if !meta.is_file() || meta.uid() != process::geteuid().as_raw() || meta.mode() & 0o077 != 0 {
        return Err(io::Error::other("unsafe gaming state file"));
    }
    let mut text = String::new();
    file.take(4097).read_to_string(&mut text)?;
    if text.len() > 4096 {
        return Err(io::Error::other("gaming state exceeds 4096 bytes"));
    }
    Ok(Some(text))
}

fn load(path: &Path) -> io::Result<Settings> {
    let Some(text) = read_state(path)? else {
        return Ok(Settings::default());
    };
    let mut fields = text.split_ascii_whitespace();
    let active = fields
        .next()
        .ok_or_else(|| io::Error::other("invalid gaming state"))?;
    let profile = fields
        .next()
        .ok_or_else(|| io::Error::other("invalid gaming state"))?;
    let enabled = match active {
        "on" => true,
        "off" => false,
        _ => return Err(io::Error::other("invalid gaming state")),
    };
    let profile = parse_profile_fields(profile, fields)?;
    Ok(Settings {
        enabled,
        profile: profile.profile,
        memory_max: profile.memory_max,
        cpus: profile.cpus,
    })
}

fn save_settings(path: &Path, settings: &Settings) -> io::Result<()> {
    let enabled = if settings.enabled { "on" } else { "off" };
    let profile = GameProfile {
        profile: settings.profile,
        memory_max: settings.memory_max,
        cpus: settings.cpus,
    };
    save(path, &format!("{enabled} {}", profile_text(profile)))
}

fn save_profile(path: &Path, profile: &GameProfile) -> io::Result<()> {
    save(path, &profile_text(*profile))
}

fn profile_text(profile: GameProfile) -> String {
    let mut text = profile.profile.settings().0.to_owned();
    if let Some(limit) = profile.memory_max {
        text.push_str(&format!(" max={limit}"));
    }
    if let Some(cpus) = profile.cpus {
        text.push_str(&format!(" cpus={}", cpus.format()));
    }
    text
}

fn parse_profile(text: &str) -> io::Result<GameProfile> {
    let mut fields = text.split_ascii_whitespace();
    let profile = fields
        .next()
        .ok_or_else(|| io::Error::other("invalid gaming profile"))?;
    parse_profile_fields(profile, fields)
}

fn parse_profile_fields<'a>(
    profile: &str,
    fields: impl Iterator<Item = &'a str>,
) -> io::Result<GameProfile> {
    let mut result = GameProfile {
        profile: Profile::parse(profile)?,
        memory_max: None,
        cpus: None,
    };
    for option in fields {
        if let Some(value) = option.strip_prefix("max=") {
            if result
                .memory_max
                .replace(parse_memory_size(value)?)
                .is_some()
            {
                return Err(io::Error::other("duplicate memory limit"));
            }
        } else if let Some(value) = option.strip_prefix("cpus=") {
            if result.cpus.replace(CpuSelection::parse(value)?).is_some() {
                return Err(io::Error::other("duplicate CPU affinity"));
            }
        } else {
            return Err(io::Error::other("invalid gaming profile option"));
        }
    }
    Ok(result)
}

fn parse_profile_args(args: &[OsString]) -> io::Result<ProfileOptions> {
    let profile = args
        .first()
        .and_then(|value| value.to_str())
        .ok_or_else(|| io::Error::other("missing profile name"))?;
    let profile = Profile::parse(profile)?;
    let mut game = None;
    let mut memory_max = None;
    let mut saw_memory_max = false;
    let mut cpus = None;
    let mut saw_cpus = false;
    let mut index = 1;
    while index < args.len() {
        let option = args[index]
            .to_str()
            .ok_or_else(|| io::Error::other("gaming profile options must be UTF-8"))?;
        if option == "--game" {
            index += 1;
            let id = args
                .get(index)
                .ok_or_else(|| io::Error::other("--game requires an ID"))?
                .clone();
            game_profile_path(Path::new("/"), &id)?;
            if game.replace(id).is_some() {
                return Err(io::Error::other("--game may only be specified once"));
            }
        } else if option == "--memory-max" {
            index += 1;
            let value = args
                .get(index)
                .and_then(|value| value.to_str())
                .ok_or_else(|| io::Error::other("--memory-max requires a size"))?;
            if saw_memory_max {
                return Err(io::Error::other("--memory-max may only be specified once"));
            }
            saw_memory_max = true;
            if value != "none" {
                memory_max = Some(parse_memory_size(value)?);
            }
        } else if let Some(value) = option.strip_prefix("--memory-max=") {
            if saw_memory_max {
                return Err(io::Error::other("--memory-max may only be specified once"));
            }
            saw_memory_max = true;
            if value != "none" {
                memory_max = Some(parse_memory_size(value)?);
            }
        } else if option == "--cpus" {
            index += 1;
            let value = args
                .get(index)
                .and_then(|value| value.to_str())
                .ok_or_else(|| io::Error::other("--cpus requires a CPU list"))?;
            if saw_cpus {
                return Err(io::Error::other("--cpus may only be specified once"));
            }
            saw_cpus = true;
            if value != "none" {
                cpus = Some(CpuSelection::parse(value)?);
            }
        } else if let Some(value) = option.strip_prefix("--cpus=") {
            if saw_cpus {
                return Err(io::Error::other("--cpus may only be specified once"));
            }
            saw_cpus = true;
            if value != "none" {
                cpus = Some(CpuSelection::parse(value)?);
            }
        } else {
            return Err(io::Error::other(format!(
                "unknown gaming profile option {option}"
            )));
        }
        index += 1;
    }
    Ok(ProfileOptions {
        profile,
        game,
        memory_max,
        cpus,
    })
}

fn parse_memory_size(value: &str) -> io::Result<u64> {
    let split = value
        .bytes()
        .position(|byte| !byte.is_ascii_digit())
        .unwrap_or(value.len());
    let (digits, suffix) = value.split_at(split);
    let number = digits
        .parse::<u64>()
        .ok()
        .filter(|value| *value > 0)
        .ok_or_else(|| io::Error::other("memory limit must be a positive integer size"))?;
    let multiplier = match suffix.to_ascii_lowercase().as_str() {
        "" | "b" => 1,
        "k" | "kib" => 1024,
        "m" | "mib" => 1024 * 1024,
        "g" | "gib" => 1024 * 1024 * 1024,
        _ => {
            return Err(io::Error::other(
                "memory limit suffix must be B, K, M, or G",
            ));
        }
    };
    number
        .checked_mul(multiplier)
        .ok_or_else(|| io::Error::other("memory limit is too large"))
}

fn save(path: &Path, text: &str) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::other("missing state directory"))?;
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(dir)?;
    let meta = fs::symlink_metadata(dir)?;
    if !meta.is_dir() || meta.uid() != process::geteuid().as_raw() || meta.mode() & 0o022 != 0 {
        return Err(io::Error::other("unsafe gaming state directory"));
    }
    let staging = path.with_extension(format!("tmp.{}", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&staging)?;
    let result = (|| {
        writeln!(file, "{text}")?;
        file.sync_all()?;
        fs::rename(&staging, path)?;
        File::open(dir)?.sync_all()
    })();
    if result.is_err() {
        let _ = fs::remove_file(staging);
    }
    result
}

struct Group(PathBuf);
impl Drop for Group {
    fn drop(&mut self) {
        let _ = fs::remove_dir(&self.0);
    }
}

fn cgroup(profile: GameProfile, delegated: &Path) -> io::Result<Group> {
    let path = fs::canonicalize(delegated)?;
    let root = Path::new("/sys/fs/cgroup");
    if path == root || !path.starts_with(root) || !path.join("cgroup.controllers").is_file() {
        return Err(io::Error::other(
            "expected a delegated cgroup v2 subtree below /sys/fs/cgroup",
        ));
    }
    if fs::metadata(&path)?.uid() != process::geteuid().as_raw() {
        return Err(io::Error::other(
            "delegated cgroup must be owned by the launcher user",
        ));
    }
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let path = path.join(format!("rynit-game-{}-{nonce:x}", std::process::id()));
    fs::create_dir(&path)?;
    let group = Group(path);
    configure_cgroup(
        &group.0,
        profile,
        memory_total_bytes()?,
        system_page_size()?,
    )?;
    Ok(group)
}

fn configure_cgroup(
    path: &Path,
    profile: GameProfile,
    total_memory: u64,
    page_size: u64,
) -> io::Result<()> {
    let (_, cpu, io) = profile.profile.settings();
    fs::write(path.join("cpu.weight"), cpu)?;
    if path.join("io.weight").exists() {
        fs::write(path.join("io.weight"), format!("default {io}"))?;
    }
    let memory_low = profile.profile.memory_low(total_memory, page_size);
    if memory_low != 0 {
        let protection = path.join("memory.low");
        if !protection.exists() {
            return Err(io::Error::other(
                "performance and latency profiles require delegated cgroup v2 memory controller",
            ));
        }
        fs::write(protection, memory_low.to_string())?;
    }
    if let Some(limit) = profile.memory_max {
        let hard_limit = path.join("memory.max");
        if !hard_limit.exists() {
            return Err(io::Error::other(
                "a configured hard memory limit requires the delegated cgroup v2 memory controller",
            ));
        }
        fs::write(hard_limit, limit.to_string())?;
    }
    if let Some(selection) = profile.cpus {
        let CpuSelection::Explicit(cpus) = selection else {
            return Err(io::Error::other(
                "CPU topology selection was not resolved before cgroup setup",
            ));
        };
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("gaming cgroup has no parent"))?;
        let memory_nodes = fs::read_to_string(parent.join("cpuset.mems.effective"))?;
        let memory_nodes = memory_nodes.trim();
        if memory_nodes.is_empty() {
            return Err(io::Error::other(
                "parent cgroup has no effective cpuset memory nodes",
            ));
        }
        fs::write(path.join("cpuset.mems"), memory_nodes)?;
        fs::write(path.join("cpuset.cpus"), cpus.format())?;
        let effective = fs::read_to_string(path.join("cpuset.cpus.effective"))?;
        if CpuMask::parse(effective.trim())? != cpus {
            return Err(io::Error::other(
                "kernel did not apply the full requested gaming CPU cpuset",
            ));
        }
    }
    Ok(())
}

fn memory_total_bytes() -> io::Result<u64> {
    let meminfo = fs::read_to_string("/proc/meminfo")?;
    let kilobytes = meminfo
        .lines()
        .find_map(|line| {
            let (key, value) = line.split_once(':')?;
            (key == "MemTotal")
                .then(|| value.split_ascii_whitespace().next()?.parse::<u64>().ok())
                .flatten()
        })
        .ok_or_else(|| io::Error::other("cannot read MemTotal from /proc/meminfo"))?;
    kilobytes
        .checked_mul(1024)
        .ok_or_else(|| io::Error::other("MemTotal is outside the supported range"))
}

fn system_page_size() -> io::Result<u64> {
    // SAFETY: sysconf reads a process-wide constant and does not dereference pointers.
    let size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    (size > 0)
        .then_some(size as u64)
        .ok_or_else(|| io::Error::other("cannot determine the kernel page size"))
}

fn launch(
    program: &OsString,
    args: &[OsString],
    mut profile: GameProfile,
    delegated: &Path,
) -> io::Result<u8> {
    if let Some(selection) = profile.cpus {
        let allowed = current_allowed_cpu_mask()?;
        let requested = match selection {
            CpuSelection::Explicit(mask) => mask,
            CpuSelection::PhysicalCores => {
                select_one_thread_per_core(Path::new("/sys/devices/system/cpu"), allowed)?
            }
        };
        validate_cpu_mask(requested, allowed)?;
        profile.cpus = Some(CpuSelection::Explicit(requested));
    }
    let group = cgroup(profile, delegated)?;
    // Keep an event-driven guardian outside the game cgroup. If this launcher
    // is killed before it can run Drop, the guardian kills and removes the
    // delegated game subtree after observing this process's pidfd become ready.
    let _guardian = spawn_cleanup_guardian(&group.0)?;
    let events = File::open(group.0.join("cgroup.events"))?;
    let membership = File::options()
        .write(true)
        .open(group.0.join("cgroup.procs"))?;
    let (signals, original) = signal_fd()?;
    process::set_child_subreaper(Pid::from_raw(1))?;
    let poll = epoll::create(CreateFlags::CLOEXEC)?;
    epoll::add(&poll, &signals, EventData::new_u64(0), EventFlags::IN)?;
    epoll::add(&poll, &events, EventData::new_u64(1), EventFlags::PRI)?;
    let raw = membership.as_raw_fd();
    let mut command = Command::new(program);
    command.args(args).env("RYNIT_GAMING_CGROUP", delegated);
    // SAFETY: membership remains open through spawn. The child performs two
    // syscalls with initialized stack data and immediately returns to exec.
    unsafe {
        command.pre_exec(move || {
            if libc::write(raw, b"0".as_ptr().cast(), 1) != 1
                || libc::sigprocmask(libc::SIG_SETMASK, &original, std::ptr::null_mut()) != 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = command.spawn()?;
    let child_pid = Pid::from_child(&child);
    let mut result = None;
    let mut ready = Vec::with_capacity(4);
    loop {
        while let Ok(Some((pid, status))) = process::wait(WaitOptions::NOHANG) {
            if pid == child_pid {
                result = Some(
                    status
                        .exit_status()
                        .unwrap_or_else(|| 128 + status.terminating_signal().unwrap_or(1))
                        as u8,
                );
            }
        }
        let mut contents = [0; 256];
        let n = events.read_at(&mut contents, 0)?;
        if let Some(result) = result
            && contents[..n]
                .split(|&ch| ch == b'\n')
                .any(|line| line == b"populated 0")
        {
            return Ok(result);
        }
        match epoll::wait(&poll, rustix::buffer::spare_capacity(&mut ready), None) {
            Err(rustix::io::Errno::INTR) => continue,
            Err(err) => return Err(err.into()),
            Ok(_) => {}
        }
        for event in ready.drain(..) {
            if event.data.u64() != 0 {
                continue;
            }
            let mut record = [0; std::mem::size_of::<libc::signalfd_siginfo>()];
            if rustix::io::read(&signals, &mut record[..]) == Ok(record.len())
                && u32::from_ne_bytes(record[..4].try_into().unwrap()) != libc::SIGCHLD as u32
            {
                // A cancellation affects only this launch, including detached
                // descendants. It never changes the parent subtree's settings.
                fs::write(group.0.join("cgroup.kill"), b"1")?;
            }
        }
    }
}

fn current_allowed_cpu_mask() -> io::Result<CpuMask> {
    // SAFETY: cpu_set_t is a plain kernel mask that sched_getaffinity initializes.
    let mut allowed: libc::cpu_set_t = unsafe { std::mem::zeroed() };
    // SAFETY: the pointer and size describe a writable cpu_set_t.
    if unsafe { libc::sched_getaffinity(0, std::mem::size_of_val(&allowed), &mut allowed) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let mut mask = CpuMask::default();
    for cpu in 0..CPU_WORDS * u64::BITS as usize {
        // SAFETY: allowed has been initialized by sched_getaffinity.
        if unsafe { libc::CPU_ISSET(cpu, &allowed) } {
            mask.insert(cpu);
        }
    }
    if mask.0.iter().all(|word| *word == 0) {
        return Err(io::Error::other("current session has no allowed CPUs"));
    }
    Ok(mask)
}

fn validate_cpu_mask(requested: CpuMask, allowed: CpuMask) -> io::Result<()> {
    if requested.0.iter().all(|word| *word == 0) {
        return Err(io::Error::other("CPU affinity list is empty"));
    }
    for cpu in 0..CPU_WORDS * u64::BITS as usize {
        if requested.contains(cpu) && !allowed.contains(cpu) {
            return Err(io::Error::other(format!(
                "CPU {cpu} is outside the current session's allowed affinity"
            )));
        }
    }
    Ok(())
}

fn select_one_thread_per_core(sysfs: &Path, allowed: CpuMask) -> io::Result<CpuMask> {
    let mut groups: Vec<CpuMask> = Vec::new();
    for cpu in 0..CPU_WORDS * u64::BITS as usize {
        if !allowed.contains(cpu) {
            continue;
        }
        let path = sysfs
            .join(format!("cpu{cpu}"))
            .join("topology/thread_siblings_list");
        let text = fs::read_to_string(&path).map_err(|error| {
            io::Error::new(
                error.kind(),
                format!("cannot read CPU topology at {}: {error}", path.display()),
            )
        })?;
        let siblings = CpuMask::parse(text.trim())?;
        if !siblings.contains(cpu) {
            return Err(io::Error::other(format!(
                "CPU {cpu} is missing from its thread_siblings_list"
            )));
        }
        for group in &groups {
            if group.intersects(siblings) && *group != siblings {
                return Err(io::Error::other(
                    "CPU thread sibling topology contains overlapping groups",
                ));
            }
        }
        if !groups.contains(&siblings) {
            groups.push(siblings);
        }
    }
    let mut selected = CpuMask::default();
    for siblings in groups {
        let representative = (0..CPU_WORDS * u64::BITS as usize)
            .find(|cpu| allowed.contains(*cpu) && siblings.contains(*cpu))
            .ok_or_else(|| io::Error::other("physical core has no allowed online CPU"))?;
        selected.insert(representative);
    }
    if selected.0.iter().all(|word| *word == 0) {
        return Err(io::Error::other(
            "no physical CPU cores are available for the gaming launch",
        ));
    }
    Ok(selected)
}

fn spawn_cleanup_guardian(cgroup: &Path) -> io::Result<std::process::Child> {
    let pid = Pid::from_raw(std::process::id() as i32)
        .ok_or_else(|| io::Error::other("current process ID is invalid"))?;
    let parent = process::pidfd_open(pid, PidfdFlags::empty())?;
    // F_DUPFD deliberately clears close-on-exec for this single child. The
    // original pidfd remains close-on-exec and is not inherited by the game.
    // SAFETY: fcntl duplicates a valid owned descriptor and does not retain pointers.
    let inherited = unsafe { libc::fcntl(parent.as_raw_fd(), libc::F_DUPFD, 3) };
    if inherited < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: F_DUPFD returned a new descriptor owned by this scope.
    let inherited = unsafe { OwnedFd::from_raw_fd(inherited) };
    let mut child = Command::new(std::env::current_exe()?)
        .arg("--cleanup-on-parent-exit")
        .arg(inherited.as_raw_fd().to_string())
        .arg(cgroup)
        .stdout(Stdio::piped())
        .spawn()?;
    drop(inherited);
    let mut ready = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("cleanup guardian did not provide a readiness pipe"))?;
    let mut message = [0_u8; 1];
    if let Err(error) = ready.read_exact(&mut message) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    if message != *b"R" {
        let _ = child.kill();
        let _ = child.wait();
        return Err(io::Error::other("cleanup guardian failed to initialize"));
    }
    // The guardian is detached intentionally. It exits when the launcher
    // exits; on normal completion the cgroup has already been removed.
    Ok(child)
}

fn cleanup_after_parent_exit(parent_fd: i32, cgroup: &Path) -> io::Result<()> {
    // SAFETY: the internal command accepts only an inherited pidfd descriptor.
    let parent = unsafe { OwnedFd::from_raw_fd(parent_fd) };
    let poll = epoll::create(CreateFlags::CLOEXEC)?;
    epoll::add(&poll, &parent, EventData::new_u64(0), EventFlags::IN)?;
    let mut ready = std::io::stdout().lock();
    ready.write_all(b"R")?;
    ready.flush()?;
    drop(ready);
    let mut ready = Vec::with_capacity(2);
    loop {
        match epoll::wait(&poll, rustix::buffer::spare_capacity(&mut ready), None) {
            Err(rustix::io::Errno::INTR) => continue,
            Err(error) => return Err(error.into()),
            Ok(_) => break,
        }
    }
    cleanup_orphaned_cgroup(cgroup)
}

fn cleanup_orphaned_cgroup(requested: &Path) -> io::Result<()> {
    let root = Path::new("/sys/fs/cgroup");
    let path = match fs::canonicalize(requested) {
        Ok(path) => path,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if path == root
        || !path.starts_with(root)
        || fs::metadata(&path)?.uid() != process::geteuid().as_raw()
    {
        return Err(io::Error::other("unsafe orphaned gaming cgroup"));
    }
    let events = File::open(path.join("cgroup.events"))?;
    let poll = epoll::create(CreateFlags::CLOEXEC)?;
    epoll::add(&poll, &events, EventData::new_u64(0), EventFlags::PRI)?;
    let kill_file = path.join("cgroup.kill");
    let kill_supported = kill_file.exists();
    if kill_supported {
        OpenOptions::new()
            .write(true)
            .open(&kill_file)?
            .write_all(b"1")?;
    }
    let mut ready = Vec::with_capacity(16);
    let mut tracked = Vec::new();
    loop {
        let mut contents = [0_u8; 128];
        let count = events.read_at(&mut contents, 0)?;
        let populated = contents[..count]
            .split(|&byte| byte == b'\n')
            .find_map(|line| line.strip_prefix(b"populated "));
        if populated == Some(b"0") {
            drop(events);
            match remove_empty_cgroup_tree(&path) {
                Ok(()) => return Ok(()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(error) => return Err(error),
            }
        }
        tracked.clear();
        if !kill_supported {
            signal_cgroup_processes(&path, &mut tracked)?;
        }
        for pidfd in &tracked {
            epoll::add(&poll, pidfd, EventData::new_u64(1), EventFlags::IN)?;
        }
        match epoll::wait(&poll, rustix::buffer::spare_capacity(&mut ready), None) {
            Err(rustix::io::Errno::INTR) => continue,
            Err(error) => return Err(error.into()),
            Ok(_) => {}
        }
        ready.clear();
    }
}

fn remove_empty_cgroup_tree(path: &Path) -> io::Result<()> {
    for entry in match fs::read_dir(path) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    } {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            remove_empty_cgroup_tree(&entry.path())?;
        }
    }
    match fs::remove_dir(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn signal_cgroup_processes(path: &Path, tracked: &mut Vec<OwnedFd>) -> io::Result<()> {
    let result = rynit::cgroup::for_each_process_at(path, |pid| {
        if pid.as_raw_pid() <= 1 {
            return Ok(());
        }
        let pidfd = match process::pidfd_open(pid, PidfdFlags::empty()) {
            Ok(pidfd) => pidfd,
            Err(rustix::io::Errno::SRCH) => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        match process::pidfd_send_signal(&pidfd, Signal::KILL) {
            Ok(()) | Err(rustix::io::Errno::SRCH) => tracked.push(pidfd),
            Err(error) => return Err(error.into()),
        }
        Ok(())
    });
    match result {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    }
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            signal_cgroup_processes(&entry.path(), tracked)?;
        }
    }
    Ok(())
}

fn signal_fd() -> io::Result<(OwnedFd, libc::sigset_t)> {
    // SAFETY: the masks are initialized and the returned signalfd is unique.
    unsafe {
        let mut mask = std::mem::zeroed();
        let mut original = std::mem::zeroed();
        libc::sigemptyset(&mut mask);
        for sig in [
            libc::SIGCHLD,
            libc::SIGTERM,
            libc::SIGINT,
            libc::SIGHUP,
            libc::SIGQUIT,
        ] {
            libc::sigaddset(&mut mask, sig);
        }
        if libc::sigprocmask(libc::SIG_BLOCK, &mask, &mut original) == -1 {
            return Err(io::Error::last_os_error());
        }
        let fd = libc::signalfd(-1, &mask, libc::SFD_CLOEXEC | libc::SFD_NONBLOCK);
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((OwnedFd::from_raw_fd(fd), original))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CpuMask, CpuSelection, GameProfile, Profile, ProfileOptions, broker_accepts_connections,
        broker_signal_requests_shutdown, configure_cgroup, game_profile_path, parse_memory_size,
        parse_profile, parse_profile_args, parse_run_args, profile_text, socket_peer_pidfd,
    };
    use std::ffi::OsString;
    use std::fs::{self, File};
    use std::io::Write;

    #[test]
    fn kernel_returns_pidfd_for_authenticated_unix_peer() {
        let (socket, _peer) = std::os::unix::net::UnixStream::pair().unwrap();
        let pidfd = match socket_peer_pidfd(std::os::fd::AsRawFd::as_raw_fd(&socket)) {
            Ok(pidfd) => pidfd,
            Err(error) if error.raw_os_error() == Some(libc::ENOPROTOOPT) => {
                eprintln!("SO_PEERPIDFD is unavailable; broker delegation is fail-closed");
                return;
            }
            Err(error) => panic!("could not obtain peer pidfd: {error}"),
        };
        // SAFETY: pidfd is an owned pidfd and signal 0 only probes the
        // identity; it sends no signal to this test process.
        let result = unsafe {
            libc::syscall(
                libc::SYS_pidfd_send_signal,
                std::os::fd::AsRawFd::as_raw_fd(&pidfd),
                0,
                std::ptr::null::<libc::siginfo_t>(),
                0,
            )
        };
        assert_eq!(result, 0);
    }
    use std::path::Path;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn broker_shutdown_rejects_queued_launches() {
        assert!(broker_signal_requests_shutdown(libc::SIGTERM as u32));
        assert!(broker_signal_requests_shutdown(libc::SIGINT as u32));
        assert!(broker_signal_requests_shutdown(libc::SIGHUP as u32));
        assert!(!broker_signal_requests_shutdown(libc::SIGCHLD as u32));
        assert!(!broker_signal_requests_shutdown(libc::SIGUSR1 as u32));
        assert!(broker_accepts_connections(false));
        assert!(!broker_accepts_connections(true));
    }

    fn fixture_dir(prefix: &str) -> std::path::PathBuf {
        loop {
            let nonce = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let sequence = NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "{prefix}-{}-{nonce}-{sequence}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => return path,
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("could not create test fixture: {error}"),
            }
        }
    }

    fn cgroup_fixture(files: &[&str]) -> std::path::PathBuf {
        let path = fixture_dir("rynit-gaming-cgroup");
        for name in files {
            File::create(path.join(name)).unwrap();
        }
        path
    }

    fn topology_fixture(entries: &[(usize, &str)]) -> std::path::PathBuf {
        let root = fixture_dir("rynit-gaming-topology");
        for (cpu, siblings) in entries {
            let path = root
                .join(format!("cpu{cpu}"))
                .join("topology/thread_siblings_list");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, format!("{siblings}\n")).unwrap();
        }
        root
    }

    #[test]
    fn profiles_map_to_documented_cgroup_weights() {
        assert_eq!(Profile::Balanced.settings(), ("balanced", "100", "100"));
        assert_eq!(
            Profile::Performance.settings(),
            ("performance", "300", "200")
        );
        assert_eq!(Profile::Latency.settings(), ("latency", "600", "300"));
    }

    #[test]
    fn memory_protection_is_bounded_and_scales_with_system_memory() {
        let mib = 1024 * 1024;
        assert_eq!(Profile::Balanced.memory_low(24 * 1024 * mib, 4096), 0);
        assert_eq!(
            Profile::Performance.memory_low(4 * 1024 * mib, 4096),
            128 * mib
        );
        assert_eq!(Profile::Latency.memory_low(4 * 1024 * mib, 4096), 256 * mib);
        assert_eq!(
            Profile::Performance.memory_low(256 * 1024 * mib, 4096),
            256 * mib
        );
        assert_eq!(
            Profile::Latency.memory_low(256 * 1024 * mib, 4096),
            512 * mib
        );
        assert_eq!(Profile::Latency.memory_low(1, 4096), 0);
        assert_eq!(Profile::Latency.memory_low(200_001, 4096), 12_288);
    }

    #[test]
    fn game_profile_labels_are_safe_filename_components() {
        let base = Path::new("/state/rynit");
        assert_eq!(
            game_profile_path(base, &OsString::from("steam-123")).unwrap(),
            base.join("game-steam-123.conf")
        );
        for invalid in ["", "../steam", "steam/name", ".", "steam name", "špil"] {
            assert!(
                game_profile_path(base, &OsString::from(invalid)).is_err(),
                "accepted invalid game ID {invalid:?}"
            );
        }
        assert!(game_profile_path(base, &OsString::from("a".repeat(65))).is_err());
        assert!(game_profile_path(base, &OsString::from("a".repeat(64))).is_ok());
    }

    #[test]
    fn profile_parser_rejects_unrecognized_values() {
        for invalid in ["", "turbo", "balanced ", "PERFORMANCE"] {
            assert!(Profile::parse(invalid).is_err());
        }
    }

    #[test]
    fn cpu_affinity_parser_canonicalizes_ranges_and_rejects_unsafe_lists() {
        let affinity = CpuMask::parse("7,2-4,9").unwrap();
        assert_eq!(affinity.format(), "2-4,7,9");
        for invalid in ["", "1,,2", "3-1", "1-2-3", "2,2", "1024", "-1"] {
            assert!(CpuMask::parse(invalid).is_err(), "accepted {invalid:?}");
        }
    }

    #[test]
    fn physical_core_policy_selects_one_allowed_thread_per_core() {
        let topology = topology_fixture(&[(0, "0-1"), (1, "0-1"), (2, "2-3"), (3, "2-3")]);
        let allowed = CpuMask::parse("0-3").unwrap();
        let selected = super::select_one_thread_per_core(&topology, allowed).unwrap();
        assert_eq!(selected.format(), "0,2");
        let allowed_siblings = CpuMask::parse("1-3").unwrap();
        let selected = super::select_one_thread_per_core(&topology, allowed_siblings).unwrap();
        assert_eq!(selected.format(), "1-2");
        fs::remove_dir_all(topology).unwrap();
    }

    #[test]
    fn physical_core_policy_rejects_overlapping_or_missing_topology() {
        let topology = topology_fixture(&[(0, "0-1"), (1, "1-2"), (2, "1-2")]);
        assert!(
            super::select_one_thread_per_core(&topology, CpuMask::parse("0-2").unwrap()).is_err()
        );
        fs::remove_dir_all(topology).unwrap();
        let topology = topology_fixture(&[(0, "0")]);
        assert!(
            super::select_one_thread_per_core(&topology, CpuMask::parse("0-1").unwrap()).is_err()
        );
        fs::remove_dir_all(topology).unwrap();
    }

    #[test]
    fn physical_core_policy_resolves_current_host_topology_when_available() {
        let sysfs = Path::new("/sys/devices/system/cpu");
        if !sysfs.join("cpu0/topology/thread_siblings_list").is_file() {
            eprintln!("host CPU topology unavailable; skipping live topology probe");
            return;
        }
        let allowed = super::current_allowed_cpu_mask().unwrap();
        let selected = super::select_one_thread_per_core(sysfs, allowed).unwrap();
        super::validate_cpu_mask(selected, allowed).unwrap();
        for first in 0..super::CPU_WORDS * u64::BITS as usize {
            if !selected.contains(first) {
                continue;
            }
            let path = sysfs
                .join(format!("cpu{first}"))
                .join("topology/thread_siblings_list");
            let siblings = CpuMask::parse(fs::read_to_string(path).unwrap().trim()).unwrap();
            for second in first + 1..super::CPU_WORDS * u64::BITS as usize {
                assert!(
                    !selected.contains(second) || !siblings.contains(second),
                    "selected both logical siblings {first} and {second}"
                );
            }
        }
        eprintln!(
            "RYNIT_HOST_TOPOLOGY_ALLOWED={} SELECTED={}",
            allowed.format(),
            selected.format()
        );
    }

    #[test]
    fn gaming_broker_request_explicitly_negotiates_cpuset_delegation() {
        let (mut writer, mut reader) = std::os::unix::net::UnixStream::pair().unwrap();
        reader.set_nonblocking(true).unwrap();
        writer.write_all(b"R1\nenter\n").unwrap();
        assert_eq!(
            super::RequestReader::default().read(&mut reader).unwrap(),
            super::RequestProgress::Valid(false)
        );
        let (mut writer, mut reader) = std::os::unix::net::UnixStream::pair().unwrap();
        reader.set_nonblocking(true).unwrap();
        writer.write_all(b"R1\nenter-cpuset\n").unwrap();
        assert_eq!(
            super::RequestReader::default().read(&mut reader).unwrap(),
            super::RequestProgress::Valid(true)
        );
        let (mut writer, mut reader) = std::os::unix::net::UnixStream::pair().unwrap();
        reader.set_nonblocking(true).unwrap();
        writer.write_all(b"R1\nenter-other\n").unwrap();
        assert_eq!(
            super::RequestReader::default().read(&mut reader).unwrap(),
            super::RequestProgress::Invalid
        );
    }

    #[test]
    fn gaming_broker_request_reader_retains_partial_data_without_blocking() {
        let (mut writer, mut reader) = std::os::unix::net::UnixStream::pair().unwrap();
        reader.set_nonblocking(true).unwrap();
        let mut request = super::RequestReader::default();
        assert_eq!(
            request.read(&mut reader).unwrap(),
            super::RequestProgress::Pending
        );
        writer.write_all(b"R1\nent").unwrap();
        assert_eq!(
            request.read(&mut reader).unwrap(),
            super::RequestProgress::Pending
        );
        writer.write_all(b"er\n").unwrap();
        assert_eq!(
            request.read(&mut reader).unwrap(),
            super::RequestProgress::Valid(false)
        );
    }

    #[test]
    fn gaming_broker_request_reader_rejects_truncated_and_oversized_input() {
        let (mut writer, mut reader) = std::os::unix::net::UnixStream::pair().unwrap();
        reader.set_nonblocking(true).unwrap();
        writer.write_all(b"R1\nent").unwrap();
        drop(writer);
        assert_eq!(
            super::RequestReader::default().read(&mut reader).unwrap(),
            super::RequestProgress::Invalid
        );

        let (mut writer, mut reader) = std::os::unix::net::UnixStream::pair().unwrap();
        reader.set_nonblocking(true).unwrap();
        writer.write_all(b"xxxxxxxxxxxxxxxxxxxxxxxx").unwrap();
        assert_eq!(
            super::RequestReader::default().read(&mut reader).unwrap(),
            super::RequestProgress::Invalid
        );
    }

    #[test]
    fn memory_limit_size_parser_is_bounded_and_explicit() {
        assert_eq!(parse_memory_size("4096").unwrap(), 4096);
        assert_eq!(parse_memory_size("2K").unwrap(), 2 * 1024);
        assert_eq!(parse_memory_size("3MiB").unwrap(), 3 * 1024 * 1024);
        assert_eq!(parse_memory_size("4g").unwrap(), 4 * 1024 * 1024 * 1024);
        for invalid in ["", "0", "-1", "1.5G", "1GB", "18446744073709551615G", "2MB"] {
            assert!(parse_memory_size(invalid).is_err(), "accepted {invalid:?}");
        }
    }

    #[test]
    fn hard_limit_profile_round_trips_and_old_profiles_remain_valid() {
        let profile = GameProfile {
            profile: Profile::Latency,
            memory_max: Some(8 * 1024 * 1024 * 1024),
            cpus: Some(CpuSelection::Explicit(CpuMask::parse("2-4,7").unwrap())),
        };
        assert_eq!(
            parse_profile(&profile_text(profile)).unwrap().cpus,
            profile.cpus
        );
        assert_eq!(
            parse_profile("balanced").unwrap().profile.settings().0,
            "balanced"
        );
        assert_eq!(
            parse_profile("performance max=1073741824")
                .unwrap()
                .memory_max,
            Some(1024 * 1024 * 1024)
        );
        assert!(parse_profile("latency max=1M unexpected").is_err());
        assert_eq!(
            parse_profile("balanced cpus=physical-cores").unwrap().cpus,
            Some(CpuSelection::PhysicalCores)
        );
    }

    #[test]
    fn profile_options_require_valid_unique_game_and_limit_arguments() {
        let args = ["performance", "--game", "steam-42", "--memory-max=8G"].map(OsString::from);
        let ProfileOptions {
            profile,
            game,
            memory_max: limit,
            cpus,
        } = parse_profile_args(&args).unwrap();
        assert_eq!(profile.settings().0, "performance");
        assert_eq!(game.as_deref(), Some(std::ffi::OsStr::new("steam-42")));
        assert_eq!(limit, Some(8 * 1024 * 1024 * 1024));
        assert_eq!(cpus, None);
        for args in [
            vec!["balanced", "--game", "../bad"],
            vec!["balanced", "--game", "one", "--game", "two"],
            vec!["balanced", "--memory-max"],
            vec!["balanced", "--memory-max=oops"],
            vec!["balanced", "--unknown"],
        ] {
            assert!(
                parse_profile_args(&args.into_iter().map(OsString::from).collect::<Vec<_>>())
                    .is_err()
            );
        }
        let clear = ["balanced", "--memory-max=none"].map(OsString::from);
        assert_eq!(parse_profile_args(&clear).unwrap().memory_max, None);
        let cpus = ["latency", "--cpus=2-4,7"].map(OsString::from);
        assert_eq!(
            parse_profile_args(&cpus).unwrap().cpus.unwrap().format(),
            "2-4,7"
        );
        let physical = ["balanced", "--cpus", "physical-cores"].map(OsString::from);
        assert_eq!(
            parse_profile_args(&physical).unwrap().cpus,
            Some(CpuSelection::PhysicalCores)
        );
    }

    #[test]
    fn gaming_run_supports_game_profiles_and_explicit_gamemode_composition() {
        let args = [
            "--game".into(),
            "steam-42".into(),
            "--gamemode".into(),
            "--".into(),
            "/usr/bin/gamescope".into(),
            "--fullscreen".into(),
            "--".into(),
            "./game".into(),
        ];
        let parsed = parse_run_args(&args).unwrap();
        assert_eq!(
            parsed.game.as_deref(),
            Some(std::ffi::OsStr::new("steam-42"))
        );
        assert!(parsed.gamemode);
        assert_eq!(parsed.program, &OsString::from("/usr/bin/gamescope"));
        assert_eq!(parsed.args, &args[5..]);
    }

    #[test]
    fn gaming_run_defaults_to_no_external_resource_manager() {
        let args = ["--".into(), "/usr/bin/game".into(), "--fps".into()];
        let parsed = parse_run_args(&args).unwrap();
        assert!(!parsed.gamemode);
        assert_eq!(parsed.program, &OsString::from("/usr/bin/game"));
        assert_eq!(parsed.args, &[OsString::from("--fps")]);
    }

    #[test]
    fn gaming_run_rejects_duplicate_or_malformed_resource_manager_options() {
        for args in [
            vec![
                "--gamemode".into(),
                "--gamemode".into(),
                "--".into(),
                "game".into(),
            ],
            vec!["--game".into(), "../bad".into(), "--".into(), "game".into()],
            vec!["--unknown".into(), "--".into(), "game".into()],
            vec!["--gamemode".into()],
            vec!["--".into()],
        ] {
            assert!(parse_run_args(&args).is_err(), "accepted {args:?}");
        }
    }

    #[test]
    fn configured_cgroup_writes_optional_hard_limit_and_other_profile_controls() {
        let path = cgroup_fixture(&["cpu.weight", "io.weight", "memory.low", "memory.max"]);
        let result = configure_cgroup(
            &path,
            GameProfile {
                profile: Profile::Performance,
                memory_max: Some(2 * 1024 * 1024 * 1024),
                cpus: None,
            },
            4 * 1024 * 1024 * 1024,
            4096,
        );
        assert!(result.is_ok());
        assert_eq!(fs::read_to_string(path.join("cpu.weight")).unwrap(), "300");
        assert_eq!(
            fs::read_to_string(path.join("io.weight")).unwrap(),
            "default 200"
        );
        assert_eq!(
            fs::read_to_string(path.join("memory.low")).unwrap(),
            (128 * 1024 * 1024).to_string()
        );
        assert_eq!(
            fs::read_to_string(path.join("memory.max")).unwrap(),
            (2 * 1024 * 1024 * 1024_u64).to_string()
        );
        fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn configured_cgroup_applies_cpu_and_memory_node_cpuset() {
        let parent = cgroup_fixture(&["cpuset.mems.effective", "cpuset.cpus.effective"]);
        fs::write(parent.join("cpuset.mems.effective"), "0\n").unwrap();
        fs::write(parent.join("cpuset.cpus.effective"), "2-4\n").unwrap();
        let path = parent.join("game");
        fs::create_dir(&path).unwrap();
        for name in [
            "cpu.weight",
            "io.weight",
            "cpuset.mems",
            "cpuset.cpus",
            "cpuset.cpus.effective",
        ] {
            File::create(path.join(name)).unwrap();
        }
        fs::write(path.join("cpuset.cpus.effective"), "3\n").unwrap();
        let result = configure_cgroup(
            &path,
            GameProfile {
                profile: Profile::Balanced,
                memory_max: None,
                cpus: Some(CpuSelection::Explicit(CpuMask::parse("3").unwrap())),
            },
            8 * 1024 * 1024 * 1024,
            4096,
        );
        assert!(result.is_ok());
        assert_eq!(fs::read_to_string(path.join("cpuset.mems")).unwrap(), "0");
        assert_eq!(fs::read_to_string(path.join("cpuset.cpus")).unwrap(), "3");
        fs::remove_dir_all(parent).unwrap();
    }

    #[test]
    fn cpu_affinity_fails_closed_if_kernel_does_not_apply_full_cpuset() {
        let parent = cgroup_fixture(&["cpuset.mems.effective", "cpuset.cpus.effective"]);
        fs::write(parent.join("cpuset.mems.effective"), "0\n").unwrap();
        fs::write(parent.join("cpuset.cpus.effective"), "2-4\n").unwrap();
        let path = parent.join("game");
        fs::create_dir(&path).unwrap();
        for name in ["cpuset.mems", "cpuset.cpus", "cpuset.cpus.effective"] {
            File::create(path.join(name)).unwrap();
        }
        fs::write(path.join("cpuset.cpus.effective"), "2\n").unwrap();
        let result = configure_cgroup(
            &path,
            GameProfile {
                profile: Profile::Balanced,
                memory_max: None,
                cpus: Some(CpuSelection::Explicit(CpuMask::parse("2-3").unwrap())),
            },
            8 * 1024 * 1024 * 1024,
            4096,
        );
        assert!(result.is_err());
        fs::remove_dir_all(parent).unwrap();
    }

    #[test]
    fn hard_memory_limit_fails_closed_when_controller_file_is_absent() {
        let path = cgroup_fixture(&["cpu.weight"]);
        let result = configure_cgroup(
            &path,
            GameProfile {
                profile: Profile::Balanced,
                memory_max: Some(1024 * 1024 * 1024),
                cpus: None,
            },
            8 * 1024 * 1024 * 1024,
            4096,
        );
        assert!(result.is_err());
        fs::remove_dir_all(path).unwrap();
    }
    #[test]
    fn recovered_groups_require_the_broker_namespace() {
        use super::delegation_name;
        assert!(delegation_name("gaming-1000-32768-2-18bcdef"));
        for name in [
            "gaming-control.service",
            "gaming-1-2-3-abc.service",
            "gaming-0-2-3-a",
            "gaming-1-2-3-",
            "gaming-1-2-3-f-more",
            "gaming-1-2-3-zz",
        ] {
            assert!(!delegation_name(name));
        }
    }
}
