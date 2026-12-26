use super::{ChildRole, Manager, child::Process};
use rustix::fd::{AsFd, AsRawFd, OwnedFd};
use rustix::fs::{self, FileType, Mode, OFlags, ResolveFlags, Stat};
use rustix::process::{self, Pid, PidfdFlags, WaitId, WaitIdOptions as W};
use std::fs::File;
use std::io::{self, Read};
use std::path::{Component, Path};

const PID_BYTES: usize = 32;
const DIRECTORY: OFlags = OFlags::PATH.union(OFlags::DIRECTORY).union(OFlags::CLOEXEC);
const RESOLVE: ResolveFlags = ResolveFlags::BENEATH
    .union(ResolveFlags::NO_XDEV)
    .union(ResolveFlags::NO_SYMLINKS);

pub(super) struct PidFileSnapshot {
    runtime: OwnedFd,
    owner: u32,
    previous: Option<Stat>,
}

impl PidFileSnapshot {
    pub(super) fn runtime_fd(&self) -> i32 {
        self.runtime.as_raw_fd()
    }
}

impl PidFileSnapshot {
    pub(super) fn new(path: &Path, owner: u32) -> io::Result<Self> {
        let runtime = fs::open("/run", DIRECTORY | OFlags::NOFOLLOW, Mode::empty())?;
        let root = fs::fstat(&runtime)?;
        if root.st_uid != 0
            || root.st_mode & 0o022 != 0
            || fs::fstatfs(&runtime)?.f_type != linux_raw_sys::general::TMPFS_MAGIC as _
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "PIDFile requires a trusted tmpfs at /run",
            ));
        }
        let mut snapshot = Self {
            runtime,
            owner,
            previous: None,
        };
        match snapshot.open(path) {
            Ok((_, stat)) => snapshot.previous = Some(stat),
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err),
        }
        Ok(snapshot)
    }

    fn open(&self, path: &Path) -> io::Result<(OwnedFd, Stat)> {
        let subpath = path.strip_prefix("/run").map_err(io::Error::other)?;
        let mut path = subpath.components().peekable();
        let mut directory = None;
        while let Some(Component::Normal(part)) = path.next() {
            let parent = directory.as_ref().unwrap_or(&self.runtime);
            if path.peek().is_none() {
                // O_PATH lets us validate the inode before opening it for I/O.
                let fd = fs::openat2(
                    parent,
                    part,
                    OFlags::PATH | OFlags::CLOEXEC,
                    Mode::empty(),
                    RESOLVE,
                )?;
                let stat = fs::fstat(&fd)?;
                self.check_file(&stat)?;
                return Ok((fd, stat));
            }
            let next = fs::openat2(parent, part, DIRECTORY, Mode::empty(), RESOLVE)?;
            let stat = fs::fstat(&next)?;
            if !self.trusted(&stat) {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "unsafe PIDFile directory",
                ));
            }
            directory = Some(next);
        }
        Err(io::Error::other("missing PIDFile name"))
    }

    fn trusted(&self, stat: &Stat) -> bool {
        (stat.st_uid == 0 || stat.st_uid == self.owner) && stat.st_mode & 0o022 == 0
    }

    fn check_file(&self, stat: &Stat) -> io::Result<()> {
        if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile
            || stat.st_nlink != 1
            || !self.trusted(stat)
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "PIDFile must be a trusted, single-link regular file",
            ));
        }
        Ok(())
    }

    fn read_pid(&self, path: &Path) -> io::Result<Pid> {
        let (handle, before) = self.open(path)?;
        if self.previous.is_some_and(|old| same_version(&old, &before)) {
            return Err(io::Error::other("launcher did not refresh PIDFile"));
        }
        // The fd names the validated inode even if the pathname is replaced.
        let file = fs::open(
            format!("/proc/self/fd/{}", handle.as_raw_fd()),
            OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )?;
        let mut bytes = [0; PID_BYTES + 1];
        let mut reader = File::from(file);
        let used = reader.read(&mut bytes)?;
        let after = fs::fstat(&reader)?;
        self.check_file(&after)?;
        if used > PID_BYTES || !same_version(&before, &after) || after.st_size != used as _ {
            return Err(io::Error::other("oversized or changing PIDFile"));
        }
        parse_pid(&bytes[..used])
    }
}

fn same_version(a: &Stat, b: &Stat) -> bool {
    (a.st_dev, a.st_ino, a.st_ctime, a.st_ctime_nsec, a.st_size)
        == (b.st_dev, b.st_ino, b.st_ctime, b.st_ctime_nsec, b.st_size)
}

fn parse_pid(bytes: &[u8]) -> io::Result<Pid> {
    let number = std::str::from_utf8(bytes)
        .map_err(io::Error::other)?
        .trim_ascii();
    if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(io::Error::other("PIDFile must contain one decimal PID"));
    }
    number
        .parse::<i32>()
        .ok()
        .filter(|&pid| pid > 1)
        .and_then(Pid::from_raw)
        .ok_or_else(|| io::Error::other("invalid PIDFile process ID"))
}

impl Manager {
    pub(super) fn adopt_forking(&mut self, id: usize, launcher: &mut Process) -> io::Result<()> {
        let snapshot = launcher
            .handoff
            .take()
            .ok_or_else(|| io::Error::other("missing PIDFile snapshot"))?;
        let path = self.graph.units[id]
            .pid_file
            .as_deref()
            .ok_or_else(|| io::Error::other("missing PIDFile"))?;
        let group = launcher
            .group
            .as_ref()
            .ok_or_else(|| io::Error::other("missing service cgroup"))?;
        let pid = snapshot.read_pid(path)?;
        if pid == launcher.pid || self.pids.contains_key(&pid) {
            return Err(io::Error::other(
                "PIDFile names a launcher or an already supervised process",
            ));
        }
        let pidfd = process::pidfd_open(pid, PidfdFlags::empty())?;
        if !group.contains(pid)? {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "PIDFile process is outside the service cgroup",
            ));
        }
        // Only pin an adopted child. Unlike a PID lookup on its own, a
        // successful waitid check on the pidfd cannot refer to a recycled
        // PID. Only this event loop can subsequently reap the child.
        match process::waitid(
            WaitId::PidFd(pidfd.as_fd()),
            W::EXITED | W::NOHANG | W::NOWAIT,
        ) {
            Ok(None) => {}
            Ok(Some(_)) => return Err(io::Error::other("PIDFile daemon already exited")),
            Err(err) => {
                return Err(io::Error::other(format!(
                    "PIDFile daemon was not adopted by PID 1: {err}"
                )));
            }
        }
        launcher.become_daemon(pid, pidfd);
        self.pids.insert(pid, (id, ChildRole::Main));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_positive_non_init_decimal_pids() {
        assert_eq!(parse_pid(b"12345\n").unwrap().as_raw_pid(), 12345);
        for invalid in [
            b"1".as_slice(),
            b"0",
            b"-9",
            b"2\n3",
            b"+5",
            b"\0",
            b"2147483648",
        ] {
            assert!(parse_pid(invalid).is_err());
        }
    }
}
