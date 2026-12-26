use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
use rustix::io::{FdFlags, fcntl_setfd};
use rustix::net::{
    AddressFamily, SendFlags, SocketAddrUnix, SocketFlags, SocketType, bind, send, socket_with,
    sockopt,
};
use rustix::pipe::{PipeFlags, pipe_with};
use rustix::process::{Pid, PidfdFlags, geteuid, getppid, pidfd_open};
use std::fs;
use std::io::{self, BufRead, BufReader, Read};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

fn run() -> io::Result<()> {
    let mut args = std::env::args().skip(1);
    let command = args.next();
    if command.as_deref() == Some("wireplumber") {
        return wireplumber_ready();
    }
    let fd: i32 = std::env::var("RYNIT_NOTIFY_FD")
        .ok()
        .and_then(|value| value.parse().ok())
        .filter(|fd| *fd >= 3)
        .ok_or_else(|| io::Error::other("missing Rynit notification descriptor"))?;
    // SAFETY: F_GETFD checks that the descriptor is open before it is
    // borrowed. This single-threaded launcher leaves it open until exec.
    let notify = unsafe {
        if libc::fcntl(fd, libc::F_GETFD) < 0 {
            return Err(io::Error::last_os_error());
        }
        BorrowedFd::borrow_raw(fd)
    };
    if sockopt::socket_type(notify)? != SocketType::DGRAM {
        return Err(io::Error::other("expected a datagram notification socket"));
    }
    match command.as_deref() {
        Some("dbus") => launch_dbus(notify),
        Some("pipewire") => launch_pipewire(notify),
        Some("seatd") => {
            let writer = announcement_pipe(notify, "--relay-seatd")?;
            Err(Command::new("/usr/bin/seatd")
                .args(["-g", "seat", "-n"])
                .arg(writer.as_raw_fd().to_string())
                .env_remove("RYNIT_NOTIFY_FD")
                .exec())
        }
        Some("wayland") => wayland_ready(notify),
        Some("udev") => launch_notifying(notify, "/usr/bin/udevd"),
        Some("elogind") => launch_notifying(notify, "/usr/lib/elogind/elogind"),
        Some("--relay-dbus") => relay_address(io::stdin().lock(), Address::Dbus, notify),
        Some("--relay-pipewire") => relay_address(io::stdin().lock(), Address::PipeWire, notify),
        Some("--relay-seatd") => relay_seatd(io::stdin().lock(), notify),
        Some("--relay-notify") => {
            let parent = args
                .next()
                .and_then(|value| value.parse().ok())
                .and_then(Pid::from_raw)
                .ok_or_else(|| io::Error::other("missing notifying process identity"))?;
            let result = relay_notify(io::stdin().as_fd(), notify, parent);
            let _ = fs::remove_file(notification_path(parent));
            result
        }
        _ => Err(io::Error::other(
            "expected dbus, udev, elogind, seatd, pipewire, wireplumber or wayland",
        )),
    }
}

fn relay_seatd(mut pipe: impl Read, notify: BorrowedFd<'_>) -> io::Result<()> {
    let mut marker = [0; 1];
    pipe.read_exact(&mut marker)?;
    if marker != *b"\n" || pipe.read(&mut marker)? != 0 {
        return Err(io::Error::other("invalid seatd readiness marker"));
    }
    send(notify, b"READY=1", SendFlags::NOSIGNAL)?;
    Ok(())
}

enum Address {
    Dbus,
    PipeWire,
}

fn relay_address(
    mut address_pipe: impl Read,
    kind: Address,
    notify: BorrowedFd<'_>,
) -> io::Result<()> {
    let mut address = [0; 1024];
    let mut filled = 0;
    while filled < address.len() {
        let count = address_pipe.read(&mut address[filled..])?;
        if count == 0 {
            break;
        }
        let end = filled + count;
        if let Some(newline) = address[filled..end].iter().position(|byte| *byte == b'\n') {
            let line = &address[..filled + newline];
            match kind {
                Address::Dbus if line.starts_with(b"unix:") => {}
                Address::PipeWire if line.starts_with(b"/") => {
                    let remote = std::str::from_utf8(line).map_err(io::Error::other)?;
                    fcntl_setfd(notify, FdFlags::CLOEXEC)?;
                    let status = Command::new("/usr/bin/pw-cli")
                        .args(["-r", remote, "info", "0"])
                        .stdout(Stdio::null())
                        .status()?;
                    if !status.success() {
                        return Err(io::Error::other(
                            "PipeWire core rejected the readiness probe",
                        ));
                    }
                }
                _ => break,
            }
            send(notify, b"READY=1", SendFlags::NOSIGNAL)?;
            return Ok(());
        }
        filled = end;
    }
    Err(io::Error::other(
        "service did not publish a complete Unix socket address",
    ))
}

fn launch_dbus(notify: BorrowedFd<'_>) -> io::Result<()> {
    match fs::DirBuilder::new().mode(0o755).create("/run/dbus") {
        Ok(()) => (),
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
            let directory = fs::symlink_metadata("/run/dbus")?;
            if !directory.is_dir() || directory.uid() != 0 || directory.mode() & 0o022 != 0 {
                return Err(io::Error::other("unsafe /run/dbus directory"));
            }
        }
        Err(err) => return Err(err),
    }
    let writer = announcement_pipe(notify, "--relay-dbus")?;
    Err(Command::new("/usr/bin/dbus-daemon")
        .args(["--system", "--nofork", "--nopidfile", "--nosyslog"])
        .arg(format!("--print-address={}", writer.as_raw_fd()))
        .env_remove("RYNIT_NOTIFY_FD")
        .exec())
}

fn launch_pipewire(notify: BorrowedFd<'_>) -> io::Result<()> {
    let writer = announcement_pipe(notify, "--relay-pipewire")?;
    Err(Command::new("/usr/bin/pipewire")
        .env("PIPEWIRE_NOTIFICATION_FD", writer.as_raw_fd().to_string())
        .env_remove("RYNIT_NOTIFY_FD")
        .exec())
}

fn announcement_pipe(notify: BorrowedFd<'_>, relay: &str) -> io::Result<OwnedFd> {
    let (reader, writer) = pipe_with(PipeFlags::CLOEXEC)?;
    Command::new("/proc/self/exe")
        .arg(relay)
        .stdin(Stdio::from(reader))
        .spawn()?;
    fcntl_setfd(notify, FdFlags::CLOEXEC)?;
    fcntl_setfd(&writer, FdFlags::empty())?;
    Ok(writer)
}

fn wayland_ready(notify: BorrowedFd<'_>) -> io::Result<()> {
    fcntl_setfd(notify, FdFlags::CLOEXEC)?;
    let result = Command::new("/usr/bin/wayland-info").output()?;
    let summary = std::str::from_utf8(&result.stdout).map_err(io::Error::other)?;
    if !result.status.success()
        || !["wl_compositor", "xdg_wm_base", "wl_output"]
            .iter()
            .all(|name| {
                summary.lines().any(|line| {
                    line.trim_start()
                        .strip_prefix("interface: '")
                        .and_then(|line| line.split_once('\''))
                        .is_some_and(|(interface, _)| interface == *name)
                })
            })
    {
        return Err(io::Error::other(
            "Wayland registry is missing a compositor, shell or output",
        ));
    }
    send(notify, b"READY=1", SendFlags::NOSIGNAL)?;
    Ok(())
}

fn wireplumber_ready() -> io::Result<()> {
    let mut monitor = Command::new("/usr/bin/stdbuf")
        .args(["-oL", "/usr/bin/pw-mon", "--color=never"])
        .stdout(Stdio::piped())
        .spawn()?;
    let ready = monitor
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("PipeWire monitor stdout missing"))
        .and_then(|pipe| {
            BufReader::new(pipe)
                .lines()
                .find(|line| match line {
                    Ok(line) => line
                        .trim_start()
                        .starts_with("application.name = \"WirePlumber\""),
                    Err(_) => true,
                })
                .transpose()
        });
    let _ = monitor.kill();
    monitor.wait()?;
    if ready?.is_none() {
        return Err(io::Error::other(
            "PipeWire monitor ended before WirePlumber registered",
        ));
    }
    Ok(())
}

fn launch_notifying(notify: BorrowedFd<'_>, program: &str) -> io::Result<()> {
    let runtime = Path::new("/run/rynit/notify");
    match fs::DirBuilder::new().mode(0o700).create(runtime) {
        Ok(()) => (),
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
            let directory = fs::symlink_metadata(runtime)?;
            if !directory.is_dir()
                || directory.uid() != geteuid().as_raw()
                || directory.mode() & 0o077 != 0
            {
                return Err(io::Error::other("unsafe service notification directory"));
            }
        }
        Err(err) => return Err(err),
    }
    let receiver = socket_with(
        AddressFamily::UNIX,
        SocketType::DGRAM,
        SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
        None,
    )?;
    sockopt::set_socket_passcred(&receiver, true)?;
    let path = notification_path(rustix::process::getpid());
    bind(&receiver, &SocketAddrUnix::new(&path)?)?;
    if let Err(err) = Command::new("/proc/self/exe")
        .args(["--relay-notify", &std::process::id().to_string()])
        .stdin(Stdio::from(receiver))
        .spawn()
    {
        let _ = fs::remove_file(&path);
        return Err(err);
    }
    fcntl_setfd(notify, FdFlags::CLOEXEC)?;
    Err(Command::new(program)
        .env("NOTIFY_SOCKET", path)
        .env_remove("RYNIT_NOTIFY_FD")
        .exec())
}

fn notification_path(pid: Pid) -> PathBuf {
    Path::new("/run/rynit/notify").join(pid.as_raw_nonzero().to_string())
}

fn relay_notify(receiver: BorrowedFd<'_>, notify: BorrowedFd<'_>, parent: Pid) -> io::Result<()> {
    let parent_fd = pidfd_open(parent, PidfdFlags::empty())?;
    if getppid() != Some(parent) {
        return Err(io::Error::other("notifying process exited"));
    }
    let mut fds = [
        PollFd::new(&receiver, PollFlags::IN),
        PollFd::new(&parent_fd, PollFlags::IN),
    ];
    let deadline = Instant::now() + std::time::Duration::from_secs(15);
    let mut message = [0; 1024];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let remaining = Timespec::try_from(left).map_err(io::Error::other)?;
        if left.is_zero() || poll(&mut fds, Some(&remaining))? == 0 {
            return Err(io::Error::other("readiness notification timed out"));
        }
        if !fds[1].revents().is_empty() {
            return Err(io::Error::other("notifying process exited"));
        }
        if rynit::notify::receive(receiver, &mut message, parent, geteuid())?.ready {
            send(notify, b"READY=1", SendFlags::NOSIGNAL)?;
            return Ok(());
        }
    }
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("rynit-service-ready: {err}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Address, relay_address, relay_seatd};
    use std::os::fd::AsFd;
    use std::os::unix::net::UnixDatagram;

    #[test]
    fn seatd_requires_one_newline_and_eof() {
        let (manager, helper) = UnixDatagram::pair().unwrap();
        manager.set_nonblocking(true).unwrap();
        for malformed in [&b""[..], &b"x"[..], &b"\nextra"[..]] {
            assert!(relay_seatd(malformed, helper.as_fd()).is_err());
            assert_eq!(
                manager.recv(&mut [0; 16]).unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock
            );
        }
        relay_seatd(&b"\n"[..], helper.as_fd()).unwrap();
        let mut message = [0; 16];
        let size = manager.recv(&mut message).unwrap();
        assert_eq!(&message[..size], b"READY=1");
    }

    #[test]
    fn only_a_complete_bounded_unix_address_announces_readiness() {
        let (manager, helper) = UnixDatagram::pair().unwrap();
        manager.set_nonblocking(true).unwrap();
        let mut message = [0; 32];
        for invalid in [
            &b"tcp:host=127.0.0.1\n"[..],
            &b"unix:path=/run/dbus/system_bus_socket"[..],
            &[b'x'; 1024][..],
        ] {
            assert!(relay_address(invalid, Address::Dbus, helper.as_fd()).is_err());
            assert_eq!(
                manager.recv(&mut message).unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock
            );
        }
        relay_address(
            &b"unix:path=/run/dbus/system_bus_socket\n"[..],
            Address::Dbus,
            helper.as_fd(),
        )
        .unwrap();
        let length = manager.recv(&mut message).unwrap();
        assert_eq!(&message[..length], b"READY=1");
    }
}
