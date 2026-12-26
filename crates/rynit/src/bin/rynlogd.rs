use rustix::event::{PollFd, PollFlags, poll};
use rustix::net::{self, AddressFamily, SendFlags, SocketAddrUnix, SocketFlags, SocketType};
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
    let mut sync = false;
    let mut syslog = None;
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--user" => user = true,
            "--sync" => sync = true,
            "--help" | "-h" => {
                println!(
                    "Usage: rynlogd [--user] [--sync] [--segment-size=SIZE] [--max-size=SIZE] [--syslog-socket=PATH]"
                );
                return Ok(());
            }
            opt if opt.starts_with("--segment-size=") => segment = log_store::size(&opt[15..])?,
            opt if opt.starts_with("--max-size=") => maximum = log_store::size(&opt[11..])?,
            opt if opt.starts_with("--syslog-socket=") => {
                syslog = Some(Syslog::new(Path::new(&opt[16..]))?);
            }
            _ => return Err(io::Error::other(format!("unsupported option {arg}"))),
        }
    }
    let mut writer = Writer::open(
        log_store::path(user)?,
        log_store::boot_id()?,
        segment,
        maximum,
        sync,
    )?;
    let signal = termination_fd()?;
    let mut caught_up = false;
    let mut ready = false;
    let mut response = Vec::new();
    loop {
        let command = if caught_up { "logs-wait" } else { "logs-fetch" };
        let cursor = writer.cursor;
        let control = ipc::send_request(user, command, &cursor.request())?;
        let mut descriptors = [
            PollFd::new(&signal, PollFlags::IN),
            PollFd::new(&control, PollFlags::IN),
        ];
        loop {
            match poll(&mut descriptors, None) {
                Ok(_) => break,
                Err(rustix::io::Errno::INTR) => continue,
                Err(err) => return Err(err.into()),
            }
        }
        let stopping = descriptors[0].revents().contains(PollFlags::IN);
        if stopping && !descriptors[1].revents().contains(PollFlags::IN) {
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
        writer.append(batch)?;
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
