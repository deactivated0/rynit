use rustix::event::{PollFd, PollFlags, poll};
use rustix::net::{self, AddressFamily, SendFlags, SocketAddrUnix, SocketFlags, SocketType};
use rustix::time::Timespec;
use rynit::{
    ipc,
    log_protocol::{Batch, Entry},
    log_store::{self, Writer},
};
use std::fmt::Write;
use std::io;
use std::os::fd::{BorrowedFd, FromRawFd, OwnedFd};
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, SystemTime};

struct Syslog {
    socket: OwnedFd,
    address: SocketAddrUnix,
    packet: String,
}

impl Syslog {
    fn new(path: &Path) -> io::Result<Self> {
        if !path.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "syslog socket path must be absolute",
            ));
        }
        let address = SocketAddrUnix::new(path)?;
        let socket = net::socket_with(
            AddressFamily::UNIX,
            SocketType::DGRAM,
            SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
            None,
        )?;
        Ok(Self {
            socket,
            address,
            packet: String::new(),
        })
    }

    fn forward(&mut self, records: &str) {
        for line in records.lines() {
            // Batch::parse already verified the complete IPC frame.
            let Ok(entry) = Entry::parse(line) else { break };
            let priority = match entry.priority {
                "err" => 11,
                "warning" => 12,
                _ => 14,
            };
            self.packet.clear();
            // RFC 5424 user facility. Each datagram is one message.
            let _ = write!(
                self.packet,
                "<{priority}>1 - - rynit - - - \u{feff}{}: {}",
                entry.unit, entry.message,
            );
            if net::sendto(
                &self.socket,
                self.packet.as_bytes(),
                SendFlags::NOSIGNAL,
                &self.address,
            )
            .is_err()
            {
                // Local history is already written. Revisit the socket on
                // the next batch without queuing retries or logging a loop.
                break;
            }
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("rynlogd: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> io::Result<()> {
    let mut user = false;
    let mut segment = log_store::DEFAULT_SEGMENT;
    let mut maximum = log_store::DEFAULT_MAX;
    let mut max_age = None;
    let mut sync = false;
    let mut syslog = None;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--user" => user = true,
            "--sync" => sync = true,
            "--help" | "-h" => {
                println!(
                    "Usage: rynlogd [--user] [--sync] [--segment-size=SIZE] [--max-size=SIZE] [--max-age=AGE] [--syslog-socket=PATH]"
                );
                return Ok(());
            }
            opt if opt.starts_with("--segment-size=") => segment = log_store::size(&opt[15..])?,
            opt if opt.starts_with("--max-size=") => maximum = log_store::size(&opt[11..])?,
            opt if opt.starts_with("--max-age=") => {
                max_age = Some(log_store::duration(&opt[10..])?)
            }
            opt if opt.starts_with("--syslog-socket=") => {
                syslog = Some(Syslog::new(Path::new(&opt[16..]))?);
            }
            _ => return Err(io::Error::other(format!("unsupported option {arg}"))),
        }
    }
    let archive = log_store::path(user)?;
    let mut writer = Writer::open(
        archive.clone(),
        log_store::boot_id()?,
        segment,
        maximum,
        sync,
    )?;
    let mut expire_at = if let Some(age) = max_age {
        let (removed, remaining) = log_store::vacuum_age(&archive, age)?;
        if removed > 0 {
            eprintln!("rynlogd: expired {removed} bytes; {remaining} bytes remain");
        }
        log_store::next_expiration(&archive, age)?
    } else {
        None
    };
    let signal = termination_fd()?;
    let mut caught_up = false;
    let mut ready = false;
    let mut response = Vec::new();
    loop {
        let command = if caught_up { "logs-wait" } else { "logs-fetch" };
        let cursor = writer.cursor;
        let control = ipc::send_request(user, command, &cursor.request())?;
        let (stopping, readable) = loop {
            let mut descriptors = [
                PollFd::new(&signal, PollFlags::IN),
                PollFd::new(&control, PollFlags::IN),
            ];
            let timeout = expire_at.map(timeout_until);
            match poll(&mut descriptors, timeout.as_ref()) {
                Ok(0) => {
                    if let Some(age) = max_age {
                        let (removed, remaining) = log_store::vacuum_age(&archive, age)?;
                        if removed > 0 {
                            eprintln!("rynlogd: expired {removed} bytes; {remaining} bytes remain");
                        }
                        expire_at = log_store::next_expiration(&archive, age)?;
                    }
                    continue;
                }
                Ok(_) => {
                    break (
                        descriptors[0].revents().contains(PollFlags::IN),
                        descriptors[1].revents().contains(PollFlags::IN),
                    );
                }
                Err(rustix::io::Errno::INTR) => continue,
                Err(err) => return Err(err.into()),
            }
        };
        if stopping && !readable {
            return writer.finish();
        }
        let (code, body) = ipc::receive_into(control, &mut response)?;
        if code != 0 {
            return Err(io::Error::other(body.trim().to_owned()));
        }
        let batch = Batch::parse(body, cursor)?;
        let available = batch.available;
        if batch.lost > 0 {
            eprintln!(
                "rynlogd: {} records fell out of the supervisor ring before archival",
                batch.lost
            );
        }
        let records = batch.records;
        let active_before = writer.active_segment_id();
        writer.append(batch)?;
        if let Some(age) = max_age
            && writer.active_segment_id() != active_before
        {
            expire_at = log_store::next_expiration(&archive, age)?;
        }
        if ready && let Some(syslog) = &mut syslog {
            syslog.forward(records);
        }
        if stopping {
            return writer.finish();
        }
        caught_up = writer.cursor.seq == available;
        if caught_up && !ready {
            notify_ready()?;
            ready = true;
        }
    }
}

fn timeout_until(deadline: SystemTime) -> Timespec {
    // Bound the wait to a day for portability. With age retention enabled,
    // this is the only extra wakeup when the next expiry is farther away.
    let remaining = deadline
        .duration_since(SystemTime::now())
        .unwrap_or_default()
        .min(Duration::from_secs(24 * 60 * 60));
    Timespec {
        tv_sec: remaining.as_secs() as i64,
        tv_nsec: remaining.subsec_nanos().into(),
    }
}

fn notify_ready() -> io::Result<()> {
    let Ok(fd) = std::env::var("RYNIT_NOTIFY_FD") else {
        return Ok(());
    };
    let fd = fd
        .parse::<i32>()
        .ok()
        .filter(|&fd| fd > 2)
        .ok_or_else(|| io::Error::other("invalid readiness descriptor"))?;
    // SAFETY: fcntl verifies that the inherited descriptor is open. This
    // single-threaded worker does not close it while sending the datagram.
    let fd = unsafe {
        if libc::fcntl(fd, libc::F_GETFD) < 0 {
            return Err(io::Error::last_os_error());
        }
        BorrowedFd::borrow_raw(fd)
    };
    rustix::net::send(fd, b"READY=1", rustix::net::SendFlags::NOSIGNAL)?;
    Ok(())
}

fn termination_fd() -> io::Result<OwnedFd> {
    // SAFETY: initialize the signal set before using it, then transfer the
    // unique descriptor on success. The writer polls it alongside IPC.
    unsafe {
        let mut mask = std::mem::zeroed();
        libc::sigemptyset(&mut mask);
        libc::sigaddset(&mut mask, libc::SIGTERM);
        libc::sigaddset(&mut mask, libc::SIGINT);
        if libc::sigprocmask(libc::SIG_BLOCK, &mask, std::ptr::null_mut()) < 0 {
            return Err(io::Error::last_os_error());
        }
        let fd = libc::signalfd(-1, &mask, libc::SFD_CLOEXEC | libc::SFD_NONBLOCK);
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(OwnedFd::from_raw_fd(fd))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expiry_wait_is_zero_when_due_and_bounded_for_long_retention() {
        let due = timeout_until(SystemTime::UNIX_EPOCH);
        assert_eq!(due.tv_sec, 0);
        assert_eq!(due.tv_nsec, 0);

        let far = timeout_until(SystemTime::now() + Duration::from_secs(30 * 24 * 60 * 60));
        assert_eq!(far.tv_sec, 24 * 60 * 60);
        assert_eq!(far.tv_nsec, 0);
    }
}
