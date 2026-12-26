//! Translate the native listener handoff without involving the manager.

use rustix::fd::{AsRawFd, BorrowedFd, OwnedFd, RawFd};
use rustix::io::{self as linux_io, FdFlags};
use rustix::net::{AddressFamily, SocketType, sockopt};
use std::io;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, ExitCode};

const FIRST_LISTENER: RawFd = 3;
const MAX_LISTENERS: usize = 16;
const MAX_NAME: usize = 96;
const MAX_MANIFEST: usize = MAX_LISTENERS * (MAX_NAME + 12);

struct Listener<'a> {
    name: &'a str,
    fd: RawFd,
}

fn manifest(value: &str) -> io::Result<Vec<Listener<'_>>> {
    if value.len() > MAX_MANIFEST {
        return Err(invalid("listener manifest is too long"));
    }
    let mut result: Vec<Listener<'_>> = Vec::new();
    for entry in value.split(',') {
        let (name, fd) = entry
            .split_once('=')
            .ok_or_else(|| invalid("invalid listener manifest entry"))?;
        if result.len() == MAX_LISTENERS
            || name.len() > MAX_NAME
            || !name
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
            || !name.ends_with(".socket")
            || name.contains("..")
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-@".contains(&b))
        {
            return Err(invalid("invalid listener name or count"));
        }
        let fd = descriptor(fd)?;
        if result
            .iter()
            .any(|entry| entry.name == name || entry.fd == fd)
        {
            return Err(invalid("duplicate listener name or descriptor"));
        }
        result.push(Listener { name, fd });
    }
    Ok(result)
}

fn descriptor(value: &str) -> io::Result<RawFd> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid("invalid descriptor number"));
    }
    value
        .parse()
        .ok()
        .filter(|&fd| fd >= FIRST_LISTENER)
        .ok_or_else(|| invalid("invalid descriptor number"))
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn fd_flags(fd: RawFd) -> io::Result<FdFlags> {
    // SAFETY: F_GETFD consumes only an integer and accepts closed fd numbers.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
    if flags < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(FdFlags::from_bits_retain(flags as _))
}

fn check_listener(number: RawFd) -> io::Result<()> {
    fd_flags(number)?;
    // SAFETY: the fd is open and the single-threaded adapter performs no
    // replacement or close operation while it is borrowed.
    let fd = unsafe { BorrowedFd::borrow_raw(number) };
    let kind = sockopt::socket_type(fd)?;
    let valid = matches!(
        sockopt::socket_domain(fd)?,
        AddressFamily::UNIX | AddressFamily::INET | AddressFamily::INET6
    ) && match kind {
        SocketType::STREAM => sockopt::socket_acceptconn(fd)?,
        SocketType::DGRAM => true,
        _ => false,
    };
    if !valid {
        return Err(invalid("descriptor is not a supported listener"));
    }
    Ok(())
}

fn check_notify(number: RawFd) -> io::Result<()> {
    fd_flags(number)?;
    // SAFETY: this inspection is sequential with every descriptor change.
    let fd = unsafe { BorrowedFd::borrow_raw(number) };
    if sockopt::socket_domain(fd)? != AddressFamily::UNIX
        || sockopt::socket_type(fd)? != SocketType::DGRAM
    {
        return Err(invalid("invalid Rynit notification descriptor"));
    }
    Ok(())
}

fn duplicate(number: RawFd, minimum: RawFd) -> io::Result<OwnedFd> {
    // SAFETY: callers validated all source fds and have yet to remap them.
    Ok(linux_io::fcntl_dupfd_cloexec(
        unsafe { BorrowedFd::borrow_raw(number) },
        minimum,
    )?)
}

fn cloexec(number: RawFd, enabled: bool) -> io::Result<()> {
    // SAFETY: callers only use open descriptors and FD flags. fcntl also
    // returns EBADF for a closed fd without touching other descriptors.
    if unsafe {
        libc::fcntl(
            number,
            libc::F_SETFD,
            if enabled { libc::FD_CLOEXEC } else { 0 },
        )
    } < 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn install(listeners: &[Listener<'_>], notify: Option<RawFd>) -> io::Result<Option<OwnedFd>> {
    let slots = FIRST_LISTENER..FIRST_LISTENER + listeners.len() as RawFd;
    for entry in listeners {
        check_listener(entry.fd)?;
    }
    if let Some(fd) = notify {
        if listeners.iter().any(|entry| entry.fd == fd) {
            return Err(invalid("listener and notifier use the same descriptor"));
        }
        check_notify(fd)?;
    }
    for target in slots.clone() {
        if Some(target) == notify || listeners.iter().any(|entry| entry.fd == target) {
            continue;
        }
        match fd_flags(target) {
            Err(error) if error.raw_os_error() == Some(libc::EBADF) => {}
            Err(error) => return Err(error),
            Ok(_) => return Err(invalid("listener slot contains an unrelated descriptor")),
        }
    }

    // Save sources that could be overwritten by a different destination.
    // A source outside the target range can be copied directly.
    let staged = slots
        .clone()
        .zip(listeners)
        .map(|(target, entry)| {
            (entry.fd != target && slots.contains(&entry.fd))
                .then(|| duplicate(entry.fd, slots.end))
                .transpose()
        })
        .collect::<io::Result<Vec<_>>>()?;
    let moved_notify = notify
        .filter(|fd| slots.contains(fd))
        .map(|fd| duplicate(fd, slots.end))
        .transpose()?;

    for ((target, entry), saved) in slots.clone().zip(listeners).zip(&staged) {
        let source = saved.as_ref().map_or(entry.fd, AsRawFd::as_raw_fd);
        if source == target {
            cloexec(target, false)?;
        // SAFETY: source is open and this process owns the target slot.
        } else if unsafe { libc::dup2(source, target) } < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    for entry in listeners {
        if !slots.contains(&entry.fd) {
            cloexec(entry.fd, true)?;
        }
    }
    if let Some(fd) = moved_notify.as_ref().map(AsRawFd::as_raw_fd).or(notify) {
        cloexec(fd, false)?;
    }
    Ok(moved_notify)
}

fn run() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let mode = args.next();
    if mode.as_deref().is_some_and(|arg| arg == "--help") {
        println!("Usage: rynit-sd-listen -- /absolute/path/to/daemon [ARG...]");
        return Ok(());
    }
    if mode.as_deref().is_none_or(|arg| arg != "--") {
        return Err(invalid("expected -- before the daemon executable"));
    }
    let executable = args
        .next()
        .filter(|path| Path::new(path).is_absolute())
        .ok_or_else(|| invalid("expected an absolute daemon path"))?;
    let value =
        std::env::var("RYNIT_LISTEN_FDS").map_err(|_| invalid("missing RYNIT_LISTEN_FDS"))?;
    let listeners = manifest(&value)?;
    let notify = std::env::var_os("RYNIT_NOTIFY_FD")
        .map(|value| {
            descriptor(
                value
                    .to_str()
                    .ok_or_else(|| invalid("invalid RYNIT_NOTIFY_FD"))?,
            )
        })
        .transpose()?;
    let guard = install(&listeners, notify)?;
    let names = listeners
        .iter()
        .map(|entry| entry.name)
        .collect::<Vec<_>>()
        .join(":");
    let mut command = Command::new(executable);
    command
        .args(args)
        .env("LISTEN_PID", std::process::id().to_string())
        .env("LISTEN_FDS", listeners.len().to_string())
        .env("LISTEN_FDNAMES", names)
        .env_remove("LISTEN_PIDFDID")
        .env_remove("RYNIT_LISTEN_FDS");
    if let Some(fd) = &guard {
        command.env("RYNIT_NOTIFY_FD", fd.as_raw_fd().to_string());
    }
    Err(command.exec())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("rynit-sd-listen: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_and_repeated_manifest_fields() {
        let valid = manifest("zz.socket=8,a.socket=4").unwrap();
        assert_eq!((valid[0].name, valid[1].fd), ("zz.socket", 4));
        for value in [
            "",
            "x.socket=2",
            "x.socket=+4",
            "a:bad.socket=3",
            "x.service=3",
            "x.socket=3,x.socket=4",
            "a.socket=3,b.socket=3",
            "x.socket=3,",
            "x..e.socket=5",
            "x.socket=999999999999999999",
        ] {
            assert!(manifest(value).is_err(), "{value}");
        }
        let too_many = (0..17)
            .map(|id| format!("s{id}.socket={}", id + 3))
            .collect::<Vec<_>>()
            .join(",");
        assert!(manifest(&too_many).is_err());
    }
}
