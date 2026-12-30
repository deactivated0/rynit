use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::inotify::{self, CreateFlags, WatchFlags};
use rustix::time::{ClockId, clock_gettime};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::net::{SocketAddr, UnixDatagram, UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const RUNTIME: &str = "/run/rynit-compare";
const PROFILE: &str = "/usr/lib/rynit/compare";
const WORKERS: [&str; 3] = ["a", "b", "c"];

fn now_ns() -> u64 {
    let ts = clock_gettime(ClockId::Boottime);
    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn manager_from_pid1(exe: &Path, cmdline: &[u8]) -> Option<&'static str> {
    if exe.ends_with("/usr/lib/rynit/sysvinit/init") {
        return Some("sysvinit");
    }
    let name = exe.file_name()?.to_str()?;
    match name {
        "rynit" => Some("rynit"),
        "dinit" => Some("dinit"),
        "s6-svscan" => Some("s6"),
        "openrc-init" => Some("openrc"),
        "runit" => Some("runit"),
        "systemd" => Some("systemd"),
        "busybox" => Some("busybox"),
        "finit" => Some("finit"),
        "shepherd" => Some("shepherd"),
        name if name.starts_with("guile")
            && cmdline
                .split(|byte| *byte == 0)
                .any(|arg| arg == b"--config=/etc/shepherd.scm") =>
        {
            Some("shepherd")
        }
        _ => None,
    }
}

fn diagnostics_tty_for(cmdline: &str) -> &'static str {
    if cmdline
        .split_ascii_whitespace()
        .any(|argument| argument == "rynit.compare_shutdown=1")
    {
        // ttyS1 carries the host's poweroff request in shutdown comparisons.
        "/dev/ttyS2"
    } else {
        "/dev/ttyS1"
    }
}

fn diagnostics_tty() -> io::Result<&'static str> {
    Ok(diagnostics_tty_for(&fs::read_to_string("/proc/cmdline")?))
}

fn mark(mut arguments: impl Iterator<Item = String>) -> io::Result<()> {
    let milestone = arguments
        .next()
        .ok_or_else(|| invalid("mark requires pid1-ready or service-ready"))?;
    if !matches!(milestone.as_str(), "pid1-ready" | "service-ready") {
        return Err(invalid("unsupported comparison readiness milestone"));
    }
    let manager = if let Some(manager) = arguments.next() {
        manager
    } else {
        fs::read_to_string("/proc/cmdline")?
            .split_ascii_whitespace()
            .find_map(|argument| argument.strip_prefix("rynit.compare="))
            .ok_or_else(|| invalid("mark requires a manager outside the shared bootstrap"))?
            .to_owned()
    };
    if arguments.next().is_some()
        || !matches!(
            manager.as_str(),
            "rynit"
                | "dinit"
                | "s6"
                | "openrc"
                | "runit"
                | "systemd"
                | "busybox"
                | "sysvinit"
                | "shepherd"
                | "finit"
        )
    {
        return Err(invalid("unsupported comparison manager"));
    }
    let record = format!(
        "RYNIT_COMPARE_{} manager={} boottime_ns={}",
        milestone.replace('-', "_").to_ascii_uppercase(),
        manager,
        now_ns()
    );
    let mut serial = OpenOptions::new().write(true).open(diagnostics_tty()?)?;
    writeln!(serial, "{record}")?;
    // SAFETY: `serial` owns a live descriptor until this call returns, and
    // `tcdrain` takes only that descriptor number.
    if unsafe { libc::tcdrain(serial.as_raw_fd()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    if milestone == "pid1-ready" {
        let mut console = OpenOptions::new().write(true).open("/dev/ttyS0")?;
        writeln!(console, "{record}")?;
        // SAFETY: `console` owns a live descriptor until this call returns,
        // and `tcdrain` takes only that descriptor number.
        if unsafe { libc::tcdrain(console.as_raw_fd()) } < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

fn handoff(manager: &str) -> io::Result<()> {
    if std::process::id() != 1
        || rustix::process::geteuid().as_raw() != 0
        || fs::read_to_string("/sys/class/dmi/id/product_name")?.trim() != "RynitLab"
    {
        return Err(invalid(
            "benchmark manager handoff requires the RynitLab guest PID 1",
        ));
    }
    let cmdline = fs::read_to_string("/proc/cmdline")?;
    let mut launch = match manager {
        "rynit" => {
            let candidate = cmdline
                .split_ascii_whitespace()
                .any(|argument| argument == "rynit.compare_build=candidate");
            if candidate {
                Command::new(Path::new(PROFILE).join("candidate/rynit"))
            } else {
                Command::new("/usr/bin/rynit")
            }
        }
        "dinit" => {
            let shutdown = cmdline
                .split_ascii_whitespace()
                .any(|argument| argument == "rynit.compare_shutdown=1");
            let mut command = Command::new("/usr/bin/dinit");
            command
                .args(["--system", "--system-mgr", "--services-dir"])
                .arg(Path::new(PROFILE).join("dinit"))
                .arg("--env-file")
                .arg(Path::new(PROFILE).join("dinit.environment"))
                .args(["--quiet", "--console-level", "warn", "--service"])
                .arg(if shutdown {
                    "compare-shutdown"
                } else {
                    "compare"
                });
            command
        }
        "s6" => Command::new(Path::new(PROFILE).join("s6-init/bin/init")),
        "runit" => Command::new("/usr/bin/runit"),
        "busybox" => {
            let mut command = Command::new("/usr/bin/busybox");
            command.arg("init");
            command
        }
        "sysvinit" => Command::new("/usr/lib/rynit/sysvinit/init"),
        "shepherd" => Command::new("/usr/lib/rynit/guest-compare-shepherd-init.sh"),
        "finit" => Command::new("/usr/sbin/finit"),
        "systemd" => {
            let shutdown = cmdline
                .split_ascii_whitespace()
                .any(|argument| argument == "rynit.compare_shutdown=1");
            let mut command = Command::new("/usr/lib/systemd/systemd");
            command.args([
                if shutdown {
                    "--unit=compare-shutdown.target"
                } else {
                    "--unit=compare.target"
                },
                "--log-target=console",
                "--log-level=warning",
                "--show-status=no",
            ]);
            command
        }
        "openrc" => {
            let shutdown = cmdline
                .split_ascii_whitespace()
                .any(|argument| argument == "rynit.compare_shutdown=1");
            let mut command = Command::new("/usr/bin/openrc-init");
            command.args([if shutdown {
                "compare-shutdown"
            } else {
                "compare"
            }]);
            command
        }
        _ => return Err(invalid("unsupported benchmark manager")),
    };
    fs::write(Path::new(RUNTIME).join("entry"), now_ns().to_string())?;
    Err(launch.exec())
}

fn shutdown() -> io::Result<()> {
    if rustix::process::geteuid().as_raw() != 0
        || fs::read_to_string("/sys/class/dmi/id/product_name")?.trim() != "RynitLab"
        || !fs::read_to_string("/proc/cmdline")?
            .split_ascii_whitespace()
            .any(|argument| argument == "rynit.compare_shutdown=1")
    {
        return Err(invalid(
            "benchmark shutdown requires paired shutdown mode in the RynitLab guest",
        ));
    }
    let mut request = [0];
    fs::File::open("/dev/ttyS1")?.read_exact(&mut request)?;
    if request != *b"P" {
        return Err(invalid("invalid benchmark poweroff request"));
    }
    let exe = fs::read_link("/proc/1/exe")?;
    let manager = manager_from_pid1(&exe, &fs::read("/proc/1/cmdline")?)
        .ok_or_else(|| invalid("unexpected PID 1 for benchmark poweroff"))?;
    let mut poweroff = match manager {
        "rynit" => {
            let mut command = Command::new("/usr/bin/rynctl");
            command.arg("poweroff");
            command
        }
        "dinit" => {
            let mut command = Command::new("/usr/bin/shutdown");
            command.arg("-p");
            command
        }
        "s6" => {
            let mut command = Command::new(Path::new(PROFILE).join("s6-init/bin/shutdown"));
            command.args(["-p", "now"]);
            command
        }
        "openrc" => {
            let mut command = Command::new("/usr/bin/openrc-shutdown");
            command.args(["--poweroff", "now"]);
            command
        }
        "runit" => {
            let mut command = Command::new("/usr/bin/runit-init");
            command.arg("0");
            command
        }
        "systemd" => {
            let mut command = Command::new("/usr/bin/systemctl");
            command.args(["--no-block", "--no-wall", "poweroff"]);
            command
        }
        "busybox" => {
            let mut command = Command::new("/usr/bin/busybox");
            command.arg("poweroff");
            command
        }
        "sysvinit" => {
            let mut command = Command::new("/usr/lib/rynit/sysvinit/shutdown");
            command.args(["-h", "-P", "now"]);
            command
        }
        "shepherd" => Command::new("/usr/sbin/halt"),
        "finit" => {
            let mut command = Command::new("/usr/sbin/initctl");
            command.arg("poweroff");
            command
        }
        _ => return Err(invalid("unexpected PID 1 for benchmark poweroff")),
    };
    OpenOptions::new()
        .write(true)
        .open("/dev/ttyS0")?
        .write_all(b"\nRYNIT_COMPARE_SHUTDOWN_REQUEST\n")?;
    Err(poweroff.exec())
}

fn await_ready(names: impl Iterator<Item = String>) -> io::Result<()> {
    let ready = Path::new(RUNTIME).join("ready");
    let paths: Vec<_> = names.map(|name| ready.join(name)).collect();
    let watch = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)?;
    inotify::add_watch(&watch, &ready, WatchFlags::CREATE | WatchFlags::MOVED_TO)?;
    let mut descriptors = [PollFd::new(&watch, PollFlags::IN)];
    let deadline = Instant::now() + Duration::from_secs(30);
    while paths.iter().any(|path| !path.is_file()) {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            let missing = paths
                .iter()
                .filter(|path| !path.is_file())
                .filter_map(|path| path.file_name()?.to_str())
                .collect::<Vec<_>>()
                .join(",");
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("service readiness deadline: {missing}"),
            ));
        }
        let timeout = Timespec {
            tv_sec: remaining.as_secs() as i64,
            tv_nsec: remaining.subsec_nanos().into(),
        };
        match poll(&mut descriptors, Some(&timeout)) {
            Err(rustix::io::Errno::INTR) => continue,
            Err(error) => return Err(error.into()),
            Ok(0) => continue,
            Ok(_) => {}
        }
        match rustix::io::read(&watch, &mut [0u8; 4096][..]) {
            Ok(_) | Err(rustix::io::Errno::AGAIN | rustix::io::Errno::INTR) => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

fn worker(name: &str, mode: Option<&str>) -> io::Result<()> {
    if !WORKERS.contains(&name) {
        return Err(invalid("unknown benchmark worker"));
    }
    let socket = Path::new(RUNTIME).join(name);
    let listener = if matches!(mode, Some("runit-notify" | "init-notify")) {
        let ready = Path::new(RUNTIME).join("ready").join(name);
        remove_if_present(&ready)?;
        remove_if_present(&socket)?;
        let listener = UnixListener::bind(socket)?;
        fs::File::create(ready)?;
        listener
    } else {
        let listener = UnixListener::bind(socket)?;
        notify_worker(mode)?;
        listener
    };
    let reply = format!("{name} {}\n", std::process::id());
    for client in listener.incoming() {
        client?.write_all(reply.as_bytes())?;
    }
    Ok(())
}

fn notify_worker(mode: Option<&str>) -> io::Result<()> {
    if let Some(socket) = std::env::var_os("NOTIFY_SOCKET") {
        let destination = match socket.as_bytes().strip_prefix(b"@") {
            Some(abstract_name) => SocketAddr::from_abstract_name(abstract_name)?,
            None => SocketAddr::from_pathname(socket)?,
        };
        let sent = UnixDatagram::unbound()?.send_to_addr(b"READY=1", &destination)?;
        return if sent == b"READY=1".len() {
            Ok(())
        } else {
            Err(io::ErrorKind::WriteZero.into())
        };
    }
    let (fd, message) = if mode == Some("openrc-notify") {
        (3, &b"\n"[..])
    } else {
        let (variable, message) = if std::env::var_os("RYNIT_NOTIFY_FD").is_some() {
            ("RYNIT_NOTIFY_FD", &b"READY=1"[..])
        } else if std::env::var_os("DINIT_COMPARE_READY_FD").is_some() {
            ("DINIT_COMPARE_READY_FD", &b"READY=1\n"[..])
        } else {
            ("S6_COMPARE_READY_FD", &b"\n"[..])
        };
        let fd = std::env::var(variable)
            .ok()
            .and_then(|fd| fd.parse().ok())
            .filter(|&fd| fd >= 3)
            .ok_or_else(|| invalid("missing benchmark readiness descriptor"))?;
        (fd, message)
    };
    // SAFETY: F_GETFD confirms the descriptor is open. The service is
    // single-threaded and its supervisor-provided descriptor stays open.
    let fd = unsafe {
        if libc::fcntl(fd, libc::F_GETFD) < 0 {
            return Err(io::Error::last_os_error());
        }
        BorrowedFd::borrow_raw(fd)
    };
    if rustix::io::write(fd, message)? != message.len() {
        return Err(io::ErrorKind::WriteZero.into());
    }
    Ok(())
}

fn getty() -> io::Result<()> {
    notify_worker(None)?;
    Err(Command::new("/usr/bin/agetty")
        .args(["--keep-baud", "115200", "ttyS0", "vt220"])
        .exec())
}

fn process_memory(process: &Path) -> io::Result<(u64, u64)> {
    let memory = fs::read_to_string(process.join("smaps_rollup"))?;
    let read = |field| {
        memory
            .lines()
            .find_map(|line| line.strip_prefix(field))
            .and_then(|line| line.split_ascii_whitespace().next())
            .and_then(|value| value.parse().ok())
            .ok_or_else(|| invalid("process memory measurement missing"))
    };
    Ok((read("Rss:")?, read("Pss:")?))
}

fn vanished(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(libc::ENOENT | libc::ESRCH))
}

fn supervisor_memory(manager: &str, pid1: (u64, u64)) -> io::Result<(u64, u64, u64)> {
    let (mut rss, mut pss) = pid1;
    let mut count = 1;
    for entry in fs::read_dir("/proc")? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.as_encoded_bytes();
        if name == b"1" || !name.iter().all(u8::is_ascii_digit) {
            continue;
        }
        let process = entry.path();
        let executable = match fs::read_link(process.join("exe")) {
            Ok(path) => path,
            Err(error) if vanished(&error) => continue,
            Err(error) => return Err(error),
        };
        let Some(name) = executable.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let supervisor = match manager {
            "s6" => name.starts_with("s6-") || name == "execlineb",
            "openrc" => matches!(name, "openrc" | "openrc-run" | "supervise-daemon"),
            "runit" => {
                matches!(name, "runsv" | "runsvdir")
                    || (name == "compare-boot"
                        && fs::read(process.join("cmdline")).is_ok_and(|args| {
                            args.split(|byte| *byte == 0).nth(1) == Some(b"await")
                        }))
            }
            "systemd" => name.starts_with("systemd"),
            "rynit" | "dinit" => name == manager,
            _ => false,
        };
        if supervisor {
            match process_memory(&process) {
                Ok((process_rss, process_pss)) => {
                    rss += process_rss;
                    pss += process_pss;
                    count += 1;
                }
                Err(error) if vanished(&error) => {}
                Err(error) => return Err(error),
            }
        }
    }
    Ok((rss, pss, count))
}

fn manager_read_calls() -> io::Result<u64> {
    fs::read_to_string("/proc/1/io")?
        .lines()
        .find_map(|line| line.strip_prefix("syscr:"))
        .and_then(|value| value.trim().parse().ok())
        .ok_or_else(|| invalid("PID 1 read syscall counter missing"))
}

fn export_trace() -> io::Result<()> {
    let trace = Path::new("/sys/kernel/tracing");
    fs::write(trace.join("tracing_on"), b"0")?;
    let mut serial = OpenOptions::new().write(true).open(diagnostics_tty()?)?;
    for entry in fs::read_dir(trace.join("per_cpu"))? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name
            .to_str()
            .ok_or_else(|| invalid("invalid CPU trace directory"))?;
        if !name.starts_with("cpu") {
            continue;
        }
        let stats = fs::read_to_string(entry.path().join("stats"))?;
        for field in ["overrun:", "commit overrun:", "dropped events:"] {
            let value: u64 = stats
                .lines()
                .find_map(|line| line.strip_prefix(field))
                .and_then(|value| value.trim().parse().ok())
                .ok_or_else(|| invalid("missing ftrace loss counter"))?;
            if value != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "ftrace buffer lost events: {name} {}={value}",
                        field.trim_end_matches(':')
                    ),
                ));
            }
        }
    }
    serial.write_all(b"RYNIT_TRACE_LOSS=0\n")?;
    let compressed_path = Path::new(RUNTIME).join("syscall-trace.gz");
    let compressed_output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&compressed_path)?;
    let status = Command::new("/usr/bin/gzip")
        .args(["-1", "-c"])
        .stdin(Stdio::from(File::open(trace.join("trace"))?))
        .stdout(Stdio::from(compressed_output))
        .status()?;
    if !status.success() {
        let _ = fs::remove_file(&compressed_path);
        return Err(invalid("gzip syscall trace compression failed"));
    }
    let mut compressed = File::open(&compressed_path)?;
    let compressed_bytes = compressed.metadata()?.len();
    writeln!(serial, "RYNIT_TRACE_GZIP_BYTES={compressed_bytes}")?;
    let copied = io::copy(&mut compressed, &mut serial)?;
    fs::remove_file(&compressed_path)?;
    if copied != compressed_bytes {
        return Err(invalid("compressed syscall trace was truncated"));
    }
    serial.write_all(b"\nRYNIT_TRACE_GZIP_COMPLETE\n")?;
    // SAFETY: serial owns the open trace-output TTY descriptor.
    if unsafe { libc::tcdrain(serial.as_raw_fd()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn parent_pid(pid: u32) -> io::Result<u32> {
    fs::read_to_string(format!("/proc/{pid}/status"))?
        .lines()
        .find_map(|line| line.strip_prefix("PPid:"))
        .and_then(|value| value.trim().parse().ok())
        .ok_or_else(|| invalid("missing benchmark worker parent"))
}

fn perf_diagnostic(runtime: &Path, pid: i32) -> String {
    let status = fs::read_to_string(format!("/proc/{pid}/status"))
        .unwrap_or_default()
        .lines()
        .filter(|line| {
            line.starts_with("Name:") || line.starts_with("State:") || line.starts_with("PPid:")
        })
        .collect::<Vec<_>>()
        .join(" ");
    let mut stderr = String::new();
    if let Ok(file) = fs::File::open(runtime.join("perf.stderr")) {
        let _ = file.take(2048).read_to_string(&mut stderr);
    }
    let stderr = stderr.lines().collect::<Vec<_>>().join(" ");
    let stderr = stderr.chars().take(512).collect::<String>();
    format!("perf_status=[{status}] perf_stderr=[{stderr}]")
}

fn await_perf_reader(pidfd: &rustix::fd::OwnedFd, runtime: &Path, pid: i32) -> io::Result<()> {
    let reader_ready = runtime.join("perf.reader");
    let watch = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)?;
    inotify::add_watch(&watch, runtime, WatchFlags::CREATE | WatchFlags::MOVED_TO)?;
    let borrowed_pidfd = pidfd.as_fd();
    let mut descriptors = [
        PollFd::new(&watch, PollFlags::IN),
        PollFd::new(&borrowed_pidfd, PollFlags::IN),
    ];
    let timeout = Timespec {
        tv_sec: 5,
        tv_nsec: 0,
    };
    loop {
        if reader_ready.is_file() {
            return Ok(());
        }
        match poll(&mut descriptors, Some(&timeout)) {
            Err(rustix::io::Errno::INTR) => continue,
            Err(error) => return Err(error.into()),
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!(
                        "PMU FIFO reader did not become ready; {}",
                        perf_diagnostic(runtime, pid)
                    ),
                ));
            }
            Ok(_) => {}
        }
        if reader_ready.is_file() {
            return Ok(());
        }
        if descriptors[1]
            .revents()
            .intersects(PollFlags::IN | PollFlags::HUP | PollFlags::ERR)
        {
            return Err(invalid(&format!(
                "PMU counter process exited before opening its FIFO; {}",
                perf_diagnostic(runtime, pid)
            )));
        }
        if descriptors[0].revents().contains(PollFlags::IN) {
            match rustix::io::read(&watch, &mut [0u8; 4096][..]) {
                Ok(_) | Err(rustix::io::Errno::AGAIN | rustix::io::Errno::INTR) => {}
                Err(error) => return Err(error.into()),
            }
        }
    }
}

fn stop_perf_counters() -> io::Result<String> {
    const EVENTS: [&str; 5] = [
        "cycles",
        "instructions",
        "cache-misses",
        "context-switches",
        "page-faults",
    ];
    let runtime = Path::new(RUNTIME);
    let raw_pid: i32 = fs::read_to_string(runtime.join("perf.pid"))?
        .trim()
        .parse()
        .map_err(io::Error::other)?;
    let pid = rustix::process::Pid::from_raw(raw_pid)
        .filter(|pid| pid.as_raw_pid() > 1)
        .ok_or_else(|| invalid("invalid PMU counter process PID"))?;
    let pidfd = rustix::process::pidfd_open(pid, rustix::process::PidfdFlags::NONBLOCK)?;
    if !fs::read_link(format!("/proc/{}/exe", pid.as_raw_pid()))?
        .file_name()
        .is_some_and(|name| name == "perf")
    {
        return Err(invalid("PMU counter PID does not identify perf"));
    }

    // The child opens the FIFO read/write and publishes perf.reader before
    // blocking for the stop line. Waiting on inotify removes the startup race
    // without polling or blocking the service manager on a FIFO open.
    await_perf_reader(&pidfd, runtime, pid.as_raw_pid())?;
    let stop_fd = rustix::fs::open(
        runtime.join("perf.stop"),
        rustix::fs::OFlags::WRONLY | rustix::fs::OFlags::NONBLOCK | rustix::fs::OFlags::CLOEXEC,
        rustix::fs::Mode::empty(),
    )?;
    let mut stop = fs::File::from(stop_fd);
    stop.write_all(b"stop\n")?;

    let timeout = Timespec {
        tv_sec: 5,
        tv_nsec: 0,
    };
    let borrowed_pidfd = pidfd.as_fd();
    let mut watched = [PollFd::new(&borrowed_pidfd, PollFlags::IN)];
    if poll(&mut watched, Some(&timeout))? == 0 {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "PMU counter process did not exit after the stop event",
        ));
    }

    let output = fs::read_to_string(runtime.join("perf.stat"))?;
    let mut values = std::collections::BTreeMap::new();
    for line in output.lines() {
        let mut fields = line.split_ascii_whitespace();
        let (Some(count), Some(event)) = (fields.next(), fields.next()) else {
            continue;
        };
        if EVENTS.contains(&event) {
            let count: u64 = count
                .replace(',', "")
                .parse()
                .map_err(|_| invalid("PMU counter output contains a non-numeric event"))?;
            if values.insert(event, count).is_some() {
                return Err(invalid("PMU counter output contains a duplicate event"));
            }
        }
    }
    if EVENTS.iter().any(|event| !values.contains_key(event)) {
        return Err(invalid(
            "PMU output is missing one or more requested events",
        ));
    }
    Ok(format!(
        "cycles={} instructions={} cache-misses={} context-switches={} page-faults={}",
        values["cycles"],
        values["instructions"],
        values["cache-misses"],
        values["context-switches"],
        values["page-faults"],
    ))
}

fn report() -> io::Result<()> {
    let exe = fs::read_link("/proc/1/exe")?;
    let manager = manager_from_pid1(&exe, &fs::read("/proc/1/cmdline")?)
        .ok_or_else(|| invalid("unexpected guest PID 1"))?;
    let entry: u64 = fs::read_to_string(Path::new(RUNTIME).join("entry"))?
        .parse()
        .map_err(io::Error::other)?;
    let mut workers = [0u32; WORKERS.len()];
    for (slot, name) in workers.iter_mut().zip(WORKERS) {
        let connection = UnixStream::connect(Path::new(RUNTIME).join(name))?;
        connection.set_read_timeout(Some(Duration::from_secs(1)))?;
        let mut response = String::new();
        connection.take(64).read_to_string(&mut response)?;
        let (label, pid) = response
            .trim_end()
            .split_once(' ')
            .filter(|(label, _)| *label == name)
            .ok_or_else(|| invalid("unexpected worker protocol response"))?;
        *slot = pid.parse().map_err(io::Error::other)?;
        if *slot < 2 {
            return Err(invalid("invalid benchmark worker PID"));
        }
        let supervisor = parent_pid(*slot)?;
        let worker_supervisor = match manager {
            "s6" => Some("s6-supervise"),
            "openrc" => Some("supervise-daemon"),
            _ => None,
        };
        let managed = if manager == "runit" {
            let scanner = parent_pid(supervisor)?;
            fs::read_link(format!("/proc/{supervisor}/exe"))?.ends_with("runsv")
                && fs::read_link(format!("/proc/{scanner}/exe"))?.ends_with("runsvdir")
                && parent_pid(scanner)? == 1
        } else if let Some(expected) = worker_supervisor {
            fs::read_link(format!("/proc/{supervisor}/exe"))?.ends_with(expected)
                && parent_pid(supervisor)? == 1
        } else {
            supervisor == 1
        };
        if !managed {
            return Err(invalid(label));
        }
    }
    let ready = now_ns();
    let cmdline = fs::read_to_string("/proc/cmdline")?;
    let perf_counters = if cmdline
        .split_ascii_whitespace()
        .any(|part| part == "rynit.compare_perf=1")
    {
        match stop_perf_counters() {
            Ok(counters) => Some(counters),
            Err(error) => {
                if let Ok(mut serial) = OpenOptions::new().write(true).open(diagnostics_tty()?) {
                    let _ = writeln!(serial, "RYNIT_COMPARE_PERF_ERROR {error}");
                }
                return Err(error);
            }
        }
    } else {
        None
    };
    if cmdline
        .split_ascii_whitespace()
        .any(|part| part == "rynit.compare_trace=1")
        && let Err(error) = export_trace()
    {
        if let Ok(path) = diagnostics_tty()
            && let Ok(mut serial) = OpenOptions::new().write(true).open(path)
        {
            let _ = writeln!(serial, "RYNIT_TRACE_EXPORT_ERROR {error}");
        }
        return Err(error);
    }
    let (rss, pss) = process_memory(Path::new("/proc/1"))?;
    let (supervisor_rss, supervisor_pss, supervisor_count) =
        supervisor_memory(manager, (rss, pss))?;
    let read_calls = manager_read_calls()?;
    let build = if exe == Path::new(PROFILE).join("candidate/rynit") {
        "candidate"
    } else {
        "installed"
    };
    let launch = if manager == "rynit"
        && cmdline
            .split_ascii_whitespace()
            .any(|part| part.starts_with("rynit.launch="))
    {
        let response = rynit::ipc::call(false, "launch-mode", "")?;
        if response.code != 0 {
            return Err(invalid("manager rejected launch-mode query"));
        }
        let mode = response.body.trim_end();
        if !matches!(mode, "sync" | "async") {
            return Err(invalid("manager returned an invalid launch mode"));
        }
        format!(" launch={mode}")
    } else {
        String::new()
    };
    let mut serial = OpenOptions::new().write(true).open(diagnostics_tty()?)?;
    if let Some(counters) = perf_counters {
        writeln!(serial, "RYNIT_COMPARE_PERF {counters}")?;
    }
    let line = format!(
        "\nRYNIT_COMPARE_READY manager={manager} entry_ns={entry} ready_ns={ready} pid1_rss_kib={rss} pid1_pss_kib={pss} workers={},{},{} pid1_read_calls={read_calls} build={build} supervisor_rss_kib={supervisor_rss} supervisor_pss_kib={supervisor_pss} supervisor_count={supervisor_count}{launch}\n",
        workers[0], workers[1], workers[2]
    );
    serial.write_all(line.as_bytes())?;
    // SAFETY: serial owns this valid TTY descriptor. Drain the record before
    // getty is released, since getty may flush the terminal during setup.
    if unsafe { libc::tcdrain(serial.as_raw_fd()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    if manager == "rynit"
        && cmdline
            .split_ascii_whitespace()
            .any(|part| part == "rynit.compare_profile_dump=1")
    {
        // Ask the instrumented PID 1 to flush its LLVM counters after all
        // benchmark dependencies reached readiness. Only the pgo-dump
        // training binary handles SIGUSR2; normal comparison boots never set
        // this kernel argument.
        // SAFETY: PID 1 is the current Rynit manager, verified above from
        // /proc/1/exe; SIGUSR2 is blocked into its signalfd in pgo-dump builds.
        if unsafe { libc::kill(1, libc::SIGUSR2) } < 0 {
            return Err(io::Error::last_os_error());
        }
        writeln!(serial, "RYNIT_COMPARE_PROFILE_DUMP_REQUESTED")?;
    }
    if manager == "rynit"
        && cmdline
            .split_ascii_whitespace()
            .any(|part| matches!(part, "rynit.compare_trace=1" | "rynit.compare_timing=1"))
    {
        let response = rynit::ipc::call(false, "times", "0")?;
        if response.code != 0 {
            return Err(invalid("manager rejected diagnostic timing query"));
        }
        for row in response.body.lines() {
            let fields: Vec<_> = row.split('\t').collect();
            match fields.as_slice() {
                ["@", init, ready, target, pid] => writeln!(
                    serial,
                    "RYNIT_COMPARE_BOOT_TIMING init_ms={init} target_ready_ms={ready} target={target} pid={pid}"
                )?,
                [unit, start, ready, state, runtime] => writeln!(
                    serial,
                    "RYNIT_COMPARE_UNIT_TIMING unit={unit} start_ms={start} ready_ms={ready} state={state} observed_runtime_us={runtime}"
                )?,
                _ => return Err(invalid("invalid diagnostic timing response")),
            }
        }
    }
    Ok(())
}

fn main() -> std::process::ExitCode {
    let mut arguments = std::env::args().skip(1);
    let result = match arguments.next().as_deref() {
        Some("handoff") => handoff(&arguments.next().unwrap_or_default()),
        Some("mark") => mark(arguments),
        Some("worker") => worker(
            &arguments.next().unwrap_or_default(),
            arguments.next().as_deref(),
        ),
        Some("await") => await_ready(arguments),
        Some("report") => report(),
        Some("getty") => getty(),
        Some("shutdown") => shutdown(),
        _ => Err(invalid(
            "expected handoff, mark, worker, await, report or shutdown",
        )),
    };
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("RYNIT_COMPARE_TEST_FAILED {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{diagnostics_tty_for, manager_from_pid1};
    use std::path::Path;

    #[test]
    fn ordinary_comparisons_use_a_dedicated_serial_port() {
        assert_eq!(
            diagnostics_tty_for("console=ttyS0 rynit.compare=rynit"),
            "/dev/ttyS1"
        );
    }

    #[test]
    fn shutdown_comparisons_leave_the_control_serial_port_available() {
        assert_eq!(
            diagnostics_tty_for("console=ttyS0 rynit.compare_shutdown=1"),
            "/dev/ttyS2"
        );
    }

    #[test]
    fn identifies_each_native_comparison_pid1() {
        let cases = [
            ("/usr/bin/rynit", b"rynit\0".as_slice(), Some("rynit")),
            ("/usr/bin/dinit", b"dinit\0".as_slice(), Some("dinit")),
            ("/usr/bin/s6-svscan", b"s6-svscan\0".as_slice(), Some("s6")),
            (
                "/usr/bin/openrc-init",
                b"openrc-init\0".as_slice(),
                Some("openrc"),
            ),
            ("/usr/bin/runit", b"runit\0".as_slice(), Some("runit")),
            (
                "/usr/lib/systemd/systemd",
                b"systemd\0".as_slice(),
                Some("systemd"),
            ),
            (
                "/usr/bin/busybox",
                b"busybox\0init\0".as_slice(),
                Some("busybox"),
            ),
            (
                "/usr/lib/rynit/sysvinit/init",
                b"init\0".as_slice(),
                Some("sysvinit"),
            ),
            (
                "/usr/bin/guile-3.0",
                b"guile\0--config=/etc/shepherd.scm\0".as_slice(),
                Some("shepherd"),
            ),
            ("/usr/sbin/finit", b"finit\0".as_slice(), Some("finit")),
        ];
        for (exe, cmdline, expected) in cases {
            assert_eq!(
                manager_from_pid1(Path::new(exe), cmdline),
                expected,
                "{exe}"
            );
        }
        assert_eq!(
            manager_from_pid1(Path::new("/usr/bin/guile-3.0"), b"guile\0"),
            None
        );
    }
}
