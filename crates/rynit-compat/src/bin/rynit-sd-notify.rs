//! Relay opt-in readiness and watchdog messages outside PID 1.

use rustix::event::{PollFd, PollFlags, poll};
use rustix::fd::{AsFd, BorrowedFd, RawFd};
use rustix::io::{Errno, FdFlags, fcntl_setfd};
use rustix::net::{
    AddressFamily, SendFlags, SocketAddrUnix, SocketFlags, SocketType, bind, send, socket_with,
    sockopt,
};
use rustix::process::{Pid, PidfdFlags, geteuid, getppid, pidfd_open};
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

fn native_notifier() -> io::Result<BorrowedFd<'static>> {
    let number = std::env::var("RYNIT_NOTIFY_FD")
        .ok()
        .and_then(|value| value.parse::<RawFd>().ok())
        .filter(|fd| *fd >= 3)
        .ok_or_else(|| io::Error::other("Type=notify requires a native notification descriptor"))?;
    // SAFETY: F_GETFD verifies that the launcher's inherited fd is open.
    // The launcher is single-threaded and leaves the original open until exec.
    let fd = unsafe {
        if libc::fcntl(number, libc::F_GETFD) < 0 {
            return Err(io::Error::last_os_error());
        }
        BorrowedFd::borrow_raw(number)
    };
    if sockopt::socket_domain(fd)? != AddressFamily::UNIX
        || sockopt::socket_type(fd)? != SocketType::DGRAM
        || rustix::net::getpeername(fd)?.is_none()
    {
        return Err(io::Error::other(
            "expected a connected Unix datagram notifier",
        ));
    }
    Ok(fd)
}

fn watchdog_usec() -> io::Result<Option<u64>> {
    std::env::var_os("RYNIT_WATCHDOG_USEC")
        .map(|value| {
            value
                .to_str()
                .and_then(|value| value.parse::<u64>().ok())
                .filter(|value| *value > 0 && *value <= 900_000_000)
                .ok_or_else(|| io::Error::other("invalid RYNIT_WATCHDOG_USEC"))
        })
        .transpose()
}

// The relay receives its two sockets as standard input and output. Everything
// above stderr must close on its exec, including any activated listeners. The
// older-kernel fallback snapshots the open fds before the single-threaded spawn.
fn relay_fd_fallback() -> io::Result<Option<Vec<RawFd>>> {
    // SAFETY: the range contains only UINT_MAX, outside valid Linux fds.
    if unsafe {
        libc::syscall(
            libc::SYS_close_range,
            u32::MAX,
            u32::MAX,
            libc::CLOSE_RANGE_CLOEXEC,
        )
    } == 0
    {
        return Ok(None);
    }
    let descriptors = fs::read_dir("/proc/self/fd")?
        .filter_map(|entry| match entry {
            Ok(entry) => entry
                .file_name()
                .to_str()?
                .parse::<RawFd>()
                .ok()
                .filter(|fd| *fd >= 3)
                .map(Ok),
            Err(error) => Some(Err(error)),
        })
        .collect::<io::Result<Vec<_>>>()?;
    Ok(Some(descriptors))
}

fn restrict_relay_fds(fallback: Option<&[RawFd]>) -> io::Result<()> {
    if let Some(fds) = fallback {
        for &fd in fds {
            // SAFETY: F_SETFD takes an fd number and flags and changes only
            // the exec behavior of this child's descriptor table.
            if unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
                let error = io::Error::last_os_error();
                if error.raw_os_error() != Some(libc::EBADF) {
                    return Err(error);
                }
            }
        }
        return Ok(());
    }
    // SAFETY: scalar syscall arguments select only fds above stderr, which
    // remain open until successful exec and can still report spawn failures.
    if unsafe {
        libc::syscall(
            libc::SYS_close_range,
            3u32,
            u32::MAX,
            libc::CLOSE_RANGE_CLOEXEC,
        )
    } < 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn launch(program: &Path, args: impl Iterator<Item = std::ffi::OsString>) -> io::Result<()> {
    let notifier = native_notifier()?;
    let watchdog = watchdog_usec()?;
    let daemon = std::process::id().to_string();
    let mut nonce = [0; 16];
    File::open("/dev/urandom")?.read_exact(&mut nonce)?;
    let name = format!("rynit-notify-{:032x}", u128::from_ne_bytes(nonce));
    let receiver = socket_with(
        AddressFamily::UNIX,
        SocketType::DGRAM,
        SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
        None,
    )?;
    sockopt::set_socket_passcred(&receiver, true)?;
    bind(
        &receiver,
        &SocketAddrUnix::new_abstract_name(name.as_bytes())?,
    )?;

    let fallback = relay_fd_fallback()?;
    let mut relay = Command::new("/proc/self/exe");
    relay
        .arg("--relay")
        .arg(&daemon)
        .arg(watchdog.unwrap_or(0).to_string())
        .env_clear()
        .stdin(Stdio::from(receiver))
        .stdout(Stdio::from(notifier.try_clone_to_owned()?));
    // SAFETY: this hook uses only fcntl or close_range and error-number
    // reads. Both syscalls are async-signal-safe and touch only child fds.
    unsafe { relay.pre_exec(move || restrict_relay_fds(fallback.as_deref())) };
    if !relay.status()?.success() {
        return Err(io::Error::other("failed to start the notification relay"));
    }

    fcntl_setfd(notifier, FdFlags::CLOEXEC)?;
    let mut command = Command::new(program);
    command
        .args(args)
        .env_remove("RYNIT_NOTIFY_FD")
        .env_remove("RYNIT_WATCHDOG_USEC")
        .env_remove("WATCHDOG_PID")
        .env_remove("WATCHDOG_USEC")
        .env("NOTIFY_SOCKET", format!("@{name}"));
    if let Some(usec) = watchdog {
        command
            .env("WATCHDOG_PID", daemon)
            .env("WATCHDOG_USEC", usec.to_string());
    }
    Err(command.exec())
}

fn relay_daemon(daemon: Pid, watchdog: Option<Duration>) -> io::Result<()> {
    let pidfd = pidfd_open(daemon, PidfdFlags::empty())?;
    if getppid() != Some(daemon) {
        return Err(io::Error::other(
            "the notifying process exited before relay setup",
        ));
    }
    // SAFETY: this freshly execed command has one thread. The launcher waits
    // for the intermediate process so the manager adopts the relay and the
    // daemon never has an unexpected child to reap.
    match unsafe { libc::fork() } {
        -1 => return Err(io::Error::last_os_error()),
        0 => (),
        _ => return Ok(()),
    }
    let input = io::stdin();
    let output = io::stdout();
    let receiver = input.as_fd();
    let notifier = output.as_fd();
    let mut fds = [
        PollFd::new(&pidfd, PollFlags::IN),
        PollFd::new(&receiver, PollFlags::IN),
    ];
    let mut data = [0; 4096];
    let mut announced = false;
    let mut next_heartbeat = Instant::now();
    let uid = geteuid();
    loop {
        match poll(&mut fds, None) {
            Err(Errno::INTR) => continue,
            result => result?,
        };
        if !fds[0].revents().is_empty() {
            return Ok(());
        }
        if !fds[1].revents().contains(PollFlags::IN) {
            return Err(io::Error::other("notification socket became unavailable"));
        }
        let status = match rynit::notify::receive(receiver, &mut data, daemon, uid) {
            Err(Errno::AGAIN | Errno::INTR) => continue,
            result => result?,
        };
        let flags = SendFlags::NOSIGNAL | SendFlags::DONTWAIT;
        if !announced && status.ready {
            send(notifier, b"READY=1", flags)?;
            announced = true;
            if watchdog.is_none() {
                return Ok(());
            }
        }
        if let Some(interval) = watchdog
            && announced
            && status.watchdog
        {
            let now = Instant::now();
            if now >= next_heartbeat {
                match send(notifier, b"WATCHDOG=1", flags) {
                    Err(Errno::AGAIN) => (),
                    result => {
                        result?;
                    }
                }
                next_heartbeat = now + interval / 4;
            }
        }
    }
}

fn run() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    match args.next().as_deref().and_then(std::ffi::OsStr::to_str) {
        Some("--help") => {
            println!("Usage: rynit-sd-notify -- /absolute/path/to/daemon [ARG...]");
            Ok(())
        }
        Some("--relay") => {
            let pid = args
                .next()
                .and_then(|value| value.to_str()?.parse().ok())
                .and_then(Pid::from_raw)
                .ok_or_else(|| io::Error::other("invalid notifying process identity"))?;
            let watchdog = args
                .next()
                .and_then(|value| value.to_str()?.parse::<u64>().ok())
                .filter(|value| *value <= 900_000_000)
                .ok_or_else(|| io::Error::other("invalid watchdog interval"))?;
            relay_daemon(
                pid,
                (watchdog != 0).then(|| Duration::from_micros(watchdog)),
            )
        }
        Some("--") => {
            let program = args
                .next()
                .filter(|path| Path::new(path).is_absolute())
                .ok_or_else(|| io::Error::other("expected an absolute daemon path"))?;
            launch(Path::new(&program), args)
        }
        _ => Err(io::Error::other("expected -- before the daemon executable")),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("rynit-sd-notify: {error}");
            ExitCode::FAILURE
        }
    }
}
