//! Guest-only fault injection at the kernel's executable permission check.

use rustix::fd::{BorrowedFd, FromRawFd};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};

const SOCKET: &str = "/run/rynit-launch-gate/control";
const EVENT: &str = "/run/rynit-launch-gate/event";

pub(super) fn serve() -> io::Result<()> {
    if rustix::process::geteuid().as_raw() != 0
        || fs::read_to_string("/sys/class/dmi/id/product_name")?.trim() != "RynitLab"
    {
        return Err(io::Error::other(
            "executable permission gate requires the Artix lab guest",
        ));
    }
    // SAFETY: flags select a permission fanotify group, which is used only
    // for the disposable test executable below.
    let fd = unsafe {
        libc::fanotify_init(
            libc::FAN_CLASS_CONTENT | libc::FAN_CLOEXEC,
            (libc::O_RDONLY | libc::O_CLOEXEC) as u32,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: fanotify_init returned a new owned descriptor.
    let mut watcher = unsafe { File::from_raw_fd(fd) };
    // SAFETY: the pathname is a NUL-terminated constant naming the copy in
    // the test guest. No directory-wide or filesystem-wide mark is requested.
    if unsafe {
        libc::fanotify_mark(
            fd,
            libc::FAN_MARK_ADD,
            libc::FAN_OPEN_EXEC_PERM,
            libc::AT_FDCWD,
            c"/run/rynit-launch-gate/blocked".as_ptr(),
        )
    } < 0
    {
        return Err(io::Error::last_os_error());
    }
    let control = UnixListener::bind(SOCKET)?;
    let notification_fd = std::env::var("RYNIT_NOTIFY_FD")
        .ok()
        .and_then(|value| value.parse::<i32>().ok())
        .filter(|fd| *fd >= 3)
        .ok_or_else(|| io::Error::other("missing readiness descriptor"))?;
    // SAFETY: F_GETFD validates the fd before borrowing it. This process
    // leaves the notification endpoint open until it exits.
    if unsafe { libc::fcntl(notification_fd, libc::F_GETFD) } < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: F_GETFD just confirmed this inherited descriptor is open, and
    // this fixture keeps the notification endpoint open through the borrow.
    let notifier = unsafe { BorrowedFd::borrow_raw(notification_fd) };
    rustix::net::send(notifier, b"READY=1", rustix::net::SendFlags::NOSIGNAL)?;

    for number in 1.. {
        let mut packet = [0u8; size_of::<libc::fanotify_event_metadata>()];
        watcher.read_exact(&mut packet)?;
        // SAFETY: the kernel filled this buffer with a fixed UAPI record
        // containing only integer fields. It need not be aligned.
        let event = unsafe {
            packet
                .as_ptr()
                .cast::<libc::fanotify_event_metadata>()
                .read_unaligned()
        };
        if event.vers != libc::FANOTIFY_METADATA_VERSION
            || event.event_len as usize != packet.len()
            || event.mask != libc::FAN_OPEN_EXEC_PERM
            || event.fd < 0
            || event.pid <= 1
        {
            return Err(io::Error::other("unexpected executable permission event"));
        }
        // SAFETY: the kernel transferred the fresh event fd to this process.
        let descriptor = unsafe { File::from_raw_fd(event.fd) };
        fs::write(EVENT, format!("{number} {}\n", event.pid))?;
        let (mut caller, _) = control.accept()?;
        let mut decision = [0; 1];
        caller.read_exact(&mut decision)?;
        let response = libc::fanotify_response {
            fd: descriptor.as_raw_fd(),
            response: match decision[0] {
                b'a' => libc::FAN_ALLOW,
                b'd' => libc::FAN_DENY,
                _ => return Err(io::Error::other("invalid permission decision")),
            },
        };
        // SAFETY: fanotify_response consists of initialized integer fields,
        // and the byte view is used only while response is alive.
        let bytes = unsafe {
            std::slice::from_raw_parts((&raw const response).cast(), size_of_val(&response))
        };
        match watcher.write_all(bytes) {
            Ok(()) => (),
            Err(error) if error.raw_os_error() == Some(libc::ENOENT) => (),
            Err(error) => return Err(error),
        }
        caller.write_all(b"ok")?;
    }
    Ok(())
}

pub(super) fn release(decision: &str) -> io::Result<()> {
    let mut peer = UnixStream::connect(SOCKET)?;
    peer.write_all(decision.as_bytes())?;
    let mut reply = [0; 2];
    peer.read_exact(&mut reply)?;
    if reply == *b"ok" {
        Ok(())
    } else {
        Err(io::Error::other(
            "permission gate did not confirm the decision",
        ))
    }
}
