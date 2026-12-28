use rustix::event::{PollFd, PollFlags, poll};
use rustix::net::{self, RecvFlags, SendFlags, SocketFlags, SocketType, sockopt};
use std::io::{self, BufRead, Read, Write};
use std::net::{SocketAddr, TcpStream, UdpSocket};
use std::os::fd::{AsFd, BorrowedFd};
use std::os::unix::net::{UnixDatagram, UnixStream};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub fn serve() -> Result<(), Box<dyn std::error::Error>> {
    serve_with(|| Ok(()))
}

#[allow(dead_code)] // Also compiled as a shared helper module by manager integration tests.
pub fn serve_accept_queue_test() -> Result<(), Box<dyn std::error::Error>> {
    let stdin = io::stdin();
    let mut input = stdin.lock();
    let mut request = String::new();
    input.read_line(&mut request)?;
    match request.trim_end_matches(['\r', '\n']) {
        "hold" => {
            io::copy(&mut input, &mut io::sink())?;
        }
        "queued" => {
            let stdout = io::stdout();
            let mut output = stdout.lock();
            output.write_all(b"queued-connection-restored\n")?;
            output.flush()?;
        }
        _ => return Err(io::Error::other("unknown accepted-connection test request").into()),
    }
    Ok(())
}

#[allow(dead_code)] // Used by the packaged QEMU re-execution fixture.
pub fn accept_queue_test_client(
    address: &str,
    request: &str,
) -> Result<String, Box<dyn std::error::Error>> {
    let mut socket = UnixStream::connect(address)?;
    socket.set_read_timeout(Some(Duration::from_secs(45)))?;
    writeln!(socket, "{request}")?;
    let mut reply = String::new();
    read_to_string_retry(&mut socket, &mut reply)?;
    Ok(reply)
}

#[allow(dead_code)] // Also compiled as a shared helper module by manager integration tests.
pub fn reexec_desktop_test() -> Result<(), Box<dyn std::error::Error>> {
    let manifest = std::env::var("RYNIT_LISTEN_FDS")?;
    let (_, number) = manifest
        .split(',')
        .filter_map(|field| field.split_once('='))
        .find(|(name, _)| *name == "reexec-desktop-trigger.socket")
        .ok_or("desktop re-exec listener was not inherited")?;
    let number = number.parse::<i32>()?;
    // SAFETY: the manager supplies this live listener descriptor in its
    // bounded activation manifest; fcntl rejects a stale or closed number.
    if number < 3 || unsafe { libc::fcntl(number, libc::F_GETFD) } < 0 {
        return Err("invalid desktop re-exec listener descriptor".into());
    }
    // SAFETY: the descriptor was validated above and remains owned by the
    // service for the duration of this request.
    let listener = unsafe { BorrowedFd::borrow_raw(number) };
    if sockopt::socket_type(listener)? != SocketType::DGRAM {
        return Err("desktop re-exec listener is not a datagram socket".into());
    }
    let mut request = [0; 64];
    let (length, _, peer) = net::recvfrom(listener, &mut request, RecvFlags::empty())?;
    let peer = peer.ok_or("desktop re-exec client did not bind a reply address")?;
    if &request[..length] != b"probe" {
        net::sendto(
            listener,
            b"invalid-desktop-reexec-request",
            SendFlags::NOSIGNAL,
            &peer,
        )?;
        return Err("unexpected desktop re-exec request".into());
    }

    let before = pid1_starttime()?;
    let services_before = active_system_service_snapshot()?;
    let output = std::process::Command::new("/usr/bin/rynctl")
        .args(["--system", "daemon-reexec"])
        .output()?;
    if !output.status.success() {
        let detail = format!(
            "status={}\nstdout={}\nstderr={}\n",
            output.status,
            String::from_utf8_lossy(&output.stdout).trim(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
        std::fs::write("/run/rynit/desktop-reexec-error", &detail)?;
        let _ = net::sendto(
            listener,
            b"desktop-reexec-failed",
            SendFlags::NOSIGNAL,
            &peer,
        );
        return Err(format!("system manager refused desktop re-exec: {detail}").into());
    }
    let after = pid1_starttime()?;
    if before != after {
        let _ = net::sendto(
            listener,
            b"desktop-reexec-pid-changed",
            SendFlags::NOSIGNAL,
            &peer,
        );
        return Err("PID 1 identity changed during desktop re-exec".into());
    }
    let (services_after, process_count_after) = active_system_service_snapshot()?;
    let (services_before, process_count_before) = services_before;
    if services_before != services_after || process_count_before != process_count_after {
        let detail = "active system service identities changed during re-exec";
        std::fs::write("/run/rynit/desktop-reexec-error", detail)?;
        let _ = net::sendto(
            listener,
            b"desktop-reexec-services-changed",
            SendFlags::NOSIGNAL,
            &peer,
        );
        return Err(detail.into());
    }
    let result = format!(
        "pid1_same=1 system_services_same=1 system_service_processes={process_count_before} dbus_system_same=1 elogind_same=1 udevd_same=1\n"
    );
    std::fs::write("/run/rynit/desktop-reexec-result", result)?;
    net::sendto(listener, b"pid1-reexec-ok", SendFlags::NOSIGNAL, &peer)?;
    println!(
        "RYNIT_DESKTOP_SYSTEM_REEXEC pid1_same=1 system_services_same=1 system_service_processes={process_count_before}"
    );
    Ok(())
}

#[allow(dead_code)] // Only called by the packaged QEMU re-execution fixture.
fn active_system_service_snapshot() -> Result<(Vec<String>, usize), Box<dyn std::error::Error>> {
    use std::collections::BTreeSet;

    let listing = std::process::Command::new("/usr/bin/rynctl")
        .args([
            "--system",
            "--all",
            "--state=active",
            "--type=service",
            "list-units",
        ])
        .output()?;
    if !listing.status.success() {
        return Err(io::Error::other(format!(
            "rynctl could not list active system services: {}",
            String::from_utf8_lossy(&listing.stderr).trim()
        ))
        .into());
    }

    let mut identities = Vec::new();
    let mut running = 0usize;
    let mut required = BTreeSet::new();
    for line in String::from_utf8(listing.stdout)?.lines() {
        let mut fields = line.split_ascii_whitespace();
        let Some(unit) = fields.next() else {
            continue;
        };
        let Some(state) = fields.next() else {
            return Err(io::Error::other("rynctl returned a malformed active unit row").into());
        };
        if !unit.ends_with(".service") || unit == "reexec-desktop-trigger.service" {
            continue;
        }
        if state != "active" {
            return Err(io::Error::other(format!(
                "system service {unit} changed state while taking its snapshot"
            ))
            .into());
        }

        let properties = std::process::Command::new("/usr/bin/rynctl")
            .args(["--system", "show", unit])
            .output()?;
        if !properties.status.success() {
            return Err(io::Error::other(format!(
                "rynctl could not inspect active system service {unit}: {}",
                String::from_utf8_lossy(&properties.stderr).trim()
            ))
            .into());
        }
        let properties = String::from_utf8(properties.stdout)?;
        let property = |name: &str| {
            properties
                .lines()
                .find_map(|line| line.strip_prefix(name)?.strip_prefix('='))
        };
        if property("ActiveState") != Some("active") {
            return Err(io::Error::other(format!(
                "system service {unit} changed state while taking its snapshot"
            ))
            .into());
        }
        let pid = property("MainPID")
            .ok_or_else(|| io::Error::other(format!("system service {unit} has no MainPID")))?
            .parse::<u32>()?;
        let restarts = property("NRestarts")
            .ok_or_else(|| io::Error::other(format!("system service {unit} has no restart count")))?
            .parse::<u64>()?;
        let starttime = if pid == 0 {
            0
        } else {
            running += 1;
            process_starttime(pid)?
        };
        if matches!(unit, "dbus.service" | "elogind.service" | "udevd.service") && pid > 0 {
            required.insert(unit.to_owned());
        }
        identities.push(format!("{unit}\t{pid}\t{starttime}\t{restarts}"));
    }
    if running < 3 || required.len() != 3 {
        return Err(io::Error::other(format!(
            "desktop re-exec fixture requires active D-Bus, elogind, and udevd processes; found {running} processes and {} required services",
            required.len()
        ))
        .into());
    }
    identities.sort_unstable();
    Ok((identities, running))
}

#[allow(dead_code)] // Only called by the packaged QEMU re-execution fixture.
fn process_starttime(pid: u32) -> io::Result<u64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat"))?;
    let close = stat
        .rfind(')')
        .ok_or_else(|| io::Error::other("malformed service process stat"))?;
    stat[close + 2..]
        .split_whitespace()
        .nth(19)
        .ok_or_else(|| io::Error::other("service process start time is missing"))?
        .parse()
        .map_err(io::Error::other)
}

#[allow(dead_code)] // Only called by the packaged QEMU re-execution fixture.
fn pid1_starttime() -> io::Result<String> {
    let stat = std::fs::read_to_string("/proc/1/stat")?;
    let close = stat
        .rfind(')')
        .ok_or_else(|| io::Error::other("malformed PID 1 stat"))?;
    stat[close + 2..]
        .split_whitespace()
        .nth(19)
        .map(str::to_owned)
        .ok_or_else(|| io::Error::other("PID 1 start time is missing"))
}

pub(super) fn serve_with(
    ready: impl FnOnce() -> Result<(), Box<dyn std::error::Error>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let manifest = std::env::var("RYNIT_LISTEN_FDS")?;
    let mut listeners = Vec::new();
    for pair in manifest.split(',') {
        let (name, number) = pair.split_once('=').ok_or("invalid listener field")?;
        let number = number.parse::<i32>()?;
        // SAFETY: fcntl checks that the fd from the manager is open before it
        // is borrowed. This fixture leaves inherited descriptors open.
        if number < 3 || unsafe { libc::fcntl(number, libc::F_GETFD) } < 0 {
            return Err("invalid listener descriptor".into());
        }
        // SAFETY: the inherited descriptor was just verified open and this
        // fixture leaves it open for the lifetime of the listener borrow.
        let fd = unsafe { BorrowedFd::borrow_raw(number) };
        let kind = sockopt::socket_type(fd)?;
        listeners.push((name, fd, kind));
    }
    ready()?;
    serve_listeners(&listeners)
}

pub(super) fn serve_listeners(
    listeners: &[(&str, BorrowedFd<'_>, SocketType)],
) -> Result<(), Box<dyn std::error::Error>> {
    let mut pollfds = listeners
        .iter()
        .map(|(_, fd, _)| PollFd::new(fd, PollFlags::IN))
        .collect::<Vec<_>>();
    loop {
        loop {
            match poll(&mut pollfds, None) {
                Ok(_) => break,
                Err(rustix::io::Errno::INTR) => continue,
                Err(error) => return Err(error.into()),
            }
        }
        for (ready, (name, fd, kind)) in pollfds.iter().zip(listeners) {
            if !ready.revents().contains(PollFlags::IN) {
                continue;
            }
            if *kind == SocketType::STREAM {
                let client = net::accept_with(fd, SocketFlags::CLOEXEC)?;
                net::send(client.as_fd(), name.as_bytes(), SendFlags::NOSIGNAL)?;
            } else {
                let (_, _, peer) = net::recvfrom(fd, &mut [0; 64][..], RecvFlags::empty())?;
                if let Some(peer) = peer {
                    net::sendto(fd, name.as_bytes(), SendFlags::NOSIGNAL, &peer)?;
                }
            }
        }
    }
}

pub fn client(kind: &str, address: &str) -> Result<String, Box<dyn std::error::Error>> {
    let timeout = Some(Duration::from_secs(2));
    let mut reply = String::new();
    match kind {
        "unix" => {
            let mut socket = UnixStream::connect(address)?;
            socket.set_read_timeout(timeout)?;
            read_to_string_retry(&mut socket, &mut reply)?;
        }
        "tcp" => {
            let mut socket = TcpStream::connect(address)?;
            socket.set_read_timeout(timeout)?;
            read_to_string_retry(&mut socket, &mut reply)?;
        }
        "udp" => {
            let address = address.parse::<SocketAddr>()?;
            let socket = UdpSocket::bind(if address.is_ipv4() {
                "127.0.0.1:0"
            } else {
                "[::1]:0"
            })?;
            socket.connect(address)?;
            socket.set_read_timeout(timeout)?;
            retry_interrupted(|| socket.send(b"probe"))?;
            let mut payload = [0; 128];
            let size = retry_interrupted(|| socket.recv(&mut payload))?;
            reply = std::str::from_utf8(&payload[..size])?.to_owned();
        }
        "unix-datagram" => {
            let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
            let local = std::env::temp_dir().join(format!(
                "rynit-datagram-{}-{nonce}.sock",
                std::process::id()
            ));
            let socket = UnixDatagram::bind(&local)?;
            let result = (|| -> Result<String, Box<dyn std::error::Error>> {
                socket.connect(address)?;
                socket.set_read_timeout(timeout)?;
                socket.send(b"probe")?;
                let mut payload = [0; 128];
                let size = socket.recv(&mut payload)?;
                Ok(std::str::from_utf8(&payload[..size])?.to_owned())
            })();
            drop(socket);
            let cleanup = std::fs::remove_file(&local);
            reply = result?;
            cleanup?;
        }
        _ => return Err(io::Error::other("unknown socket client transport").into()),
    }
    Ok(reply)
}

pub fn echo_client(address: &str, payload: &[u8]) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut socket = UnixStream::connect(address)?;
    socket.set_read_timeout(Some(Duration::from_secs(3)))?;
    std::io::Write::write_all(&mut socket, payload)?;
    socket.shutdown(std::net::Shutdown::Write)?;
    let mut reply = Vec::new();
    socket.read_to_end(&mut reply)?;
    Ok(reply)
}

fn read_to_string_retry(reader: &mut impl Read, output: &mut String) -> io::Result<usize> {
    loop {
        match reader.read_to_string(output) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => return result,
        }
    }
}

fn retry_interrupted<T>(mut operation: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    loop {
        match operation() {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => return result,
        }
    }
}

#[cfg(test)]
mod desktop_reexec_tests {
    #[test]
    fn process_starttime_is_positive_and_stable_for_the_current_process() {
        let pid = std::process::id();
        let first = super::process_starttime(pid).unwrap();
        let second = super::process_starttime(pid).unwrap();
        assert!(first > 0);
        assert_eq!(first, second);
    }
}
