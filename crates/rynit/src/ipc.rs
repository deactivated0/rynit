use rustix::buffer::spare_capacity;
use rustix::fd::{AsFd, OwnedFd};
use rustix::net::{
    self, AddressFamily, RecvFlags, SendFlags, SocketAddrUnix, SocketFlags, SocketType,
};
use std::fs;
use std::io::{self, IoSlice};
use std::mem::MaybeUninit;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::time::Duration;

pub const MAX_REQUEST: usize = 1024;
pub const MAX_RESPONSE: usize = 60 * 1024;
pub const JOB_TIMEOUT: u64 = 905;
const VERSION_LINE: &str = "R1\n";

fn request_timeout(command: &str) -> Duration {
    match command {
        "start" | "stop" | "restart" | "reload" | "reload-or-restart" | "isolate" => {
            Duration::from_secs(JOB_TIMEOUT + 5)
        }
        // Reload reparses the complete service graph and must allow for slow
        // storage without making ordinary status queries feel unresponsive.
        "daemon-reload" => Duration::from_secs(60),
        _ => Duration::from_secs(10),
    }
}

pub fn runtime_dir(user: bool) -> io::Result<PathBuf> {
    if user {
        let dir = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, "XDG_RUNTIME_DIR is required")
            })?;
        let meta = fs::symlink_metadata(&dir)?;
        if !meta.is_dir()
            || meta.uid() != rustix::process::geteuid().as_raw()
            || meta.mode() & 0o077 != 0
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "XDG_RUNTIME_DIR must be private and owned by the user",
            ));
        }
        Ok(dir.join("rynit"))
    } else {
        Ok(PathBuf::from("/run/rynit"))
    }
}

pub fn socket(flags: SocketFlags) -> rustix::io::Result<OwnedFd> {
    net::socket_with(
        AddressFamily::UNIX,
        SocketType::SEQPACKET,
        SocketFlags::CLOEXEC | flags,
        None,
    )
}

pub fn request(fd: impl AsFd, buffer: &mut [u8]) -> io::Result<Option<(&str, &str)>> {
    let (_, length) = net::recv(fd, &mut *buffer, RecvFlags::TRUNC)?;
    if length > buffer.len() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "oversized IPC request",
        ));
    }
    decode_request(&buffer[..length])
}

/// Decode one bounded Rynit control packet after the transport has reassembled
/// its `SOCK_SEQPACKET` message. This function contains the untrusted-byte
/// validation separately from socket I/O so fuzzers can exercise the exact
/// parser used by PID 1.
pub fn decode_request(packet: &[u8]) -> io::Result<Option<(&str, &str)>> {
    if packet.is_empty() {
        return Ok(None);
    }
    if packet.len() > MAX_REQUEST {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "oversized IPC request",
        ));
    }
    let input = std::str::from_utf8(packet).map_err(io::Error::other)?;
    let input = input
        .strip_prefix(VERSION_LINE)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "unsupported IPC version"))?;
    let (command, arg) = input
        .split_once('\n')
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "malformed IPC request"))?;
    if command.is_empty()
        || !command.bytes().all(|c| c.is_ascii_lowercase() || c == b'-')
        || arg.chars().any(char::is_control)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "malformed IPC request",
        ));
    }
    Ok(Some((command, arg)))
}

pub fn respond(fd: impl AsFd, code: u8, body: &str) {
    let (code, body) = if body.len() + 8 > MAX_RESPONSE {
        (
            1,
            "response too large; select a unit or use a listing cursor\n",
        )
    } else {
        (code, body)
    };
    let mut header = [0; VERSION_LINE.len() + 4];
    let mut end = VERSION_LINE.len();
    header[..end].copy_from_slice(VERSION_LINE.as_bytes());
    if code >= 100 {
        header[end] = b'0' + code / 100;
        end += 1;
    }
    if code >= 10 {
        header[end] = b'0' + code / 10 % 10;
        end += 1;
    }
    header[end] = b'0' + code % 10;
    header[end + 1] = b'\n';
    let header = &header[..end + 2];
    if body.is_empty() {
        let _ = net::send(fd, header, SendFlags::NOSIGNAL);
    } else {
        let _ = net::sendmsg(
            fd,
            &[IoSlice::new(header), IoSlice::new(body.as_bytes())],
            &mut net::SendAncillaryBuffer::default(),
            SendFlags::NOSIGNAL,
        );
    }
}

pub struct Response {
    pub code: u8,
    pub body: String,
}

pub fn call(user: bool, command: &str, arg: &str) -> io::Result<Response> {
    receive(send_request(user, command, arg)?)
}

/// Send one control request and receive its reply into caller-owned storage.
/// Reusing `buffer` avoids a maximum-sized allocation for each page in clients
/// that fetch logs or analyzer reports in a loop.
pub fn call_into<'a>(
    user: bool,
    command: &str,
    arg: &str,
    buffer: &'a mut Vec<u8>,
) -> io::Result<(u8, &'a str)> {
    receive_into(send_request(user, command, arg)?, buffer)
}

pub fn gaming_enter(cpuset: bool) -> io::Result<PathBuf> {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::net::UnixStream;
    let fd = net::socket_with(
        AddressFamily::UNIX,
        SocketType::STREAM,
        SocketFlags::CLOEXEC,
        None,
    )?;
    let address = SocketAddrUnix::new("/run/rynit/sockets/gaming-control")?;
    net::connect(&fd, &address).map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("connect gaming broker socket: {error}"),
        )
    })?;
    let peer = net::sockopt::socket_peercred(&fd)?;
    if peer.uid.as_raw() != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "gaming authorization socket is not owned by the system manager",
        ));
    }
    let mut stream = UnixStream::from(fd);
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;
    let request: &[u8] = if cpuset {
        b"R1\nenter-cpuset\n"
    } else {
        b"R1\nenter\n"
    };
    stream.write_all(request).map_err(|error| {
        io::Error::new(error.kind(), format!("send gaming broker request: {error}"))
    })?;
    let mut response = BufReader::new(stream);
    let mut version = String::new();
    let mut code = String::new();
    let mut body = String::new();
    response.read_line(&mut version)?;
    response.read_line(&mut code)?;
    response.read_line(&mut body)?;
    if version != "R1\n" {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unsupported gaming broker response version",
        ));
    }
    let code: u8 = code
        .trim_end_matches('\n')
        .parse()
        .map_err(io::Error::other)?;
    if code != 0 {
        return Err(io::Error::other(body.trim_end().to_owned()));
    }
    let path = PathBuf::from(body.strip_suffix('\n').unwrap_or(&body));
    let name = path.file_name().unwrap_or_default().as_bytes();
    if path.parent() != Some(std::path::Path::new("/sys/fs/cgroup/rynit"))
        || !name.starts_with(b"gaming-")
        || !name
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'-')
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "system manager returned an invalid gaming cgroup path",
        ));
    }
    Ok(path)
}

pub fn send_request(user: bool, command: &str, arg: &str) -> io::Result<OwnedFd> {
    let fd = socket(SocketFlags::empty())?;
    let timeout = request_timeout(command);
    if command != "logs-wait" {
        net::sockopt::set_socket_timeout(&fd, net::sockopt::Timeout::Recv, Some(timeout))?;
    }
    net::sockopt::set_socket_timeout(&fd, net::sockopt::Timeout::Send, Some(timeout))?;
    let address = SocketAddrUnix::new(runtime_dir(user)?.join("control"))?;
    net::connect(&fd, &address)?;
    let peer = net::sockopt::socket_peercred(&fd)?;
    let uid = if user {
        rustix::process::geteuid().as_raw()
    } else {
        0
    };
    if peer.uid.as_raw() != uid {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "control socket has an unexpected owner",
        ));
    }
    if arg.chars().any(char::is_control) || command.len() + arg.len() + 4 > MAX_REQUEST {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid or oversized request",
        ));
    }
    net::sendmsg(
        &fd,
        &[
            IoSlice::new(VERSION_LINE.as_bytes()),
            IoSlice::new(command.as_bytes()),
            IoSlice::new(b"\n"),
            IoSlice::new(arg.as_bytes()),
        ],
        &mut net::SendAncillaryBuffer::default(),
        SendFlags::NOSIGNAL,
    )?;
    Ok(fd)
}

pub fn receive(fd: impl AsFd) -> io::Result<Response> {
    // One-shot CLI requests usually return only a few bytes. A heap Vec
    // reserved to MAX_RESPONSE made even an empty status reply allocate 60
    // KiB. Receive into bounded scratch storage, then retain only the body.
    // The buffer is initialized by recv before the returned slice is read.
    let mut packet = [MaybeUninit::uninit(); MAX_RESPONSE];
    let ((initialized, _), length) = net::recv(fd, &mut packet[..], RecvFlags::TRUNC)?;
    if length > MAX_RESPONSE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "oversized reply",
        ));
    }
    let input = std::str::from_utf8(initialized).map_err(io::Error::other)?;
    let (code, body) = decode_response(input)?;
    Ok(Response {
        code,
        body: body.to_owned(),
    })
}

/// Receive a single reply into a reusable buffer. Its entire contents are replaced.
pub fn receive_into(fd: impl AsFd, buffer: &mut Vec<u8>) -> io::Result<(u8, &str)> {
    receive_packet(fd, buffer)?;
    decode_response(std::str::from_utf8(buffer).map_err(io::Error::other)?)
}

fn receive_packet(fd: impl AsFd, buffer: &mut Vec<u8>) -> io::Result<()> {
    buffer.clear();
    buffer.reserve(MAX_RESPONSE);
    let (_, length) = net::recv(fd, spare_capacity(buffer), RecvFlags::TRUNC)?;
    if length > MAX_RESPONSE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "oversized reply",
        ));
    }
    Ok(())
}

fn decode_response(input: &str) -> io::Result<(u8, &str)> {
    let (code, body) = input
        .strip_prefix(VERSION_LINE)
        .and_then(|s| s.split_once('\n'))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid IPC response"))?;
    Ok((code.parse().map_err(io::Error::other)?, body))
}

pub fn json_string(out: &mut String, value: &str) {
    use std::fmt::Write;
    out.push('"');
    let mut copied = 0;
    for (offset, byte) in value.bytes().enumerate() {
        if byte > 0x1f && !matches!(byte, b'"' | b'\\') {
            continue;
        }
        // Only ASCII bytes need escaping and each is a UTF-8 boundary.
        out.push_str(&value[copied..offset]);
        match byte {
            b'"' => out.push_str("\\\""),
            b'\\' => out.push_str("\\\\"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            b'\t' => out.push_str("\\t"),
            byte => {
                let _ = write!(out, "\\u{byte:04x}");
            }
        }
        copied = offset + 1;
    }
    out.push_str(&value[copied..]);
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_escapes_ascii_without_splitting_unicode() {
        let mut output = String::from("prefix:");
        json_string(&mut output, "あ\"é\\🦀\n\r\t\0\u{1f}\u{7f}終");
        assert_eq!(
            output,
            "prefix:\"あ\\\"é\\\\🦀\\n\\r\\t\\u0000\\u001f\u{7f}終\""
        );
    }

    #[test]
    fn decodes_bounded_versioned_request() {
        assert_eq!(
            decode_request(b"R1\nstart\nnginx.service").unwrap(),
            Some(("start", "nginx.service"))
        );
        assert_eq!(decode_request(b"").unwrap(), None);
    }

    #[test]
    fn rejects_malformed_or_oversized_request() {
        for packet in [
            &b"R2\nstart\nx"[..],
            &b"R1\nstart"[..],
            &b"R1\n\nx"[..],
            &b"R1\nSTART\nx"[..],
            &b"R1\nstart\nx\ny"[..],
            &b"R1\nstart\nx\0"[..],
            &[0xff][..],
        ] {
            assert!(decode_request(packet).is_err(), "accepted {packet:?}");
        }
        assert_eq!(
            decode_request(&vec![b'a'; MAX_REQUEST + 1])
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn control_timeouts_match_operation_cost() {
        for command in [
            "start",
            "stop",
            "restart",
            "reload",
            "reload-or-restart",
            "isolate",
        ] {
            assert_eq!(
                request_timeout(command),
                Duration::from_secs(JOB_TIMEOUT + 5),
                "{command} must wait for the manager job deadline"
            );
        }
        assert_eq!(request_timeout("daemon-reload"), Duration::from_secs(60));
        assert_eq!(request_timeout("reload-nowait"), Duration::from_secs(10));
        assert_eq!(
            request_timeout("reload-or-restart-nowait"),
            Duration::from_secs(10)
        );
        assert_eq!(request_timeout("status"), Duration::from_secs(10));
    }

    #[test]
    fn vectored_response_preserves_packet_boundaries_and_size_limit() {
        let (server, client) = net::socketpair(
            AddressFamily::UNIX,
            SocketType::SEQPACKET,
            SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
            None,
        )
        .unwrap();
        let mut buffer = Vec::new();
        let mut reusable_capacity = None;
        for (code, body) in [(0, ""), (2, "ready\n"), (64, "café"), (255, "\tfinal\n")] {
            respond(&server, code, body);
            let response = receive(&client).unwrap();
            assert_eq!(response.code, code);
            assert_eq!(response.body, body);
            assert!(response.body.capacity() < MAX_RESPONSE);
            respond(&server, code, body);
            assert_eq!(receive_into(&client, &mut buffer).unwrap(), (code, body));
            let capacity = buffer.capacity();
            assert!(capacity >= MAX_RESPONSE);
            assert!(reusable_capacity.is_none_or(|previous| previous == capacity));
            reusable_capacity = Some(capacity);
        }
        let mut body = "x".repeat(MAX_RESPONSE - 8);
        respond(&server, 0, &body);
        assert_eq!(receive(&client).unwrap().body, body);
        body.push('x');
        respond(&server, 0, &body);
        let response = receive(&client).unwrap();
        assert_eq!(response.code, 1);
        assert!(response.body.starts_with("response too large"));

        let oversized = vec![b'x'; MAX_RESPONSE + 1];
        net::send(&server, &oversized, SendFlags::NOSIGNAL).unwrap();
        assert_eq!(
            receive(&client).err().unwrap().kind(),
            io::ErrorKind::InvalidData
        );
    }
}
