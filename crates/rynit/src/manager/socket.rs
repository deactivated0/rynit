use super::{Manager, Phase, Source, activation::Watch};
use crate::{
    config::{Kind, ListenAddress, SocketSpec},
    ipc,
    reexec::SocketWatchRecord,
};
use rustix::event::epoll::{self, EventData, EventFlags as E};
use rustix::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd, RawFd};
use rustix::fs::{Mode, OFlags, fcntl_getfl};
use rustix::net::addr::SocketAddrArg;
use rustix::net::{
    self, AddressFamily, SocketAddrAny, SocketAddrUnix, SocketFlags, SocketType, sockopt,
};
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub(super) const INTEREST: E = E::IN.union(E::ONESHOT);
const ACTIVATION_INTERVAL: Duration = Duration::from_millis(250);
pub(super) const MAX_PENDING_CONNECTIONS: usize = 64;

struct BoundPath {
    path: PathBuf,
    device: u64,
    inode: u64,
}

impl Drop for BoundPath {
    fn drop(&mut self) {
        if super::RESTORING.get() {
            return;
        }
        if fs::symlink_metadata(&self.path).is_ok_and(|meta| {
            meta.file_type().is_socket() && meta.dev() == self.device && meta.ino() == self.inode
        }) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub(super) struct Listener {
    fd: OwnedFd,
    _path: Option<BoundPath>,
    armed: bool,
}

fn append_inherited_listener(
    manifest: &mut Option<String>,
    listener_fds: &mut [RawFd; crate::config::MAX_SERVICE_SOCKETS],
    len: &mut usize,
    name: &str,
    fd: RawFd,
) -> io::Result<()> {
    let slot = listener_fds
        .get_mut(*len)
        .ok_or_else(|| io::Error::other("too many inherited service listeners"))?;
    *slot = fd;
    let output = manifest.get_or_insert_with(String::new);
    if *len != 0 {
        output.push(',');
    }
    let _ = write!(output, "{name}={fd}");
    *len += 1;
    Ok(())
}

impl Listener {
    pub(super) fn new(spec: &SocketSpec, system: bool, uid: u32) -> io::Result<Self> {
        let family = match spec.address {
            ListenAddress::Unix(_) => AddressFamily::UNIX,
            ListenAddress::Inet(address) if address.is_ipv4() => AddressFamily::INET,
            ListenAddress::Inet(_) => AddressFamily::INET6,
        };
        let kind = if spec.stream {
            SocketType::STREAM
        } else {
            SocketType::DGRAM
        };
        let flags = SocketFlags::CLOEXEC
            | if spec.accept {
                SocketFlags::NONBLOCK
            } else {
                SocketFlags::empty()
            };
        let fd = net::socket_with(family, kind, flags, None)?;
        let path = match &spec.address {
            ListenAddress::Unix(name) => {
                let dir = ipc::runtime_dir(!system)?;
                let sockets = dir.join("sockets");
                prepare_directory(&sockets, uid, system)?;
                if system {
                    // Allow access by pathname. The control socket and lock remain private.
                    fs::set_permissions(&dir, fs::Permissions::from_mode(0o711))?;
                }
                let path = sockets.join(name);
                if path.as_os_str().as_bytes().iter().any(u8::is_ascii_control) {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "socket path contains a control character",
                    ));
                }
                let address = SocketAddrUnix::new(&path)?;
                match fs::symlink_metadata(&path) {
                    Ok(meta) if meta.file_type().is_socket() && meta.uid() == uid => {
                        fs::remove_file(&path)?;
                    }
                    Ok(_) => {
                        return Err(io::Error::new(
                            io::ErrorKind::AlreadyExists,
                            "listening path is not an owned socket",
                        ));
                    }
                    Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                    Err(err) => return Err(err),
                }
                // Manager is single-threaded. Restrict the socket until chmod succeeds.
                let old = rustix::process::umask(Mode::from_raw_mode(0o077));
                let bound = net::bind(&fd, &address);
                rustix::process::umask(old);
                bound?;
                let meta = fs::symlink_metadata(&path)?;
                let guard = BoundPath {
                    path,
                    device: meta.dev(),
                    inode: meta.ino(),
                };
                fs::set_permissions(&guard.path, fs::Permissions::from_mode(spec.mode))?;
                Some(guard)
            }
            ListenAddress::Inet(address) => {
                if spec.stream {
                    sockopt::set_socket_reuseaddr(&fd, true)?;
                }
                if address.is_ipv6() {
                    sockopt::set_ipv6_v6only(&fd, true)?;
                }
                net::bind(&fd, address)?;
                None
            }
        };
        if spec.stream {
            net::listen(&fd, spec.backlog)?;
        }
        Ok(Self {
            fd,
            _path: path,
            armed: true,
        })
    }

    pub(super) fn fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }

    pub(super) fn handoff_identity(&self) -> (bool, Option<(u64, u64)>) {
        (
            self.armed,
            self._path.as_ref().map(|path| (path.device, path.inode)),
        )
    }

    pub(super) fn restore_handoff(
        fd: OwnedFd,
        spec: &SocketSpec,
        system: bool,
        uid: u32,
        record: SocketWatchRecord,
    ) -> io::Result<Self> {
        let expected_type = if spec.stream {
            SocketType::STREAM
        } else {
            SocketType::DGRAM
        };
        if sockopt::socket_type(&fd)? != expected_type
            || sockopt::socket_acceptconn(&fd)? != spec.stream
            || fcntl_getfl(&fd)?.contains(OFlags::NONBLOCK) != spec.accept
        {
            return Err(io::Error::other(
                "socket descriptor type, listen state, or flags do not match the unit",
            ));
        }

        let bound_path = match &spec.address {
            ListenAddress::Unix(name) => {
                let directory = ipc::runtime_dir(!system)?.join("sockets");
                let path = directory.join(name);
                let expected = SocketAddrUnix::new(&path)?.as_any();
                if net::getsockname(&fd)? != expected {
                    return Err(io::Error::other(
                        "inherited Unix listener address does not match the unit",
                    ));
                }
                let meta = std::fs::symlink_metadata(&path)?;
                let identity = (meta.dev(), meta.ino());
                if !meta.file_type().is_socket()
                    || meta.uid() != uid
                    || meta.mode() & 0o777 != spec.mode
                    || record.bound_path != Some(identity)
                {
                    return Err(io::Error::other(
                        "inherited Unix listener path identity or permissions changed",
                    ));
                }
                Some(BoundPath {
                    path,
                    device: identity.0,
                    inode: identity.1,
                })
            }
            ListenAddress::Inet(address) => {
                let expected = SocketAddrAny::from(*address);
                if net::getsockname(&fd)? != expected || record.bound_path.is_some() {
                    return Err(io::Error::other(
                        "inherited IP listener address does not match the unit",
                    ));
                }
                None
            }
        };

        Ok(Self {
            fd,
            _path: bound_path,
            armed: record.armed,
        })
    }

    pub(super) fn accept(&self) -> io::Result<Option<OwnedFd>> {
        match net::accept_with(&self.fd, SocketFlags::CLOEXEC) {
            Ok(fd) => Ok(Some(fd)),
            Err(rustix::io::Errno::AGAIN) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }
}

pub(super) fn validate_accepted_connection(fd: &OwnedFd) -> io::Result<()> {
    if sockopt::socket_type(fd)? != SocketType::STREAM
        || sockopt::socket_acceptconn(fd)?
        || net::getpeername(fd)?.is_none()
    {
        return Err(io::Error::other(
            "accepted-connection descriptor is not a connected stream socket",
        ));
    }
    Ok(())
}

fn prepare_directory(path: &Path, uid: u32, system: bool) -> io::Result<()> {
    match fs::DirBuilder::new().mode(0o700).create(path) {
        Ok(()) if system => fs::set_permissions(path, fs::Permissions::from_mode(0o755))?,
        Ok(()) => (),
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
        Err(err) => return Err(err),
    }
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o022 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "unsafe socket directory",
        ));
    }
    Ok(())
}

impl Manager {
    pub(super) fn socket_event(&mut self, id: usize, token: u64, events: E) -> io::Result<()> {
        let Some(target) = self.graph.trigger_target(id) else {
            return Err(io::Error::other("socket target unavailable"));
        };
        let accept = self.graph.units[id]
            .activation
            .as_ref()
            .is_some_and(|activation| {
                matches!(&activation.trigger, crate::config::Trigger::Socket(spec) if spec.accept)
            });
        let Some(Source::Activation(watch, _)) = self.sources.get_mut(&token) else {
            return Ok(());
        };
        let Watch::Socket(listener) = watch.as_mut() else {
            return Ok(());
        };
        listener.armed = false;
        if events.intersects(E::ERR | E::HUP) {
            return Err(io::Error::other("listening socket closed or failed"));
        }
        if accept {
            if self.shutdown.is_some() {
                return Ok(());
            }
            if self.states[target].accepted_connection_count() >= MAX_PENDING_CONNECTIONS {
                return Ok(());
            }
            let connection = match self.sources.get(&token) {
                Some(Source::Activation(watch, _)) => match watch.as_ref() {
                    Watch::Socket(listener) => listener.accept()?,
                    _ => return Ok(()),
                },
                _ => return Ok(()),
            };
            let Some(connection) = connection else {
                self.arm_socket(id);
                return Ok(());
            };
            self.states[target].queue_accepted_connection(connection);
            if matches!(self.states[target].phase, Phase::Inactive | Phase::Failed) {
                self.activate(target);
            }
            self.arm_socket(id);
            return Ok(());
        }
        if self.shutdown.is_some()
            || self.states[target].phase != Phase::Inactive
            || self.is_masked(target)
        {
            return Ok(());
        }
        let now = Instant::now();
        let now_ns = self.monotonic_ns_at(now);
        if let Some(last) = self.states[target].start_timestamp()
            && now_ns < last.saturating_add(ACTIVATION_INTERVAL.as_nanos() as u64)
        {
            let remaining_ns = last
                .saturating_add(ACTIVATION_INTERVAL.as_nanos() as u64)
                .saturating_sub(now_ns);
            let ms = remaining_ns.div_ceil(1_000_000);
            self.deadline(id, Some(ms));
        } else {
            self.activate(target);
        }
        Ok(())
    }

    pub(super) fn arm_socket(&mut self, id: usize) {
        if self.shutdown.is_some() || self.states[id].deadline_timestamp().is_some() {
            return;
        }
        let Some(token) = self.states[id].watch else {
            return;
        };
        let Some(Source::Activation(watch, _)) = self.sources.get_mut(&token.get()) else {
            return;
        };
        let Watch::Socket(listener) = watch.as_mut() else {
            return;
        };
        if self.graph.units[id].activation.as_ref().is_some_and(|activation| {
            matches!(&activation.trigger, crate::config::Trigger::Socket(spec) if spec.accept)
        }) && self.graph.trigger_target(id).is_some_and(|target| {
            self.states[target].accepted_connection_count() >= MAX_PENDING_CONNECTIONS
        }) {
            return;
        }
        if !listener.armed {
            match epoll::modify(
                &self.epoll,
                listener.fd(),
                EventData::new_u64(token.get()),
                INTEREST,
            ) {
                Ok(()) => listener.armed = true,
                Err(err) => self.fail_watch(id, err.into()),
            }
        }
    }

    // A closed manager fd does not implicitly remove epoll interest while a
    // child still has an fd for the same open file description.
    pub(super) fn remove_watch(&mut self, token: std::num::NonZeroU64) {
        if let Some(Source::Activation(watch, _)) = self.sources.remove(&token.get())
            && let Watch::Socket(listener) = watch.as_ref()
        {
            let _ = epoll::delete(&self.epoll, listener.fd());
        }
    }

    pub(super) fn socket_description(&self, id: usize) -> Option<String> {
        let config = self.graph.units[id].activation.as_ref()?;
        let crate::config::Trigger::Socket(spec) = &config.trigger else {
            return None;
        };
        Some(match &spec.address {
            ListenAddress::Inet(address) => {
                let protocol = if spec.stream { "tcp" } else { "udp" };
                format!("{protocol}:{address}")
            }
            ListenAddress::Unix(name) => {
                let protocol = if spec.stream {
                    "unix-stream"
                } else {
                    "unix-datagram"
                };
                let path = self._control_path.0.with_file_name("sockets").join(name);
                format!("{protocol}:{}", path.display())
            }
        })
    }

    pub(super) fn socket_child_running(&self, socket: usize) -> bool {
        self.states[socket].watch.is_some()
            && self.graph.trigger_target(socket).is_some_and(|target| {
                self.states[target].process.is_some()
                    || self.states[target].cleanup.is_some()
                    || self.states[target].has_accepted_connections()
            })
    }

    pub(super) fn accept_service(&self, service: usize) -> bool {
        self.graph.triggered_by(service).any(|id| {
            self.graph.units[id].kind == Kind::Socket
                && self.graph.units[id].activation.as_ref().is_some_and(|activation| {
                    matches!(&activation.trigger, crate::config::Trigger::Socket(spec) if spec.accept)
                })
        })
    }

    pub(super) fn arm_service_sockets(&mut self, service: usize) {
        let (start, end) = self.graph.triggered_by_bounds(service);
        for position in start..end {
            let id = self.graph.triggered_by_at(position);
            if self.graph.units[id].kind == Kind::Socket {
                self.arm_socket(id);
            }
        }
    }

    pub(super) fn service_socket_phase(&mut self, target: usize, phase: Phase) {
        if self.accept_service(target)
            && phase.terminal()
            && self.states[target].has_accepted_connections()
            && self.shutdown.is_none()
        {
            self.activate(target);
        }
        let (start, end) = self.graph.triggered_by_bounds(target);
        for position in start..end {
            let id = self.graph.triggered_by_at(position);
            if self.graph.units[id].kind != Kind::Socket {
                continue;
            }
            if self.states[id].phase == Phase::Stopping {
                let restart = self.states[id].take_flag(super::SERVICE_RESTART_AFTER_STOP);
                let phase = if self.states[id].failure.is_some() {
                    Phase::Failed
                } else {
                    Phase::Inactive
                };
                self.set_phase(id, phase);
                if restart && self.shutdown.is_none() {
                    self.activate(id);
                }
            } else if phase == Phase::Inactive {
                self.arm_socket(id);
            }
        }
    }

    pub(super) fn inherited_listeners(
        &self,
        service: usize,
        manifest: &mut Option<String>,
        listener_fds: &mut [RawFd; crate::config::MAX_SERVICE_SOCKETS],
    ) -> io::Result<usize> {
        let mut len = 0;
        let mut socket_service = false;
        for id in self.graph.triggered_by(service) {
            if self.graph.units[id].kind != Kind::Socket {
                continue;
            }
            socket_service = true;
            if self.graph.units[id].activation.as_ref().is_some_and(|activation| {
                matches!(&activation.trigger, crate::config::Trigger::Socket(spec) if spec.accept)
            }) {
                continue;
            }
            if let Some(token) = self.states[id].watch
                && let Some(Source::Activation(watch, _)) = self.sources.get(&token.get())
                && let Watch::Socket(listener) = watch.as_ref()
            {
                append_inherited_listener(
                    manifest,
                    listener_fds,
                    &mut len,
                    self.graph.units[id].name.as_str(),
                    listener.fd.as_raw_fd(),
                )?;
            }
        }
        if len == 0 && socket_service && !self.accept_service(service) {
            return Err(io::Error::other(
                "start a configured socket before starting this service",
            ));
        }
        Ok(len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ListenAddress;
    use std::net::{Ipv4Addr, SocketAddr};

    #[test]
    fn inherited_listener_manifest_is_bounded_and_ordered() {
        let mut manifest = None;
        let mut listener_fds = [0; crate::config::MAX_SERVICE_SOCKETS];
        let mut len = 0;
        for index in 0..crate::config::MAX_SERVICE_SOCKETS {
            append_inherited_listener(
                &mut manifest,
                &mut listener_fds,
                &mut len,
                "listener.service",
                index as RawFd,
            )
            .unwrap();
        }
        assert_eq!(len, crate::config::MAX_SERVICE_SOCKETS);
        let expected = (0..crate::config::MAX_SERVICE_SOCKETS)
            .map(|index| format!("listener.service={index}"))
            .collect::<Vec<_>>()
            .join(",");
        assert_eq!(manifest.as_deref(), Some(expected.as_str()));
        assert_eq!(listener_fds, std::array::from_fn(|index| index as RawFd));
        assert!(
            append_inherited_listener(
                &mut manifest,
                &mut listener_fds,
                &mut len,
                "overflow.service",
                99
            )
            .is_err()
        );
        assert_eq!(len, crate::config::MAX_SERVICE_SOCKETS);
    }

    #[test]
    fn inherited_listener_restore_checks_address_type_and_flags() {
        let fd = net::socket_with(
            AddressFamily::INET,
            SocketType::STREAM,
            SocketFlags::CLOEXEC,
            None,
        )
        .unwrap();
        net::bind(&fd, &SocketAddr::new(Ipv4Addr::LOCALHOST.into(), 0)).unwrap();
        net::listen(&fd, 8).unwrap();
        let address: SocketAddr = net::getsockname(&fd).unwrap().try_into().unwrap();
        let spec = SocketSpec {
            address: ListenAddress::Inet(address),
            stream: true,
            accept: false,
            mode: 0o660,
            backlog: 8,
        };
        let uid = rustix::process::geteuid().as_raw();
        let listener = Listener {
            fd,
            _path: None,
            armed: true,
        };
        let record = SocketWatchRecord {
            source: 1,
            unit: 0,
            target: 1,
            armed: false,
            bound_path: None,
        };

        let mut wrong_flags = spec.clone();
        wrong_flags.accept = true;
        assert!(
            Listener::restore_handoff(
                rustix::io::dup(&listener.fd).unwrap(),
                &wrong_flags,
                true,
                uid,
                record,
            )
            .is_err()
        );

        let mut wrong_address = spec.clone();
        let next_port = address.port().checked_add(1).unwrap_or(1);
        wrong_address.address =
            ListenAddress::Inet(SocketAddr::new(Ipv4Addr::LOCALHOST.into(), next_port));
        assert!(
            Listener::restore_handoff(
                rustix::io::dup(&listener.fd).unwrap(),
                &wrong_address,
                true,
                uid,
                record,
            )
            .is_err()
        );

        let restored = Listener::restore_handoff(listener.fd, &spec, true, uid, record).unwrap();
        assert_eq!(restored.handoff_identity(), (false, None));
    }

    #[test]
    fn accepted_connection_validation_requires_a_connected_stream() {
        let (accepted, _peer) = net::socketpair(
            AddressFamily::UNIX,
            SocketType::STREAM,
            SocketFlags::CLOEXEC,
            None,
        )
        .unwrap();
        validate_accepted_connection(&accepted).unwrap();

        let unconnected = net::socket_with(
            AddressFamily::UNIX,
            SocketType::STREAM,
            SocketFlags::CLOEXEC,
            None,
        )
        .unwrap();
        assert!(validate_accepted_connection(&unconnected).is_err());

        let (datagram, _peer) = net::socketpair(
            AddressFamily::UNIX,
            SocketType::DGRAM,
            SocketFlags::CLOEXEC,
            None,
        )
        .unwrap();
        assert!(validate_accepted_connection(&datagram).is_err());
    }
}
