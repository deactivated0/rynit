//! Receive the opt-in systemd notification protocol in service launchers.

use rustix::fd::BorrowedFd;
use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, ReturnFlags, recvmsg};
use rustix::process::{Pid, Uid};
use std::io::IoSliceMut;
use std::mem::MaybeUninit;

#[derive(Default)]
pub struct Status {
    pub ready: bool,
    pub watchdog: bool,
}

/// Receive one bounded datagram from a socket with SO_PASSCRED enabled.
/// Preserve only fields that can be translated to the native protocol.
pub fn receive(
    fd: BorrowedFd<'_>,
    buffer: &mut [u8],
    expected_pid: Pid,
    expected_uid: Uid,
) -> rustix::io::Result<Status> {
    let mut ancillary = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmCredentials(1))];
    let mut control = RecvAncillaryBuffer::new(&mut ancillary);
    let message = recvmsg(
        fd,
        &mut [IoSliceMut::new(buffer)],
        &mut control,
        RecvFlags::CMSG_CLOEXEC | RecvFlags::TRUNC | RecvFlags::DONTWAIT,
    )?;
    if message
        .flags
        .intersects(ReturnFlags::CTRUNC | ReturnFlags::TRUNC)
    {
        return Ok(Status::default());
    }
    let mut authenticated = false;
    for item in control.drain() {
        match item {
            RecvAncillaryMessage::ScmCredentials(cred) => {
                authenticated = cred.pid == expected_pid && cred.uid == expected_uid;
            }
            _ => return Ok(Status::default()),
        }
    }
    let mut status = Status::default();
    if let Some(message) = buffer.get(..message.bytes).filter(|_| authenticated) {
        for field in message.split(|byte| *byte == b'\n') {
            status.ready |= field == b"READY=1";
            status.watchdog |= field == b"WATCHDOG=1";
        }
    }
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustix::fd::AsFd;
    use rustix::net::{
        self, AddressFamily, SendAncillaryBuffer, SendAncillaryMessage, SendFlags, SocketFlags,
        SocketType,
    };
    use rustix::process::{geteuid, getpid};
    use std::io::IoSlice;

    #[test]
    fn datagram_requires_full_size_and_credentials_and_cannot_pass_descriptors() {
        let (receiver, sender) = net::socketpair(
            AddressFamily::UNIX,
            SocketType::DGRAM,
            SocketFlags::CLOEXEC,
            None,
        )
        .unwrap();
        net::sockopt::set_socket_passcred(&receiver, true).unwrap();
        let mut buffer = [0; 128];
        let packet = b"STATUS=example\nREADY=1\nWATCHDOG=1";
        net::send(&sender, packet, SendFlags::empty()).unwrap();
        let status = receive(receiver.as_fd(), &mut buffer, getpid(), geteuid()).unwrap();
        assert!(status.ready && status.watchdog);

        net::send(&sender, packet, SendFlags::empty()).unwrap();
        assert!(
            !receive(receiver.as_fd(), &mut buffer[..16], getpid(), geteuid())
                .unwrap()
                .ready
        );
        net::send(&sender, packet, SendFlags::empty()).unwrap();
        let foreign_uid = Uid::from_raw(geteuid().as_raw() ^ 1);
        assert!(
            !receive(receiver.as_fd(), &mut buffer, getpid(), foreign_uid)
                .unwrap()
                .ready
        );

        let mut ancillary = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut control = SendAncillaryBuffer::new(&mut ancillary);
        let rights = [sender.as_fd()];
        assert!(control.push(SendAncillaryMessage::ScmRights(&rights)));
        net::sendmsg(
            &sender,
            &[IoSlice::new(packet)],
            &mut control,
            SendFlags::empty(),
        )
        .unwrap();
        let status = receive(receiver.as_fd(), &mut buffer, getpid(), geteuid()).unwrap();
        assert!(!status.ready && !status.watchdog);
    }
}
