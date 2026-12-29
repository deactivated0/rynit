//! Exec confirmation for the single-threaded manager's asynchronous launcher.

use rustix::fd::{AsRawFd, OwnedFd, RawFd};
use rustix::io::{self as sys, Errno};
use rustix::pipe::{PipeFlags, pipe_with};
use rustix::process::Pid;
use std::io;
use std::os::fd::FromRawFd;
use std::os::unix::process::CommandExt;
use std::process::Command;
use std::sync::atomic::{AtomicU8, Ordering};

const CLONE3_UNKNOWN: u8 = 0;
const CLONE3_SUPPORTED: u8 = 1;
const CLONE3_UNAVAILABLE: u8 = 2;
const CLONE_PIDFD: u64 = 0x0000_1000;

static CLONE3_STATE: AtomicU8 = AtomicU8::new(CLONE3_UNKNOWN);
#[cfg(all(feature = "vm-clone3-trace", debug_assertions))]
static CLONE3_TRACE_RECORDED: AtomicU8 = AtomicU8::new(0);

/// Linux's stable clone3 UAPI layout, with every optional field left zero.
#[repr(C)]
#[derive(Default)]
struct CloneArgs {
    flags: u64,
    pidfd: u64,
    child_tid: u64,
    parent_tid: u64,
    exit_signal: u64,
    stack: u64,
    stack_size: u64,
    tls: u64,
    set_tid: u64,
    set_tid_size: u64,
    cgroup: u64,
}

pub(super) struct Spawned {
    pub pid: Pid,
    pub pidfd: Option<OwnedFd>,
}

fn clone3_is_unavailable(error: &io::Error) -> bool {
    matches!(
        error.raw_os_error(),
        Some(libc::ENOSYS)
            | Some(libc::EPERM)
            | Some(libc::EACCES)
            | Some(libc::EINVAL)
            | Some(libc::E2BIG)
    )
}

fn fork_with_pidfd() -> io::Result<(libc::pid_t, Option<OwnedFd>)> {
    if CLONE3_STATE.load(Ordering::Relaxed) != CLONE3_UNAVAILABLE {
        match clone3_with_pidfd() {
            Ok(spawned) => {
                CLONE3_STATE.store(CLONE3_SUPPORTED, Ordering::Relaxed);
                #[cfg(all(feature = "vm-clone3-trace", debug_assertions))]
                if spawned.0 > 0
                    && CLONE3_TRACE_RECORDED
                        .compare_exchange(0, 1, Ordering::Relaxed, Ordering::Relaxed)
                        .is_ok()
                {
                    eprintln!("RYNIT_VM_CLONE3_ATOMIC_PIDFD");
                }
                return Ok(spawned);
            }
            Err(error) if clone3_is_unavailable(&error) => {
                // Remember kernels or sandboxes that cannot use clone3. A
                // failed feature probe must not tax every service launch.
                CLONE3_STATE.store(CLONE3_UNAVAILABLE, Ordering::Relaxed);
            }
            Err(error) => return Err(error),
        }
    }

    // SAFETY: callers run in the single-threaded manager and perform no
    // manager work in the child before exec/_exit. The event loop cannot reap
    // the child before this call returns and registers it.
    let pid = unsafe { libc::fork() };
    if pid < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((pid, None))
}

fn clone3_with_pidfd() -> io::Result<(libc::pid_t, Option<OwnedFd>)> {
    let mut pidfd = -1;
    let mut arguments = CloneArgs {
        flags: CLONE_PIDFD,
        pidfd: (&mut pidfd as *mut libc::c_int) as u64,
        exit_signal: libc::SIGCHLD as u64,
        ..CloneArgs::default()
    };

    // SAFETY: `arguments` has the Linux clone_args ABI layout and remains
    // writable for the duration of the syscall. Its pidfd field points to a
    // live, writable stack integer. No CLONE_VM/CLONE_THREAD flags are set, so
    // the child receives ordinary fork-like address-space semantics. The
    // caller immediately enters its documented exec/_exit-only child path.
    let result = unsafe {
        libc::syscall(
            libc::SYS_clone3,
            &mut arguments as *mut CloneArgs,
            std::mem::size_of::<CloneArgs>(),
        )
    };
    if result < 0 {
        return Err(io::Error::last_os_error());
    }

    let child_pid = result as libc::pid_t;
    if child_pid == 0 {
        return Ok((0, None));
    }

    // CLONE_PIDFD installs the close-on-exec descriptor in the parent as part
    // of process creation. A missing descriptor would violate the kernel ABI;
    // keep supervising by PID rather than losing track of an already-running
    // child if that impossible condition ever occurs.
    let pidfd = (pidfd >= 0).then(|| {
        // SAFETY: on successful CLONE_PIDFD, the kernel returns a fresh owned
        // descriptor in this process through `arguments.pidfd`.
        unsafe { OwnedFd::from_raw_fd(pidfd) }
    });
    Ok((child_pid, pidfd))
}

pub(super) struct Status {
    pub fd: OwnedFd,
    pub unit: usize,
    attempted: bool,
}

impl Status {
    pub(super) fn pipe(unit: usize) -> io::Result<(Self, OwnedFd)> {
        let (fd, writer) = pipe_with(PipeFlags::CLOEXEC | PipeFlags::NONBLOCK)?;
        Ok((
            Self {
                fd,
                unit,
                attempted: false,
            },
            writer,
        ))
    }

    pub(super) fn read(&mut self) -> Option<io::Result<()>> {
        let mut message = [0; size_of::<i32>()];
        loop {
            match sys::read(&self.fd, &mut message[..]) {
                Ok(0) if self.attempted => return Some(Ok(())),
                Ok(0) => return Some(Err(io::Error::other("child exited before attempting exec"))),
                Ok(n) if n == message.len() => {
                    let code = i32::from_ne_bytes(message);
                    if code == 0 && !self.attempted {
                        self.attempted = true;
                    } else if code > 0 {
                        return Some(Err(io::Error::from_raw_os_error(code)));
                    } else {
                        return Some(Err(io::Error::other("invalid exec status record")));
                    }
                }
                Ok(_) => return Some(Err(io::Error::other("short exec status record"))),
                Err(Errno::AGAIN) => return None,
                Err(Errno::INTR) => continue,
                Err(error) => return Some(Err(error.into())),
            }
        }
    }
}

pub(super) fn report(writer: RawFd, code: i32) -> io::Result<()> {
    let bytes = code.to_ne_bytes();
    loop {
        // SAFETY: the writer belongs to this process and the stack buffer is
        // initialized. This record is smaller than PIPE_BUF.
        let written = unsafe { libc::write(writer, bytes.as_ptr().cast(), bytes.len()) };
        if written == bytes.len() as isize {
            return Ok(());
        }
        if written < 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() == Some(libc::EINTR) {
                continue;
            }
            return Err(error);
        }
        return Err(io::Error::from_raw_os_error(libc::EIO));
    }
}

pub(super) fn spawn(mut command: Command, reader: RawFd, writer: OwnedFd) -> io::Result<Spawned> {
    let (pid, pidfd) = fork_with_pidfd()?;
    if pid == 0 {
        // SAFETY: the child inherited the registered read end from the manager.
        unsafe { libc::close(reader) };
        let error = command.exec();
        let _ = report(
            writer.as_raw_fd(),
            error.raw_os_error().unwrap_or(libc::EINVAL),
        );
        // SAFETY: _exit terminates only this forked child.
        unsafe { libc::_exit(125) };
    }
    if pid < 0 {
        return Err(io::Error::last_os_error());
    }
    let pid = Pid::from_raw(pid)
        .ok_or_else(|| io::Error::other("clone3/fork returned an invalid child PID"))?;
    Ok(Spawned { pid, pidfd })
}

pub(super) fn spawn_unconfirmed(mut command: Command) -> io::Result<Spawned> {
    // Type=simple defines readiness at successful fork. Rust's normal
    // Command::spawn waits for execve to succeed, which would accidentally
    // give simple the Type=exec handshake. Use clone3's atomic pidfd when it
    // is available; otherwise keep the fork fallback and let the child report
    // later failure through its exit status.
    let (pid, pidfd) = fork_with_pidfd()?;
    if pid == 0 {
        let _ = command.exec();
        // SAFETY: terminate only the child after exec/pre-exec failure.
        unsafe { libc::_exit(125) };
    }
    if pid < 0 {
        return Err(io::Error::last_os_error());
    }
    let pid = Pid::from_raw(pid)
        .ok_or_else(|| io::Error::other("clone3/fork returned an invalid child PID"))?;
    Ok(Spawned { pid, pidfd })
}

#[cfg(test)]
mod tests {
    use super::{
        CLONE3_STATE, CLONE3_SUPPORTED, CLONE3_UNAVAILABLE, CloneArgs, Status,
        clone3_is_unavailable, fork_with_pidfd, report,
    };
    use rustix::fd::AsRawFd;
    use std::io;
    use std::mem::size_of;
    use std::sync::atomic::Ordering;

    #[test]
    fn exec_status_requires_close_on_exec_eof_after_setup_marker() {
        let (mut status, writer) = Status::pipe(7).unwrap();
        report(writer.as_raw_fd(), 0).unwrap();

        // The pre-exec setup marker alone is not proof that exec succeeded.
        assert!(status.read().is_none());
        drop(writer);
        assert!(status.read().unwrap().is_ok());
    }

    #[test]
    fn exec_status_reports_setup_or_exec_errno_after_setup_marker() {
        let (mut status, writer) = Status::pipe(7).unwrap();
        report(writer.as_raw_fd(), 0).unwrap();
        report(writer.as_raw_fd(), libc::ENOENT).unwrap();
        drop(writer);

        let error = status.read().unwrap().unwrap_err();
        assert_eq!(error.raw_os_error(), Some(libc::ENOENT));
    }

    #[test]
    fn exec_status_reports_pre_exec_errno_without_success_marker() {
        let (mut status, writer) = Status::pipe(7).unwrap();
        report(writer.as_raw_fd(), libc::EACCES).unwrap();
        drop(writer);

        let error = status.read().unwrap().unwrap_err();
        assert_eq!(error.raw_os_error(), Some(libc::EACCES));
    }

    #[test]
    fn exec_status_rejects_exit_before_any_status_record() {
        let (mut status, writer) = Status::pipe(7).unwrap();
        drop(writer);

        let error = status.read().unwrap().unwrap_err();
        assert_eq!(error.to_string(), "child exited before attempting exec");
    }

    #[test]
    fn exec_status_rejects_duplicate_success_markers() {
        let (mut status, writer) = Status::pipe(7).unwrap();
        report(writer.as_raw_fd(), 0).unwrap();
        report(writer.as_raw_fd(), 0).unwrap();
        drop(writer);

        let error = status.read().unwrap().unwrap_err();
        assert_eq!(error.to_string(), "invalid exec status record");
    }

    #[test]
    fn clone_args_matches_linux_uapi_size() {
        assert_eq!(size_of::<CloneArgs>(), 88);
    }

    #[test]
    fn only_compatibility_errors_disable_clone3() {
        for errno in [
            libc::ENOSYS,
            libc::EPERM,
            libc::EACCES,
            libc::EINVAL,
            libc::E2BIG,
        ] {
            assert!(clone3_is_unavailable(&io::Error::from_raw_os_error(errno)));
        }
        for errno in [libc::EAGAIN, libc::ENOMEM, libc::EMFILE, libc::EINTR] {
            assert!(!clone3_is_unavailable(&io::Error::from_raw_os_error(errno)));
        }
    }

    #[test]
    fn process_creation_keeps_atomic_pidfd_when_clone3_is_available() {
        let (pid, pidfd) = fork_with_pidfd().unwrap();
        if pid == 0 {
            // SAFETY: `_exit` avoids running the multithreaded test harness in
            // the forked child and reaps no process other than this child.
            unsafe { libc::_exit(0) };
        }
        assert!(pid > 0);

        let mut status = 0;
        // SAFETY: the child PID was returned by this test's spawn and has not
        // been waited for by any other thread or process.
        let waited = unsafe { libc::waitpid(pid, &mut status, 0) };
        assert_eq!(waited, pid);
        assert!(libc::WIFEXITED(status));
        assert_eq!(libc::WEXITSTATUS(status), 0);

        match CLONE3_STATE.load(Ordering::Relaxed) {
            CLONE3_SUPPORTED => {
                eprintln!("clone3(CLONE_PIDFD) returned an atomic pidfd");
                let fd = pidfd.expect("clone3(CLONE_PIDFD) must return the atomic pidfd");
                // SAFETY: `fd` is an open pidfd owned by this test.
                let flags = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFD) };
                assert!(flags >= 0);
                assert_eq!(flags & libc::FD_CLOEXEC, libc::FD_CLOEXEC);
            }
            CLONE3_UNAVAILABLE => {
                eprintln!("clone3 unavailable; fork fallback passed");
                assert!(pidfd.is_none());
            }
            _ => panic!("process-creation capability was not cached"),
        }
    }
}
