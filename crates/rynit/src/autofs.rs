//! Linux autofs protocol v5. Only direct mount and expiry packets are accepted.
use rustix::fd::{AsFd, AsRawFd, OwnedFd};
use rustix::fs::{self, AtFlags, OFlags, StatxFlags};
use rustix::net::{
    self, RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, ReturnFlags, SendAncillaryBuffer,
    SendAncillaryMessage, SendFlags,
};
use std::io::{self, IoSlice, IoSliceMut};
use std::mem::MaybeUninit;

const TYPE: u32 = 0x93;
const READY: libc::Ioctl = libc::_IO(TYPE, 0x60);
const FAIL: libc::Ioctl = libc::_IO(TYPE, 0x61);
const CATATONIC: libc::Ioctl = libc::_IO(TYPE, 0x62);
const SET_TIMEOUT: libc::Ioctl = libc::_IOWR::<libc::c_ulong>(TYPE, 0x64);
const EXPIRE: libc::Ioctl = libc::_IOW::<libc::c_int>(TYPE, 0x66);
const AUTOFS_SUPER_MAGIC: u64 = 0x0187;

#[repr(C)]
struct PacketLayout {
    protocol: i32,
    kind: i32,
    token: u32,
    device: u32,
    inode: u64,
    requester: [u32; 5],
    name: [u8; 256],
}

pub const PACKET_SIZE: usize = size_of::<PacketLayout>();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Mount(u32),
    Expire(u32),
}

impl Request {
    pub fn parse(packet: &[u8; PACKET_SIZE]) -> io::Result<Self> {
        let [version, kind, token] = std::array::from_fn(|n| {
            let start = n * size_of::<u32>();
            u32::from_ne_bytes(packet[start..start + 4].try_into().unwrap())
        });
        match (version, kind, token) {
            (5, 5, 1..) => Ok(Self::Mount(token)),
            (5, 6, 1..) => Ok(Self::Expire(token)),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unexpected autofs packet",
            )),
        }
    }

    fn token(self) -> u32 {
        match self {
            Self::Mount(token) | Self::Expire(token) => token,
        }
    }
}

pub fn respond(control: impl AsFd, request: Request, success: bool) -> io::Result<()> {
    let operation = if success { READY } else { FAIL };
    // SAFETY: these commands take the token by value, and control is the live
    // directory descriptor issued by the packaged autofs setup worker.
    let rc = unsafe {
        libc::ioctl(
            control.as_fd().as_raw_fd(),
            operation,
            libc::c_ulong::from(request.token()),
        )
    };
    ioctl_result(rc)
}

pub fn catatonic(control: impl AsFd) -> io::Result<()> {
    // SAFETY: CATATONIC has no input or output pointer.
    ioctl_result(unsafe { libc::ioctl(control.as_fd().as_raw_fd(), CATATONIC) })
}

pub fn set_timeout(control: impl AsFd, seconds: libc::c_ulong) -> io::Result<()> {
    let mut seconds = seconds;
    // SAFETY: the command reads the timeout and writes the previous value to
    // this initialized native unsigned long.
    ioctl_result(unsafe { libc::ioctl(control.as_fd().as_raw_fd(), SET_TIMEOUT, &raw mut seconds) })
}

pub fn expire(control: impl AsFd) -> io::Result<()> {
    let normal: libc::c_int = 0;
    // SAFETY: the blocking ioctl copies one native integer from this live
    // stack slot. Only a short-lived worker calls it.
    let rc = unsafe { libc::ioctl(control.as_fd().as_raw_fd(), EXPIRE, &raw const normal) };
    match ioctl_result(rc) {
        Err(err) if err.kind() == io::ErrorKind::WouldBlock => Ok(()),
        result => result,
    }
}

pub fn first_mount_below(trigger: u64) -> io::Result<Option<u64>> {
    use linux_raw_sys::general::{__NR_listmount, MNT_ID_REQ_SIZE_VER0, mnt_id_req};
    let request = mnt_id_req {
        size: MNT_ID_REQ_SIZE_VER0,
        spare: 0,
        mnt_id: trigger,
        param: 0,
        mnt_ns_id: 0,
    };
    let mut id = 0u64;
    // SAFETY: listmount reads the versioned request and writes at most the
    // one u64 declared by the output count. It does not resolve any paths.
    let result = unsafe {
        libc::syscall(
            libc::c_long::from(__NR_listmount),
            &raw const request,
            &raw mut id,
            1usize,
            0u32,
        )
    };
    match result {
        0 => Ok(None),
        1 => Ok(Some(id)),
        _ => Err(io::Error::last_os_error()),
    }
}

fn ioctl_result(rc: libc::c_int) -> io::Result<()> {
    if rc < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Validate the pipe used for kernel autofs notifications. The descriptor is
/// inherited across exec, so its type and read mode must still match the
/// manager's expected event source before it is installed in epoll.
pub fn validate_events(fd: impl AsFd) -> io::Result<()> {
    let fd = fd.as_fd();
    let stat = fs::fstat(fd)?;
    if stat.st_mode & libc::S_IFMT != libc::S_IFIFO {
        return Err(io::Error::other("autofs event descriptor is not a pipe"));
    }
    let flags = fs::fcntl_getfl(fd)?;
    if flags.bits() & (libc::O_ACCMODE as u32) != libc::O_RDONLY as u32
        || !flags.contains(OFlags::NONBLOCK)
    {
        return Err(io::Error::other(
            "autofs event descriptor is not nonblocking and read-only",
        ));
    }
    Ok(())
}

/// Return the unique mount identity for a live autofs control directory.
/// Matching the identity to the storage snapshot prevents a descriptor for a
/// different mount from being attached to this automount unit.
pub fn control_mount_id(fd: impl AsFd) -> io::Result<u64> {
    let fd = fd.as_fd();
    let stat = fs::fstat(fd)?;
    if stat.st_mode & libc::S_IFMT != libc::S_IFDIR
        || fs::fstatfs(fd)?.f_type as u64 != AUTOFS_SUPER_MAGIC
    {
        return Err(io::Error::other(
            "autofs control descriptor is not an autofs directory",
        ));
    }
    let unique = StatxFlags::from_bits_retain(libc::STATX_MNT_ID_UNIQUE);
    let info = fs::statx(fd, c"", AtFlags::EMPTY_PATH | AtFlags::NO_AUTOMOUNT, unique)?;
    if info.stx_mask & unique.bits() == 0 || info.stx_mnt_id == 0 {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "autofs identity requires Linux 6.8 or later",
        ));
    }
    Ok(info.stx_mnt_id)
}

pub fn send_control(reply: impl AsFd, identity: u64, control: impl AsFd) -> io::Result<()> {
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut ancillary = SendAncillaryBuffer::new(&mut space);
    let descriptors = [control.as_fd()];
    if !ancillary.push(SendAncillaryMessage::ScmRights(&descriptors)) {
        return Err(io::Error::other("no room for autofs descriptor"));
    }
    let size = net::sendmsg(
        reply,
        &[IoSlice::new(&identity.to_ne_bytes())],
        &mut ancillary,
        SendFlags::NOSIGNAL,
    )?;
    if size != size_of::<u64>() {
        return Err(io::Error::other("short autofs worker reply"));
    }
    Ok(())
}

pub fn receive_control(reply: impl AsFd) -> io::Result<(u64, OwnedFd)> {
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut ancillary = RecvAncillaryBuffer::new(&mut space);
    let mut payload = [0; size_of::<u64>()];
    let msg = net::recvmsg(
        reply,
        &mut [IoSliceMut::new(&mut payload)],
        &mut ancillary,
        RecvFlags::DONTWAIT | RecvFlags::CMSG_CLOEXEC,
    )?;
    let id = u64::from_ne_bytes(payload);
    if id == 0
        || msg.bytes != payload.len()
        || msg
            .flags
            .intersects(ReturnFlags::TRUNC | ReturnFlags::CTRUNC)
    {
        return Err(io::Error::other("invalid autofs worker reply"));
    }
    let control = ancillary
        .drain()
        .find_map(|message| match message {
            RecvAncillaryMessage::ScmRights(mut fds) => fds.next(),
            _ => None,
        })
        .ok_or_else(|| io::Error::other("autofs worker sent no control descriptor"))?;
    Ok((id, control))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packet_layout_and_direct_request_codes() {
        #[cfg(target_arch = "x86_64")]
        assert_eq!(PACKET_SIZE, 304);
        let mut data = [0; PACKET_SIZE];
        data[..4].copy_from_slice(&5u32.to_ne_bytes());
        data[4..8].copy_from_slice(&5u32.to_ne_bytes());
        data[8..12].copy_from_slice(&26u32.to_ne_bytes());
        assert_eq!(Request::parse(&data).unwrap(), Request::Mount(26));
        data[4..8].copy_from_slice(&6u32.to_ne_bytes());
        assert_eq!(Request::parse(&data).unwrap(), Request::Expire(26));
        data[4..8].copy_from_slice(&3u32.to_ne_bytes());
        assert!(Request::parse(&data).is_err());
    }

    #[test]
    fn event_descriptor_must_be_a_nonblocking_read_pipe() {
        let (read, _write) = rustix::pipe::pipe_with(rustix::pipe::PipeFlags::CLOEXEC).unwrap();
        assert!(validate_events(&read).is_err());
        fs::fcntl_setfl(&read, OFlags::NONBLOCK).unwrap();
        validate_events(&read).unwrap();
        assert!(control_mount_id(&read).is_err());
    }
}
