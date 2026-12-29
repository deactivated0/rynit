//! Bounded, versioned state codecs for PID 1 exec handoff.
//!
//! The wire format covers the manager's runtime state. The first live restore
//! path accepts stable state and a constrained foreground-simple-service
//! subset; other states are rejected until their descriptor and lifecycle
//! restoration is implemented.

use rustix::io::{FdFlags, fcntl_getfd, fcntl_setfd};
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::io::{self, Write};
use std::os::fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd};

const MAGIC: &[u8; 8] = b"RYNHAND\0";
const VERSION: u16 = 3;
const VERSION_V2: u16 = 2;
const HEADER_LEN: usize = 64;
const ENTRY_LEN: usize = 20;
const LIFECYCLE_MAGIC: &[u8; 8] = b"RYNLIFE\0";
const LIFECYCLE_VERSION: u16 = 2;
const LIFECYCLE_V1_VERSION: u16 = 1;
const LIFECYCLE_HEADER_LEN: usize = 96;
const LIFECYCLE_V1_HEADER_LEN: usize = 92;
const UNIT_RECORD_LEN: usize = 110;
const SCHEDULER_MAGIC: &[u8; 8] = b"RYNSCHD\0";
const SCHEDULER_VERSION: u16 = 2;
const SCHEDULER_V1_VERSION: u16 = 1;
const SCHEDULER_V1_HEADER_LEN: usize = 120;
const SCHEDULER_HEADER_LEN: usize = 160;
const SCHEDULER_QUEUE_LEN: usize = 16;
const SCHEDULER_DEADLINE_LEN: usize = 16;
const SCHEDULER_SAMPLE_LEN: usize = 16;
const REQUEST_MAGIC: &[u8; 8] = b"RYNREQ\0\0";
const REQUEST_VERSION: u16 = 1;
const REQUEST_HEADER_LEN: usize = 72;
const REQUEST_RECORD_LEN: usize = 24;
const LOG_READER_MAGIC: &[u8; 8] = b"RYNLOGR\0";
const LOG_READER_VERSION: u16 = 1;
const LOG_READER_HEADER_LEN: usize = 72;
const LOG_READER_RECORD_LEN: usize = 32;
const LOG_RING_MAGIC: &[u8; 8] = b"RYNLRNG\0";
const LOG_RING_VERSION: u16 = 1;
const LOG_RING_HEADER_LEN: usize = 80;
const LOG_RING_RECORD_LEN: usize = 44;
const PATH_WATCH_MAGIC: &[u8; 8] = b"RYNPTHW\0";
const PATH_WATCH_VERSION: u16 = 1;
pub(crate) const PATH_WATCH_HEADER_LEN: usize = 64;
pub(crate) const PATH_WATCH_RECORD_LEN: usize = 24;
pub(crate) const PATH_MONITOR_RECORD_LEN: usize = 32;
pub(crate) const PATH_ROUTE_RECORD_LEN: usize = 12;
pub(crate) const MAX_PATH_NAME_BYTES: usize = 4096;
pub(crate) const MAX_PATH_ROUTES: usize = 65_536;
pub const MAX_PATH_WATCH_BYTES: usize = 8 * 1024 * 1024;
const SOCKET_ACTIVATION_MAGIC: &[u8; 8] = b"RYNSOCK\0";
const SOCKET_ACTIVATION_VERSION: u16 = 1;
const SOCKET_ACTIVATION_HEADER_LEN: usize = 64;
const SOCKET_WATCH_RECORD_LEN: usize = 40;
const SOCKET_QUEUE_HEADER_LEN: usize = 8;
pub const MAX_ACCEPTED_CONNECTIONS_PER_UNIT: usize = 64;
const MAX_SOCKET_ACTIVATION_BYTES: usize = 2 * 1024 * 1024;
const AUTOMOUNT_MAGIC: &[u8; 8] = b"RYNAUTO\0";
const AUTOMOUNT_VERSION: u16 = 1;
const AUTOMOUNT_HEADER_LEN: usize = 64;
const AUTOMOUNT_RECORD_LEN: usize = 40;
pub const MAX_AUTOMOUNT_BYTES: usize =
    AUTOMOUNT_HEADER_LEN + MAX_LIFECYCLE_UNITS * AUTOMOUNT_RECORD_LEN;
const TIMER_ACTIVATION_MAGIC: &[u8; 8] = b"RYNTMR\0\0";
const TIMER_ACTIVATION_VERSION: u16 = 1;
const TIMER_ACTIVATION_HEADER_LEN: usize = 64;
const TIMER_ACTIVATION_RECORD_LEN: usize = 72;
pub const MAX_TIMER_ACTIVATION_BYTES: usize =
    TIMER_ACTIVATION_HEADER_LEN + MAX_LIFECYCLE_UNITS * TIMER_ACTIVATION_RECORD_LEN;
const STORAGE_MAGIC: &[u8; 8] = b"RYNSTOR\0";
const STORAGE_VERSION: u16 = 1;
const STORAGE_HEADER_LEN: usize = 80;
const MOUNT_RECORD_LEN: usize = 24;
const MOUNT_WORKER_RECORD_LEN: usize = 8;
pub const MAX_STORAGE_BYTES: usize =
    STORAGE_HEADER_LEN + MAX_LIFECYCLE_UNITS * (MOUNT_RECORD_LEN + 4 + MOUNT_WORKER_RECORD_LEN);
const HANDOFF_MAGIC: &[u8; 8] = b"RYNALL\0\0";
const HANDOFF_VERSION: u16 = 10;
const HANDOFF_V9_VERSION: u16 = 9;
const HANDOFF_V8_VERSION: u16 = 8;
const HANDOFF_V7_VERSION: u16 = 7;
const HANDOFF_V6_VERSION: u16 = 6;
const HANDOFF_V5_VERSION: u16 = 5;
const HANDOFF_HEADER_LEN_V5: usize = 44;
const HANDOFF_HEADER_LEN_V6: usize = 48;
const HANDOFF_HEADER_LEN_V7: usize = 52;
const HANDOFF_HEADER_LEN_V8: usize = 56;
const HANDOFF_HEADER_LEN: usize = 60;
const MAX_CONTROL_CLIENTS: usize = 32;
const MAX_LOG_WAITERS: usize = 8;
pub const MAX_LIFECYCLE_UNITS: usize = 4096;
pub const MAX_FAILURE_BYTES: usize = 1024;
pub const MAX_LIFECYCLE_BYTES: usize =
    LIFECYCLE_HEADER_LEN + MAX_LIFECYCLE_UNITS * (UNIT_RECORD_LEN + MAX_FAILURE_BYTES);
pub const MAX_SCHEDULER_BYTES: usize = SCHEDULER_HEADER_LEN
    + MAX_LIFECYCLE_UNITS * (SCHEDULER_QUEUE_LEN + SCHEDULER_SAMPLE_LEN + 8)
    + MAX_LIFECYCLE_UNITS * 2 * SCHEDULER_DEADLINE_LEN;
pub const MAX_ENTRIES: usize = 8192;
const ROLLBACK_MAGIC: &[u8; 8] = b"RYNRBK\0\0";
const ROLLBACK_VERSION: u16 = 1;
const ROLLBACK_HEADER_LEN: usize = 20;
const ROLLBACK_ENTRY_LEN: usize = 8;
const MAX_INHERITED_HANDOFF_DESCRIPTORS: usize = MAX_ENTRIES * 2 + 8;
pub const MAX_MANIFEST_BYTES: usize = HEADER_LEN + ENTRY_LEN * MAX_ENTRIES;
pub const MAX_LOG_READER_BYTES: usize =
    LOG_READER_HEADER_LEN + MAX_ENTRIES * (LOG_READER_RECORD_LEN + crate::logs::MAX_LINE);
pub const MAX_LOG_RING_BYTES: usize = LOG_RING_HEADER_LEN
    + crate::logs::MAX_RECORDS
        * (LOG_RING_RECORD_LEN + crate::logs::MAX_LINE + crate::logs::MAX_REMOVED_UNIT_NAME);
pub const MAX_HANDOFF_BYTES: usize = HANDOFF_HEADER_LEN
    + MAX_MANIFEST_BYTES
    + MAX_LIFECYCLE_BYTES
    + MAX_SCHEDULER_BYTES
    + REQUEST_HEADER_LEN
    + (MAX_CONTROL_CLIENTS + MAX_LOG_WAITERS) * REQUEST_RECORD_LEN
    + MAX_LOG_READER_BYTES
    + MAX_LOG_RING_BYTES
    + MAX_PATH_WATCH_BYTES
    + MAX_SOCKET_ACTIVATION_BYTES
    + MAX_AUTOMOUNT_BYTES
    + MAX_TIMER_ACTIVATION_BYTES
    + MAX_STORAGE_BYTES;

/// A sealed recovery manifest and the duplicated descriptors it names.
///
/// These duplicates are made before replacing PID 1. The replacement marks
/// them close-on-exec immediately, closes them after a successful restore, or
/// uses them to reconstruct the original descriptor numbers if startup fails.
pub struct RollbackBundle {
    pub manifest: OwnedFd,
    pub descriptors: Vec<OwnedFd>,
}

/// Validated recovery data held by the replacement image during startup.
#[derive(Debug)]
pub struct RollbackInfo {
    owned: Vec<OwnedFd>,
    executable_fd: i32,
    descriptors: Vec<(i32, i32)>,
}

impl RollbackInfo {
    pub fn executable_fd(&self) -> i32 {
        self.executable_fd
    }

    fn backup_fds(&self) -> impl Iterator<Item = i32> + '_ {
        std::iter::once(self.executable_fd)
            .chain(self.descriptors.iter().map(|(_, backup)| *backup))
    }
}

/// Duplicate every descriptor required to restore a prior PID 1 image.
///
/// `source_fds` must include the snapshot memfd, the request socket, and every
/// descriptor in the manager's runtime inventory. No manager state is changed
/// if any descriptor cannot be duplicated or the sealed manifest cannot be
/// created.
pub fn create_rollback_bundle(source_fds: &[i32]) -> io::Result<RollbackBundle> {
    if source_fds.is_empty() || source_fds.len() > MAX_ENTRIES {
        return Err(invalid("rollback descriptor count is out of bounds"));
    }
    let mut sources = try_vec_with_capacity(source_fds.len())?;
    sources.extend_from_slice(source_fds);
    sources.sort_unstable();
    if sources.iter().any(|fd| *fd < 3) || sources.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(invalid(
            "rollback source descriptors are invalid or duplicated",
        ));
    }
    for &fd in &sources {
        // SAFETY: F_GETFD only checks that the requested source is open.
        if unsafe { libc::fcntl(fd, libc::F_GETFD) } == -1 {
            return Err(io::Error::last_os_error());
        }
    }

    // Pin the exact executable inode currently running as PID 1. Package
    // upgrades replace this path atomically, so the open descriptor continues
    // to name the old, known-good image after the pathname changes.
    // SAFETY: the path is a static NUL-terminated procfs path and flags are
    // valid for Linux open(2). A successful descriptor is uniquely owned.
    let executable_raw =
        unsafe { libc::open(c"/proc/self/exe".as_ptr(), libc::O_PATH | libc::O_CLOEXEC) };
    if executable_raw == -1 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: open returned a new descriptor owned by this function.
    let executable = unsafe { OwnedFd::from_raw_fd(executable_raw) };
    let minimum = sources
        .last()
        .copied()
        .unwrap_or(2)
        .checked_add(64)
        .ok_or_else(|| invalid("rollback descriptor number overflow"))?;
    let mut next = minimum;
    let executable_copy = duplicate_cloexec(executable.as_raw_fd(), next)?;
    next = executable_copy
        .as_raw_fd()
        .checked_add(1)
        .ok_or_else(|| invalid("rollback descriptor number overflow"))?;

    let descriptor_capacity = sources
        .len()
        .checked_add(1)
        .ok_or_else(|| invalid("rollback descriptor count overflow"))?;
    let mut descriptors = try_vec_with_capacity(descriptor_capacity)?;
    descriptors.push(executable_copy);
    let mut mapping = try_vec_with_capacity(sources.len())?;
    for source in sources {
        let duplicate = duplicate_cloexec(source, next)?;
        next = duplicate
            .as_raw_fd()
            .checked_add(1)
            .ok_or_else(|| invalid("rollback descriptor number overflow"))?;
        mapping.push((source, duplicate.as_raw_fd()));
        descriptors.push(duplicate);
    }

    let payload_len = mapping
        .len()
        .checked_mul(ROLLBACK_ENTRY_LEN)
        .and_then(|length| ROLLBACK_HEADER_LEN.checked_add(length))
        .ok_or_else(|| invalid("rollback manifest length overflow"))?;
    let mut payload = try_vec_with_capacity(payload_len)?;
    payload.extend_from_slice(ROLLBACK_MAGIC);
    payload.extend_from_slice(&ROLLBACK_VERSION.to_le_bytes());
    payload.extend_from_slice(&0u16.to_le_bytes());
    payload.extend_from_slice(&(mapping.len() as u32).to_le_bytes());
    payload.extend_from_slice(&(descriptors[0].as_raw_fd() as u32).to_le_bytes());
    for (source, backup) in &mapping {
        payload.extend_from_slice(&(*source as u32).to_le_bytes());
        payload.extend_from_slice(&(*backup as u32).to_le_bytes());
    }
    let manifest = sealed_memfd(&payload)?;
    Ok(RollbackBundle {
        manifest,
        descriptors,
    })
}

/// Read and validate a rollback manifest, then make its backup descriptors
/// close-on-exec so they cannot leak into service children.
///
/// # Safety
/// The caller must transfer exclusive ownership of the inherited manifest,
/// executable and backup slots on success. Only accept the previous manager's
/// sealed manifest during single-threaded startup.
pub unsafe fn read_rollback_info(manifest_fd: i32) -> io::Result<RollbackInfo> {
    if manifest_fd < 3 {
        return Err(invalid("rollback manifest descriptor is invalid"));
    }
    // Bound the size before using the generic sealed-memfd reader, which also
    // supports the much larger manager-state snapshot format.
    // SAFETY: zero is a valid initial value for stat and fstat writes it.
    let mut stat: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe { libc::fstat(manifest_fd, &mut stat) } == -1 {
        return Err(io::Error::last_os_error());
    }
    let max_bytes = ROLLBACK_HEADER_LEN + MAX_ENTRIES * ROLLBACK_ENTRY_LEN;
    if stat.st_size < ROLLBACK_HEADER_LEN as i64 || stat.st_size as u128 > max_bytes as u128 {
        return Err(invalid("rollback manifest length is out of bounds"));
    }
    // SAFETY: fstat confirmed the descriptor is open and the reader only uses
    // pread on this same descriptor without changing its offset.
    let manifest_borrowed = unsafe { BorrowedFd::borrow_raw(manifest_fd) };
    let payload = read_sealed_memfd(manifest_borrowed)?;
    if payload.len() < ROLLBACK_HEADER_LEN
        || &payload[..8] != ROLLBACK_MAGIC
        || read_u16(&payload, 8)? != ROLLBACK_VERSION
        || read_u16(&payload, 10)? != 0
    {
        return Err(invalid("rollback manifest header is invalid"));
    }
    let count = read_u32(&payload, 12)? as usize;
    let executable_fd = i32::try_from(read_u32(&payload, 16)?)
        .map_err(|_| invalid("rollback executable descriptor is invalid"))?;
    let expected = ROLLBACK_HEADER_LEN
        .checked_add(
            count
                .checked_mul(ROLLBACK_ENTRY_LEN)
                .ok_or_else(|| invalid("rollback manifest length overflow"))?,
        )
        .ok_or_else(|| invalid("rollback manifest length overflow"))?;
    if count == 0 || count > MAX_ENTRIES || payload.len() != expected || executable_fd < 3 {
        return Err(invalid("rollback manifest descriptor count is invalid"));
    }
    let descriptor_slots = count
        .checked_mul(2)
        .and_then(|slots| slots.checked_add(2))
        .ok_or_else(|| invalid("rollback descriptor count overflow"))?;
    let mut descriptors = try_vec_with_capacity(count)?;
    let mut seen = try_hash_set_with_capacity(descriptor_slots)?;
    seen.insert(manifest_fd);
    if !seen.insert(executable_fd) {
        return Err(invalid("rollback manifest contains duplicate descriptors"));
    }
    let mut previous_source = 2;
    for index in 0..count {
        let offset = ROLLBACK_HEADER_LEN + index * ROLLBACK_ENTRY_LEN;
        let source = i32::try_from(read_u32(&payload, offset)?)
            .map_err(|_| invalid("rollback source descriptor is invalid"))?;
        let backup = i32::try_from(read_u32(&payload, offset + 4)?)
            .map_err(|_| invalid("rollback backup descriptor is invalid"))?;
        if source <= previous_source || backup < 3 || !seen.insert(source) || !seen.insert(backup) {
            return Err(invalid(
                "rollback manifest descriptors are duplicated or unordered",
            ));
        }
        previous_source = source;
        descriptors.push((source, backup));
    }
    let owned_count = descriptors
        .len()
        .checked_add(2)
        .ok_or_else(|| invalid("rollback owned descriptor count overflow"))?;
    let owned = try_vec_with_capacity(owned_count)?;
    let mut info = RollbackInfo {
        owned,
        executable_fd,
        descriptors,
    };
    for fd in std::iter::once(manifest_fd).chain(info.backup_fds()) {
        set_raw_cloexec(fd)?;
    }
    for (source, backup) in &info.descriptors {
        for fd in [*source, *backup] {
            // SAFETY: F_GETFD validates that all named descriptors survived
            // exec and still refer to open entries in this process table.
            if unsafe { libc::fcntl(fd, libc::F_GETFD) } == -1 {
                return Err(io::Error::last_os_error());
            }
        }
    }
    // SAFETY: all slots were checked open and pairwise distinct above.
    // The caller transfers ownership only after the final fallible check.
    info.owned
        .push(unsafe { OwnedFd::from_raw_fd(manifest_fd) });
    // SAFETY: the executable and backup slots were verified open and pairwise
    // distinct above; the caller transfers ownership on successful return.
    info.owned
        .push(unsafe { OwnedFd::from_raw_fd(info.executable_fd) });
    for &(_, backup) in &info.descriptors {
        // SAFETY: each backup slot was verified open and pairwise distinct.
        info.owned.push(unsafe { OwnedFd::from_raw_fd(backup) });
    }
    Ok(info)
}

/// Restore original descriptor numbers from the still-open backup copies.
/// Every source is checked before any target is replaced.
///
/// # Safety
/// The caller must exclusively control the descriptor table and own every
/// destination slot. No other thread may allocate descriptors during restore.
pub unsafe fn restore_rollback_descriptors(info: &RollbackInfo) -> io::Result<()> {
    for fd in info.backup_fds() {
        // SAFETY: F_GETFD checks that the backup is still live before dup2.
        if unsafe { libc::fcntl(fd, libc::F_GETFD) } == -1 {
            return Err(io::Error::last_os_error());
        }
    }
    let mut first_error = None;
    for &(source, backup) in &info.descriptors {
        // SAFETY: both descriptor numbers were checked above. dup2 atomically
        // replaces the target number and does not retain any Rust pointers.
        if unsafe { libc::dup2(backup, source) } == -1 {
            first_error.get_or_insert_with(io::Error::last_os_error);
        }
    }
    first_error.map_or(Ok(()), Err)
}

fn duplicate_cloexec(source: i32, minimum: i32) -> io::Result<OwnedFd> {
    // SAFETY: F_DUPFD_CLOEXEC duplicates a live descriptor and returns a new
    // descriptor with independent descriptor flags but the same open file.
    let raw = unsafe { libc::fcntl(source, libc::F_DUPFD_CLOEXEC, minimum) };
    if raw == -1 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: successful F_DUPFD_CLOEXEC returned a new owned descriptor.
    Ok(unsafe { OwnedFd::from_raw_fd(raw) })
}

fn set_raw_cloexec(fd: i32) -> io::Result<()> {
    // SAFETY: F_GETFD only checks that this inherited descriptor is open.
    if unsafe { libc::fcntl(fd, libc::F_GETFD) } == -1 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the descriptor was verified open and this handle is used only
    // for this immediate flag update.
    let borrowed = unsafe { BorrowedFd::borrow_raw(fd) };
    let flags = fcntl_getfd(borrowed).map_err(io::Error::from)?;
    fcntl_setfd(borrowed, flags | FdFlags::CLOEXEC).map_err(io::Error::from)
}

/// Create a bounded, immutable kernel-backed handoff object.
///
/// The returned descriptor is close-on-exec until the handoff code explicitly
/// transfers it. This prevents an unsuccessful or unrelated exec from leaking
/// a snapshot. The payload is capped at the maximum complete snapshot size.
pub fn sealed_memfd(payload: &[u8]) -> io::Result<OwnedFd> {
    if payload.is_empty() || payload.len() > MAX_HANDOFF_BYTES {
        return Err(invalid("handoff payload length is out of bounds"));
    }
    // SAFETY: the name is a static NUL-terminated string and flags are valid
    // Linux memfd_create flags. A successful descriptor is uniquely owned.
    let raw = unsafe {
        libc::memfd_create(
            c"rynit-handoff".as_ptr(),
            libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING,
        )
    };
    if raw < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: memfd_create returned a new descriptor owned by this function.
    let fd = unsafe { OwnedFd::from_raw_fd(raw) };
    let mut file = std::fs::File::from(fd);
    file.write_all(payload)?;
    file.flush()?;
    let seals = libc::F_SEAL_SEAL | libc::F_SEAL_SHRINK | libc::F_SEAL_GROW | libc::F_SEAL_WRITE;
    // SAFETY: fcntl operates on the live memfd and takes an integer seal mask.
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_ADD_SEALS, seals) } == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(file.into())
}

/// Read a handoff object only when the kernel confirms it is fully sealed.
///
/// `pread` avoids depending on or changing the shared open-file-description
/// offset. The size is checked before allocating, and short reads are rejected
/// so a concurrently corrupted or substituted object cannot be accepted.
pub fn read_sealed_memfd(fd: BorrowedFd<'_>) -> io::Result<Vec<u8>> {
    // SAFETY: zero is a valid initial value for `stat`, and fstat writes it on
    // success for this borrowed live descriptor.
    let mut stat: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe { libc::fstat(fd.as_raw_fd(), &mut stat) } == -1 {
        return Err(io::Error::last_os_error());
    }
    if stat.st_size <= 0 || stat.st_size as u128 > MAX_HANDOFF_BYTES as u128 {
        return Err(invalid("handoff payload length is out of bounds"));
    }
    // SAFETY: F_GET_SEALS accepts a live file descriptor and no third argument.
    let actual = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GET_SEALS) };
    if actual == -1 {
        return Err(io::Error::last_os_error());
    }
    let required = libc::F_SEAL_SEAL | libc::F_SEAL_SHRINK | libc::F_SEAL_GROW | libc::F_SEAL_WRITE;
    if actual & required != required {
        return Err(invalid("handoff payload is not fully sealed"));
    }
    let length = stat.st_size as usize;
    let mut payload = try_vec_with_capacity(length)?;
    payload.resize(length, 0);
    let mut offset = 0;
    while offset < length {
        // SAFETY: the destination slice is writable and in bounds; pread does
        // not retain its pointer and reads at the explicit nonnegative offset.
        let count = unsafe {
            libc::pread(
                fd.as_raw_fd(),
                payload[offset..].as_mut_ptr().cast(),
                length - offset,
                offset as libc::off_t,
            )
        };
        if count == -1 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(error);
        }
        if count == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "handoff payload changed during read",
            ));
        }
        offset += count as usize;
    }
    Ok(payload)
}

/// Temporarily make an explicit set of manager-owned descriptors inheritable
/// across `execve`.
///
/// Construct this immediately before the replacement call. If `execve`
/// returns, call [`restore`](Self::restore) before the old event loop resumes.
/// Dropping the guard also attempts restoration, which covers ordinary error
/// returns and unwinding. The replacement image must validate the sealed
/// snapshot and descriptor manifest before using any inherited descriptor,
/// then set `FD_CLOEXEC` on every inherited manager descriptor before it can
/// spawn a child. The caller must serialize this interval against concurrent
/// process creation; the system manager is single-threaded.
///
/// This helper deliberately accepts only borrowed descriptors rather than
/// raw descriptor numbers: the caller must keep every descriptor alive for the
/// guard's lifetime. Duplicate descriptors are rejected so that restoration
/// cannot apply conflicting saved flags to one descriptor.
pub struct FdInheritanceGuard<'fd> {
    saved: Vec<(BorrowedFd<'fd>, FdFlags)>,
    restored: bool,
}

impl<'fd> FdInheritanceGuard<'fd> {
    /// Clear `FD_CLOEXEC` for the listed descriptors as one rollback-safe
    /// transaction. The input is bounded by the descriptor-manifest limit.
    pub fn prepare(descriptors: &[BorrowedFd<'fd>]) -> io::Result<Self> {
        Self::prepare_with(descriptors, fcntl_setfd)
    }

    fn prepare_with(
        descriptors: &[BorrowedFd<'fd>],
        mut set_flags: impl FnMut(BorrowedFd<'fd>, FdFlags) -> rustix::io::Result<()>,
    ) -> io::Result<Self> {
        if descriptors.len() > MAX_INHERITED_HANDOFF_DESCRIPTORS {
            return Err(invalid("too many descriptors for an exec handoff"));
        }
        let mut seen = try_hash_set_with_capacity(descriptors.len())?;
        let mut saved = try_vec_with_capacity(descriptors.len())?;
        for &fd in descriptors {
            if !seen.insert(fd.as_raw_fd()) {
                return Err(invalid("duplicate descriptor in exec handoff"));
            }
            let flags = fcntl_getfd(fd).map_err(io::Error::from)?;
            saved.push((fd, flags));
        }

        let mut guard = Self {
            saved,
            restored: false,
        };
        for &(fd, flags) in &guard.saved {
            if let Err(error) = set_flags(fd, flags & !FdFlags::CLOEXEC) {
                let cause = io::Error::from(error);
                return match guard.restore_inner() {
                    Ok(()) => Err(cause),
                    Err(rollback) => Err(io::Error::other(format!(
                        "could not prepare exec handoff ({cause}); descriptor rollback failed ({rollback})"
                    ))),
                };
            }
        }
        Ok(guard)
    }

    /// Restore the exact descriptor flags captured by [`prepare`](Self::prepare).
    /// All descriptors are attempted even if one restoration fails.
    pub fn restore(mut self) -> io::Result<()> {
        self.restore_inner()
    }

    fn restore_inner(&mut self) -> io::Result<()> {
        let mut first_error = None;
        for &(fd, flags) in self.saved.iter().rev() {
            if let Err(error) = fcntl_setfd(fd, flags) {
                first_error.get_or_insert_with(|| io::Error::from(error));
            }
        }
        self.restored = true;
        first_error.map_or(Ok(()), Err)
    }
}

impl Drop for FdInheritanceGuard<'_> {
    fn drop(&mut self) {
        if !self.restored {
            let _ = self.restore_inner();
        }
    }
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DescriptorRole {
    Epoll = 1,
    Signal = 2,
    ManagerTimer = 3,
    ControlListener = 4,
    ControlLock = 5,
    PressureReader = 6,
    StartPreCgroup = 7,
    StartPreCleanupCgroup = 8,
    ServiceCleanupCgroup = 9,
    LogReader = 10,
    ExecStatus = 11,
    NotifySocket = 12,
    ControlClient = 13,
    LogWaiter = 14,
    CgroupEventSource = 15,
    ActivationWatch = 16,
    ActivationControl = 17,
    Pidfd = 18,
    ProcessCgroup = 19,
    ForkPidfileRuntime = 20,
    MountReply = 21,
    CryptReply = 22,
    AutomountReply = 23,
    AutomountEvents = 24,
    AcceptedConnection = 25,
    PathSubjectParent = 26,
    PathSubjectDirectory = 27,
    TimerWatch = 28,
    PressureCpu = 29,
    PressureMemory = 30,
}

impl TryFrom<u8> for DescriptorRole {
    type Error = io::Error;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Ok(match value {
            1 => Self::Epoll,
            2 => Self::Signal,
            3 => Self::ManagerTimer,
            4 => Self::ControlListener,
            5 => Self::ControlLock,
            6 => Self::PressureReader,
            7 => Self::StartPreCgroup,
            8 => Self::StartPreCleanupCgroup,
            9 => Self::ServiceCleanupCgroup,
            10 => Self::LogReader,
            11 => Self::ExecStatus,
            12 => Self::NotifySocket,
            13 => Self::ControlClient,
            14 => Self::LogWaiter,
            15 => Self::CgroupEventSource,
            16 => Self::ActivationWatch,
            17 => Self::ActivationControl,
            18 => Self::Pidfd,
            19 => Self::ProcessCgroup,
            20 => Self::ForkPidfileRuntime,
            21 => Self::MountReply,
            22 => Self::CryptReply,
            23 => Self::AutomountReply,
            24 => Self::AutomountEvents,
            25 => Self::AcceptedConnection,
            26 => Self::PathSubjectParent,
            27 => Self::PathSubjectDirectory,
            28 => Self::TimerWatch,
            29 => Self::PressureCpu,
            30 => Self::PressureMemory,
            _ => return Err(invalid("unknown descriptor role")),
        })
    }
}

impl DescriptorRole {
    /// Convert the manager's audited runtime role label into its stable wire ID.
    pub fn from_name(value: &str) -> io::Result<Self> {
        Ok(match value {
            "epoll" => Self::Epoll,
            "signal" => Self::Signal,
            "manager-timer" => Self::ManagerTimer,
            "control-listener" => Self::ControlListener,
            "control-lock" => Self::ControlLock,
            "pressure-reader" => Self::PressureReader,
            "start-pre-cgroup" => Self::StartPreCgroup,
            "start-pre-cleanup-cgroup" => Self::StartPreCleanupCgroup,
            "service-cleanup-cgroup" => Self::ServiceCleanupCgroup,
            "log-reader" => Self::LogReader,
            "exec-status" => Self::ExecStatus,
            "notify-socket" => Self::NotifySocket,
            "control-client" => Self::ControlClient,
            "log-waiter" => Self::LogWaiter,
            "cgroup-event-source" => Self::CgroupEventSource,
            "activation-watch" => Self::ActivationWatch,
            "activation-control" => Self::ActivationControl,
            "pidfd" => Self::Pidfd,
            "process-cgroup" => Self::ProcessCgroup,
            "fork-pidfile-runtime" => Self::ForkPidfileRuntime,
            "mount-reply" => Self::MountReply,
            "crypt-reply" => Self::CryptReply,
            "automount-reply" => Self::AutomountReply,
            "automount-events" => Self::AutomountEvents,
            "accepted-connection" => Self::AcceptedConnection,
            "path-subject-parent" => Self::PathSubjectParent,
            "path-subject-directory" => Self::PathSubjectDirectory,
            "timer-watch" => Self::TimerWatch,
            "pressure-cpu" => Self::PressureCpu,
            "pressure-memory" => Self::PressureMemory,
            _ => return Err(invalid("unknown descriptor role name")),
        })
    }

    fn has_source_owner(self) -> bool {
        matches!(
            self,
            Self::LogReader
                | Self::ExecStatus
                | Self::NotifySocket
                | Self::ControlClient
                | Self::LogWaiter
                | Self::CgroupEventSource
                | Self::ActivationWatch
                | Self::ActivationControl
                | Self::PathSubjectParent
                | Self::PathSubjectDirectory
                | Self::TimerWatch
        )
    }

    fn has_unit_owner(self) -> bool {
        matches!(
            self,
            Self::StartPreCgroup
                | Self::StartPreCleanupCgroup
                | Self::ServiceCleanupCgroup
                | Self::LogReader
                | Self::ExecStatus
                | Self::NotifySocket
                | Self::CgroupEventSource
                | Self::ActivationWatch
                | Self::ActivationControl
                | Self::PathSubjectParent
                | Self::PathSubjectDirectory
                | Self::TimerWatch
                | Self::Pidfd
                | Self::ProcessCgroup
                | Self::ForkPidfileRuntime
                | Self::MountReply
                | Self::CryptReply
                | Self::AutomountReply
                | Self::AutomountEvents
                | Self::AcceptedConnection
        )
    }

    fn is_process_descriptor(self) -> bool {
        matches!(
            self,
            Self::Pidfd
                | Self::ProcessCgroup
                | Self::ForkPidfileRuntime
                | Self::MountReply
                | Self::CryptReply
                | Self::AutomountReply
                | Self::AutomountEvents
        )
    }
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessRole {
    None = 0,
    Main = 1,
    StartPre = 2,
    StartPost = 3,
    StopPost = 4,
    Reload = 5,
}

impl TryFrom<u8> for ProcessRole {
    type Error = io::Error;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Ok(match value {
            0 => Self::None,
            1 => Self::Main,
            2 => Self::StartPre,
            3 => Self::StartPost,
            4 => Self::StopPost,
            5 => Self::Reload,
            _ => return Err(invalid("unknown process role")),
        })
    }
}

impl ProcessRole {
    pub fn from_name(value: Option<&str>) -> io::Result<Self> {
        Ok(match value {
            None => Self::None,
            Some("main") => Self::Main,
            Some("start-pre") => Self::StartPre,
            Some("start-post") => Self::StartPost,
            Some("stop-post") => Self::StopPost,
            Some("reload") => Self::Reload,
            Some(_) => return Err(invalid("unknown process role name")),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DescriptorEntry {
    /// File descriptor number that the next image must receive.
    pub fd: u32,
    pub role: DescriptorRole,
    pub process: ProcessRole,
    pub unit: Option<u32>,
    pub source: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DescriptorManifest {
    pub graph_digest: [u8; 32],
    pub target: u32,
    pub unit_count: u32,
    pub entries: Vec<DescriptorEntry>,
}

/// A bounded wire representation of the manager's per-unit lifecycle fields.
///
/// This is one component of a PID 1 handoff, not a restorable manager snapshot
/// by itself: descriptor ownership, pending jobs, activation state, mount
/// workers, logs, and scheduler state are carried separately. Absolute
/// monotonic timestamps use nanoseconds since boot;
/// `u64::MAX` represents an absent timestamp.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitLifecycleRecord {
    pub unit: u32,
    pub phase: u8,
    pub exit_class: u8,
    pub retries: u8,
    pub flags: u16,
    pub restarts: u32,
    pub hook_indices: [u32; 3],
    pub start_monotonic_ns: u64,
    pub ready_monotonic_ns: u64,
    pub deadline_monotonic_ns: u64,
    pub reload_deadline_monotonic_ns: u64,
    pub start_at_ms: u64,
    pub ready_at_ms: u64,
    pub observed_runtime_us: u64,
    pub accepted_connections: u32,
    /// Main, start-pre, start-post, stop-post, and reload process IDs.
    /// Zero means that the process role is not currently populated.
    pub process_pids: [u32; 5],
    pub failure: Option<String>,
}

/// Versioned, size-bounded lifecycle records for descriptor-manifest handoff.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LifecycleSnapshot {
    pub graph_digest: [u8; 32],
    pub target: u32,
    pub unit_count: u32,
    pub capture_monotonic_ns: u64,
    pub manager_started_monotonic_ns: u64,
    pub next_source_token: u64,
    /// Manager initialization duration reported to clients, in milliseconds.
    pub init_ms: u64,
    pub boot_result: Option<bool>,
    pub units: Vec<UnitLifecycleRecord>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SchedulerQueueRecord {
    pub unit: u32,
    pub priority: u64,
    pub storage: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SchedulerDeadlineRecord {
    pub unit: u32,
    /// `false` is the ordinary unit deadline; `true` is an ExecReload deadline.
    pub reload: bool,
    pub monotonic_ns: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BootSampleRecord {
    pub unit: u32,
    pub selected: bool,
    pub duration_us: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ControlClientRecord {
    pub token: u64,
    pub deadline_monotonic_ns: u64,
    pub unit: Option<u32>,
    /// Start, stop, reload, isolate; absent means the request has not yet
    /// decoded into a manager job.
    pub goal: Option<u8>,
    pub start_accepted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogWaiterRecord {
    pub token: u64,
    pub cursor_epoch: u64,
    pub cursor_sequence: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogReaderRecord {
    pub token: u64,
    pub unit: u32,
    /// `0` is info/stdout and `1` is err/stderr.
    pub level: u8,
    pub partial_line: Vec<u8>,
    pub dropped: bool,
    pub tokens: u8,
    pub refill_monotonic_ns: u64,
}

/// Per-pipe partial-line and rate-limit state for service log readers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogReaderSnapshot {
    pub graph_digest: [u8; 32],
    pub target: u32,
    pub unit_count: u32,
    pub next_source_token: u64,
    pub readers: Vec<LogReaderRecord>,
}

/// The bounded user-visible log ring plus the manager identity that owns its
/// live unit indexes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogRingSnapshot {
    pub graph_digest: [u8; 32],
    pub target: u32,
    pub unit_count: u32,
    pub ring: crate::logs::LogsSnapshot,
}

/// Runtime routing state for path-triggered activation. The compiled graph
/// remains authoritative for the path expressions and modes; this section
/// preserves the kernel watch IDs, route labels, observed identities, and
/// debounce timestamp needed to reconnect those definitions after exec.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathWatchSnapshot {
    pub graph_digest: [u8; 32],
    pub target: u32,
    pub unit_count: u32,
    pub watches: Vec<PathWatchRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathWatchRecord {
    pub source: u64,
    pub unit: u32,
    /// `u64::MAX` means the watcher has not fired during this manager run.
    pub last_fire_monotonic_ns: u64,
    pub monitors: Vec<PathMonitorRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathMonitorRecord {
    pub observed: Option<(u64, u64)>,
    pub subject_parent_fd: Option<u32>,
    pub subject_directory_fd: Option<u32>,
    pub routes: Vec<PathRouteRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathRouteRecord {
    pub watch_descriptor: i32,
    pub child: Option<Vec<u8>>,
    pub glob: Option<Vec<u8>>,
    pub terminal: bool,
}

/// Socket listener and accepted-connection state needed to reconstruct
/// activation routing after exec. Connection descriptor order is significant:
/// the first queued descriptor is handed to the next Accept=yes service.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SocketActivationSnapshot {
    pub graph_digest: [u8; 32],
    pub target: u32,
    pub unit_count: u32,
    pub watches: Vec<SocketWatchRecord>,
    pub queues: Vec<AcceptedConnectionQueueRecord>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SocketWatchRecord {
    pub source: u64,
    pub unit: u32,
    pub target: u32,
    pub armed: bool,
    /// Device/inode identity of a pathname-bound Unix socket, when present.
    pub bound_path: Option<(u64, u64)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcceptedConnectionQueueRecord {
    pub unit: u32,
    /// Raw descriptor numbers in queue order.
    pub fds: Vec<u32>,
}

/// Pending autofs requests attached to live automount watches. Their reply
/// tokens must remain paired with the control descriptor across a handoff.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutomountSnapshot {
    pub graph_digest: [u8; 32],
    pub target: u32,
    pub unit_count: u32,
    pub watches: Vec<AutomountWatchRecord>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AutomountWatchRecord {
    pub source: u64,
    pub unit: u32,
    /// 0 for no pending request, 1 for mount, and 2 for expiry.
    pub request_kind: u32,
    /// Kernel autofs token; zero when no request is pending.
    pub request_token: u32,
    /// `u64::MAX` means no retry attempt has been made this run.
    pub last_attempt_monotonic_ns: u64,
}

/// Runtime timerfd state attached to a timer activation unit. Unit definitions
/// remain authoritative for calendar expressions and persistence paths; this
/// record carries the live clock-domain deadlines and catch-up state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimerWatchRecord {
    pub source: u64,
    pub unit: u32,
    /// 1 for CLOCK_REALTIME, 2 for CLOCK_BOOTTIME.
    pub clock: u32,
    /// Bit 0 marks a persistent calendar timer.
    pub flags: u32,
    /// Missing deadlines use `u64::MAX`.
    pub due_ns: [u64; 3],
    /// Missing interval uses `u64::MAX`.
    pub interval_ns: u64,
    /// Missing durable timestamp or pending catch-up uses `u64::MAX`.
    pub persistent_previous_ns: u64,
    pub pending_stamp_ns: u64,
}

/// Timer activation deadlines and persistence state in the handoff envelope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimerActivationSnapshot {
    pub graph_digest: [u8; 32],
    pub target: u32,
    pub unit_count: u32,
    pub watches: Vec<TimerWatchRecord>,
}

/// Mounted filesystem identities, queued unmount work, and in-flight mount
/// workers needed to restore storage supervision without repeating an attach.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageSnapshot {
    pub graph_digest: [u8; 32],
    pub target: u32,
    pub unit_count: u32,
    pub mounts: Vec<MountRecord>,
    pub pending_unmounts: Vec<u32>,
    pub workers: Vec<MountWorkerRecord>,
    pub unmounts_running: u32,
    pub automount_expirations: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MountRecord {
    pub unit: u32,
    pub identity: u128,
}

/// Mount worker kind: 1 attach, 2 crypt attach, 3 automount setup,
/// 4 detach, 5 automount expiry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MountWorkerRecord {
    pub unit: u32,
    pub process: ProcessRole,
    pub kind: u8,
}

/// Pending manager IPC operations and log-follow cursors. Socket bytes
/// already received from a client are intentionally not implied here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestSnapshot {
    pub graph_digest: [u8; 32],
    pub target: u32,
    pub unit_count: u32,
    pub next_source_token: u64,
    pub clients: Vec<ControlClientRecord>,
    pub log_waiters: Vec<LogWaiterRecord>,
}

/// Scheduling state that cannot be reconstructed from unit phases alone.
/// This is one section of the manager handoff, not a complete snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SchedulerSnapshot {
    pub graph_digest: [u8; 32],
    pub target: u32,
    pub unit_count: u32,
    pub cpus: u32,
    pub configured_jobs: u32,
    pub storage_jobs: Option<u32>,
    pub effective_jobs: u32,
    pub minimum_jobs: u32,
    pub starting: u32,
    pub starting_storage: u32,
    /// Static/adaptive startup concurrency, encoded as 0/1.
    pub concurrency: u8,
    /// logical/fixed/cores/cores-fallback, encoded as 0..=3.
    pub job_policy: u8,
    pub reap_more: bool,
    pub next_source_token: u64,
    pub armed_monotonic_ns: u64,
    pub priority_trained: u32,
    pub priorities: Option<Vec<u64>>,
    /// PSI reader baselines and adaptive cap. Absent for static scheduling.
    pub(crate) pressure: Option<crate::scheduler::pressure::Snapshot>,
    pub ready: Vec<SchedulerQueueRecord>,
    pub deadlines: Vec<SchedulerDeadlineRecord>,
    /// Empty when boot learning is disabled; otherwise exactly one per unit.
    pub samples: Vec<BootSampleRecord>,
}

/// A single bounded envelope tying the live descriptor inventory, unit
/// lifecycle, and scheduler projections to the same compiled graph.
///
/// This validates and transports captured sections; it does not by itself
/// prove that every live manager field is represented or provide restoration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandoffSnapshot {
    pub manifest: DescriptorManifest,
    pub lifecycle: LifecycleSnapshot,
    pub scheduler: SchedulerSnapshot,
    pub requests: RequestSnapshot,
    pub log_readers: LogReaderSnapshot,
    pub log_ring: LogRingSnapshot,
    pub path_watches: PathWatchSnapshot,
    pub socket_activations: SocketActivationSnapshot,
    pub automounts: AutomountSnapshot,
    pub timers: TimerActivationSnapshot,
    pub storage: StorageSnapshot,
}

#[cfg(feature = "vm-reexec-test")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VmHandoffFault {
    UnsupportedEnvelopeVersion,
    MalformedDescriptorManifest,
}

impl RequestSnapshot {
    fn validate(&self) -> io::Result<()> {
        if self.unit_count == 0
            || self.unit_count as usize > MAX_LIFECYCLE_UNITS
            || self.target >= self.unit_count
            || self.next_source_token == 0
            || self.clients.len() > MAX_CONTROL_CLIENTS
            || self.log_waiters.len() > MAX_LOG_WAITERS
            || self.clients.len() + self.log_waiters.len() > MAX_CONTROL_CLIENTS
        {
            return Err(invalid("manager request snapshot bounds are invalid"));
        }
        let mut previous = 0;
        for client in &self.clients {
            if client.token == 0
                || client.token <= previous
                || client.token >= self.next_source_token
                || client.deadline_monotonic_ns == u64::MAX
                || client.goal.is_some_and(|goal| goal > 3)
                || client.goal.is_some() != client.unit.is_some()
                || client.unit.is_some_and(|unit| unit >= self.unit_count)
                || (client.start_accepted && client.goal != Some(0))
            {
                return Err(invalid("control-client snapshot record is invalid"));
            }
            previous = client.token;
        }
        previous = 0;
        for waiter in &self.log_waiters {
            if waiter.token == 0
                || waiter.token <= previous
                || waiter.token >= self.next_source_token
            {
                return Err(invalid("log-waiter snapshot record is invalid"));
            }
            previous = waiter.token;
        }
        if self.clients.iter().any(|client| {
            self.log_waiters
                .iter()
                .any(|waiter| waiter.token == client.token)
        }) {
            return Err(invalid("manager source token is duplicated"));
        }
        Ok(())
    }

    fn validate_manifest(&self, manifest: &DescriptorManifest) -> io::Result<()> {
        self.validate()?;
        manifest.validate()?;
        if self.graph_digest != manifest.graph_digest
            || self.target != manifest.target
            || self.unit_count != manifest.unit_count
        {
            return Err(invalid(
                "request snapshot and descriptor manifest identify different manager state",
            ));
        }
        Ok(())
    }

    fn validate_lifecycle(&self, lifecycle: &LifecycleSnapshot) -> io::Result<()> {
        self.validate()?;
        lifecycle.validate()?;
        if self.graph_digest != lifecycle.graph_digest
            || self.target != lifecycle.target
            || self.unit_count != lifecycle.unit_count
            || self.next_source_token != lifecycle.next_source_token
        {
            return Err(invalid(
                "request and lifecycle snapshots identify different manager state",
            ));
        }
        Ok(())
    }

    fn validate_sources(&self, manifest: &DescriptorManifest) -> io::Result<()> {
        let mut clients = try_hash_set_with_capacity(self.clients.len())?;
        for client in &self.clients {
            clients.insert(client.token);
        }
        let mut waiters = try_hash_set_with_capacity(self.log_waiters.len())?;
        for waiter in &self.log_waiters {
            waiters.insert(waiter.token);
        }
        let client_count = manifest
            .entries
            .iter()
            .filter(|entry| entry.role == DescriptorRole::ControlClient)
            .count();
        let waiter_count = manifest
            .entries
            .iter()
            .filter(|entry| entry.role == DescriptorRole::LogWaiter)
            .count();
        let mut manifest_clients = try_hash_set_with_capacity(client_count)?;
        let mut manifest_waiters = try_hash_set_with_capacity(waiter_count)?;
        for entry in &manifest.entries {
            match entry.role {
                DescriptorRole::ControlClient => {
                    let token = entry
                        .source
                        .ok_or_else(|| invalid("control-client descriptor has no source token"))?;
                    if !manifest_clients.insert(token) {
                        return Err(invalid("duplicate control-client descriptor token"));
                    }
                }
                DescriptorRole::LogWaiter => {
                    let token = entry
                        .source
                        .ok_or_else(|| invalid("log-waiter descriptor has no source token"))?;
                    if !manifest_waiters.insert(token) {
                        return Err(invalid("duplicate log-waiter descriptor token"));
                    }
                }
                _ => {}
            }
        }
        if clients != manifest_clients || waiters != manifest_waiters {
            return Err(invalid(
                "request snapshot does not match manager client descriptors",
            ));
        }
        Ok(())
    }

    pub fn encode(&self) -> io::Result<Vec<u8>> {
        self.validate()?;
        let total = REQUEST_HEADER_LEN
            .checked_add(
                self.clients
                    .len()
                    .checked_add(self.log_waiters.len())
                    .and_then(|count| count.checked_mul(REQUEST_RECORD_LEN))
                    .ok_or_else(|| invalid("request snapshot length overflow"))?,
            )
            .ok_or_else(|| invalid("request snapshot length overflow"))?;
        let mut out = try_vec_with_capacity(total)?;
        out.extend_from_slice(REQUEST_MAGIC);
        out.extend_from_slice(&REQUEST_VERSION.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&self.graph_digest);
        out.extend_from_slice(&self.target.to_le_bytes());
        out.extend_from_slice(&self.unit_count.to_le_bytes());
        out.extend_from_slice(&self.next_source_token.to_le_bytes());
        out.extend_from_slice(&(self.clients.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.log_waiters.len() as u32).to_le_bytes());
        debug_assert_eq!(out.len(), REQUEST_HEADER_LEN);
        for client in &self.clients {
            out.extend_from_slice(&client.token.to_le_bytes());
            out.extend_from_slice(&client.deadline_monotonic_ns.to_le_bytes());
            out.extend_from_slice(&client.unit.unwrap_or(u32::MAX).to_le_bytes());
            out.push(client.goal.unwrap_or(u8::MAX));
            out.push(u8::from(client.start_accepted));
            out.extend_from_slice(&[0; 2]);
        }
        for waiter in &self.log_waiters {
            out.extend_from_slice(&waiter.token.to_le_bytes());
            out.extend_from_slice(&waiter.cursor_epoch.to_le_bytes());
            out.extend_from_slice(&waiter.cursor_sequence.to_le_bytes());
        }
        debug_assert_eq!(out.len(), total);
        Ok(out)
    }

    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() < REQUEST_HEADER_LEN
            || bytes.len()
                > REQUEST_HEADER_LEN + (MAX_CONTROL_CLIENTS + MAX_LOG_WAITERS) * REQUEST_RECORD_LEN
        {
            return Err(invalid("request snapshot length is out of bounds"));
        }
        if &bytes[..8] != REQUEST_MAGIC
            || read_u16(bytes, 8)? != REQUEST_VERSION
            || read_u16(bytes, 10)? != 0
            || read_u32(bytes, 12)? as usize != bytes.len()
        {
            return Err(invalid("request snapshot header is malformed"));
        }
        let mut graph_digest = [0; 32];
        graph_digest.copy_from_slice(&bytes[16..48]);
        let target = read_u32(bytes, 48)?;
        let unit_count = read_u32(bytes, 52)?;
        let next_source_token = read_u64(bytes, 56)?;
        let client_count = read_u32(bytes, 64)? as usize;
        let waiter_count = read_u32(bytes, 68)? as usize;
        if client_count > MAX_CONTROL_CLIENTS || waiter_count > MAX_LOG_WAITERS {
            return Err(invalid("request snapshot record count is out of bounds"));
        }
        let count = client_count
            .checked_add(waiter_count)
            .ok_or_else(|| invalid("request snapshot record count overflow"))?;
        let expected = REQUEST_HEADER_LEN
            .checked_add(
                count
                    .checked_mul(REQUEST_RECORD_LEN)
                    .ok_or_else(|| invalid("request snapshot length overflow"))?,
            )
            .ok_or_else(|| invalid("request snapshot length overflow"))?;
        if expected != bytes.len() {
            return Err(invalid("request snapshot counts do not match length"));
        }
        let mut clients = try_vec_with_capacity(client_count)?;
        let mut waiters = try_vec_with_capacity(waiter_count)?;
        let mut offset = REQUEST_HEADER_LEN;
        for _ in 0..client_count {
            let record = &bytes[offset..offset + REQUEST_RECORD_LEN];
            if record[22..24] != [0; 2] {
                return Err(invalid("reserved client snapshot fields are nonzero"));
            }
            let goal = match record[20] {
                u8::MAX => None,
                goal @ 0..=3 => Some(goal),
                _ => return Err(invalid("unknown control-client goal")),
            };
            let unit = read_u32(record, 16)?;
            clients.push(ControlClientRecord {
                token: read_u64(record, 0)?,
                deadline_monotonic_ns: read_u64(record, 8)?,
                unit: (unit != u32::MAX).then_some(unit),
                goal,
                start_accepted: decode_bool(record[21])?,
            });
            offset += REQUEST_RECORD_LEN;
        }
        for _ in 0..waiter_count {
            let record = &bytes[offset..offset + REQUEST_RECORD_LEN];
            waiters.push(LogWaiterRecord {
                token: read_u64(record, 0)?,
                cursor_epoch: read_u64(record, 8)?,
                cursor_sequence: read_u64(record, 16)?,
            });
            offset += REQUEST_RECORD_LEN;
        }
        let snapshot = Self {
            graph_digest,
            target,
            unit_count,
            next_source_token,
            clients,
            log_waiters: waiters,
        };
        snapshot.validate()?;
        Ok(snapshot)
    }
}

impl AutomountSnapshot {
    fn empty_for(manifest: &DescriptorManifest) -> Self {
        Self {
            graph_digest: manifest.graph_digest,
            target: manifest.target,
            unit_count: manifest.unit_count,
            watches: Vec::new(),
        }
    }

    fn validate(&self) -> io::Result<()> {
        if self.unit_count == 0
            || self.unit_count as usize > MAX_LIFECYCLE_UNITS
            || self.target >= self.unit_count
            || self.watches.len() > self.unit_count as usize
        {
            return Err(invalid("automount snapshot bounds are invalid"));
        }
        let mut previous_source = 0;
        for watch in &self.watches {
            if watch.source == 0
                || watch.source <= previous_source
                || watch.unit >= self.unit_count
                || watch.request_kind > 2
                || (watch.request_kind == 0) != (watch.request_token == 0)
            {
                return Err(invalid("automount watch record is invalid"));
            }
            previous_source = watch.source;
        }
        if self.encode_len()? > MAX_AUTOMOUNT_BYTES {
            return Err(invalid("automount snapshot exceeds its bounds"));
        }
        Ok(())
    }

    fn encode_len(&self) -> io::Result<usize> {
        AUTOMOUNT_HEADER_LEN
            .checked_add(
                self.watches
                    .len()
                    .checked_mul(AUTOMOUNT_RECORD_LEN)
                    .ok_or_else(|| invalid("automount length overflow"))?,
            )
            .ok_or_else(|| invalid("automount length overflow"))
    }

    fn validate_manifest(&self, manifest: &DescriptorManifest) -> io::Result<()> {
        self.validate()?;
        manifest.validate()?;
        if self.graph_digest != manifest.graph_digest
            || self.target != manifest.target
            || self.unit_count != manifest.unit_count
        {
            return Err(invalid(
                "automount snapshot and descriptor manifest identify different manager state",
            ));
        }
        let control_count = manifest
            .entries
            .iter()
            .filter(|entry| entry.role == DescriptorRole::ActivationControl)
            .count();
        let watch_count = manifest
            .entries
            .iter()
            .filter(|entry| entry.role == DescriptorRole::ActivationWatch)
            .count();
        let mut controls = try_hash_map_with_capacity(control_count)?;
        let mut watches = try_hash_map_with_capacity(watch_count)?;
        for entry in &manifest.entries {
            let Some(source) = entry.source else {
                continue;
            };
            match entry.role {
                DescriptorRole::ActivationControl => {
                    let unit = entry
                        .unit
                        .ok_or_else(|| invalid("automount control descriptor has no unit"))?;
                    if controls.insert(source, unit).is_some() {
                        return Err(invalid(
                            "automount source owns duplicate control descriptors",
                        ));
                    }
                }
                DescriptorRole::ActivationWatch => {
                    let unit = entry
                        .unit
                        .ok_or_else(|| invalid("activation watch descriptor has no unit"))?;
                    if watches.insert(source, unit).is_some() {
                        return Err(invalid(
                            "activation source owns duplicate watch descriptors",
                        ));
                    }
                }
                _ => {}
            }
        }
        for watch in &self.watches {
            if controls.remove(&watch.source) != Some(watch.unit)
                || watches.get(&watch.source) != Some(&watch.unit)
            {
                return Err(invalid(
                    "automount watch has no matching event and control descriptors",
                ));
            }
        }
        if !controls.is_empty() {
            return Err(invalid(
                "automount descriptors have no corresponding runtime snapshot",
            ));
        }
        Ok(())
    }

    fn validate_requests(&self, requests: &RequestSnapshot) -> io::Result<()> {
        self.validate()?;
        requests.validate()?;
        if self.graph_digest != requests.graph_digest
            || self.target != requests.target
            || self.unit_count != requests.unit_count
            || self
                .watches
                .iter()
                .any(|watch| watch.source >= requests.next_source_token)
        {
            return Err(invalid(
                "automount and manager request snapshots identify different state",
            ));
        }
        Ok(())
    }

    pub fn encode(&self) -> io::Result<Vec<u8>> {
        self.validate()?;
        let total = self.encode_len()?;
        if total > MAX_AUTOMOUNT_BYTES || total > u32::MAX as usize {
            return Err(invalid("automount snapshot exceeds its bounds"));
        }
        let mut out = try_vec_with_capacity(total)?;
        out.extend_from_slice(AUTOMOUNT_MAGIC);
        out.extend_from_slice(&AUTOMOUNT_VERSION.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&self.graph_digest);
        out.extend_from_slice(&self.target.to_le_bytes());
        out.extend_from_slice(&self.unit_count.to_le_bytes());
        out.extend_from_slice(&(self.watches.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        debug_assert_eq!(out.len(), AUTOMOUNT_HEADER_LEN);
        for watch in &self.watches {
            out.extend_from_slice(&watch.source.to_le_bytes());
            out.extend_from_slice(&watch.unit.to_le_bytes());
            out.extend_from_slice(&watch.request_kind.to_le_bytes());
            out.extend_from_slice(&watch.request_token.to_le_bytes());
            out.extend_from_slice(&watch.last_attempt_monotonic_ns.to_le_bytes());
            out.extend_from_slice(&[0; 12]);
        }
        debug_assert_eq!(out.len(), total);
        Ok(out)
    }

    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() < AUTOMOUNT_HEADER_LEN
            || bytes.len() > MAX_AUTOMOUNT_BYTES
            || &bytes[..8] != AUTOMOUNT_MAGIC
            || read_u16(bytes, 8)? != AUTOMOUNT_VERSION
            || read_u16(bytes, 10)? != 0
            || read_u32(bytes, 12)? as usize != bytes.len()
            || read_u32(bytes, 60)? != 0
        {
            return Err(invalid("automount snapshot header or length is malformed"));
        }
        let mut graph_digest = [0; 32];
        graph_digest.copy_from_slice(&bytes[16..48]);
        let target = read_u32(bytes, 48)?;
        let unit_count = read_u32(bytes, 52)?;
        let count = read_u32(bytes, 56)? as usize;
        let expected = AUTOMOUNT_HEADER_LEN
            .checked_add(
                count
                    .checked_mul(AUTOMOUNT_RECORD_LEN)
                    .ok_or_else(|| invalid("automount record count overflow"))?,
            )
            .ok_or_else(|| invalid("automount snapshot length overflow"))?;
        if count > MAX_LIFECYCLE_UNITS || expected != bytes.len() {
            return Err(invalid(
                "automount record count does not match its envelope",
            ));
        }
        let mut watches = try_vec_with_capacity(count)?;
        for index in 0..count {
            let start = AUTOMOUNT_HEADER_LEN + index * AUTOMOUNT_RECORD_LEN;
            let record = &bytes[start..start + AUTOMOUNT_RECORD_LEN];
            if record[28..].iter().any(|byte| *byte != 0) {
                return Err(invalid("automount record reserved bytes are nonzero"));
            }
            watches.push(AutomountWatchRecord {
                source: read_u64(record, 0)?,
                unit: read_u32(record, 8)?,
                request_kind: read_u32(record, 12)?,
                request_token: read_u32(record, 16)?,
                last_attempt_monotonic_ns: read_u64(record, 20)?,
            });
        }
        let snapshot = Self {
            graph_digest,
            target,
            unit_count,
            watches,
        };
        snapshot.validate()?;
        Ok(snapshot)
    }
}

impl TimerActivationSnapshot {
    fn empty_for(manifest: &DescriptorManifest) -> Self {
        Self {
            graph_digest: manifest.graph_digest,
            target: manifest.target,
            unit_count: manifest.unit_count,
            watches: Vec::new(),
        }
    }

    fn validate(&self) -> io::Result<()> {
        if self.unit_count == 0
            || self.unit_count as usize > MAX_LIFECYCLE_UNITS
            || self.target >= self.unit_count
            || self.watches.len() > self.unit_count as usize
        {
            return Err(invalid("timer activation snapshot bounds are invalid"));
        }
        let mut previous_source = 0;
        let mut units = try_hash_set_with_capacity(self.watches.len())?;
        for watch in &self.watches {
            if watch.source == 0
                || watch.source <= previous_source
                || watch.unit >= self.unit_count
                || !units.insert(watch.unit)
                || !(1..=2).contains(&watch.clock)
                || watch.flags & !1 != 0
                || (watch.clock == 1
                    && (watch.due_ns[1..].iter().any(|due| *due != u64::MAX)
                        || watch.interval_ns != u64::MAX))
                || (watch.clock == 2 && watch.flags != 0)
                || (watch.flags == 0
                    && (watch.persistent_previous_ns != u64::MAX
                        || watch.pending_stamp_ns != u64::MAX))
                || (watch.persistent_previous_ns != u64::MAX && watch.persistent_previous_ns == 0)
                || (watch.pending_stamp_ns != u64::MAX
                    && watch.persistent_previous_ns != u64::MAX
                    && watch.pending_stamp_ns <= watch.persistent_previous_ns)
                || (watch.interval_ns != u64::MAX && watch.interval_ns == 0)
                || (watch.pending_stamp_ns != u64::MAX && watch.pending_stamp_ns == 0)
            {
                return Err(invalid("timer activation watch record is invalid"));
            }
            previous_source = watch.source;
        }
        if TIMER_ACTIVATION_HEADER_LEN
            .checked_add(
                self.watches
                    .len()
                    .checked_mul(TIMER_ACTIVATION_RECORD_LEN)
                    .ok_or_else(|| invalid("timer activation length overflow"))?,
            )
            .is_none_or(|length| length > MAX_TIMER_ACTIVATION_BYTES)
        {
            return Err(invalid("timer activation snapshot exceeds its bounds"));
        }
        Ok(())
    }

    fn validate_manifest(&self, manifest: &DescriptorManifest) -> io::Result<()> {
        self.validate()?;
        manifest.validate()?;
        if self.graph_digest != manifest.graph_digest
            || self.target != manifest.target
            || self.unit_count != manifest.unit_count
        {
            return Err(invalid(
                "timer activation snapshot and descriptor manifest identify different manager state",
            ));
        }
        let descriptor_count = manifest
            .entries
            .iter()
            .filter(|entry| entry.role == DescriptorRole::TimerWatch)
            .count();
        let mut descriptors = try_hash_map_with_capacity(descriptor_count)?;
        for entry in &manifest.entries {
            if entry.role != DescriptorRole::TimerWatch {
                continue;
            }
            let source = entry
                .source
                .ok_or_else(|| invalid("timer activation descriptor has no source"))?;
            let unit = entry
                .unit
                .ok_or_else(|| invalid("timer activation descriptor has no unit"))?;
            if descriptors.insert(source, unit).is_some() {
                return Err(invalid("timer source owns duplicate timer descriptors"));
            }
        }
        for watch in &self.watches {
            if descriptors.remove(&watch.source) != Some(watch.unit) {
                return Err(invalid(
                    "timer activation state has no matching timerfd descriptor",
                ));
            }
        }
        if !descriptors.is_empty() {
            return Err(invalid(
                "timer activation descriptors have no corresponding runtime snapshot",
            ));
        }
        Ok(())
    }

    fn validate_requests(&self, requests: &RequestSnapshot) -> io::Result<()> {
        if self.graph_digest != requests.graph_digest
            || self.target != requests.target
            || self.unit_count != requests.unit_count
            || self
                .watches
                .iter()
                .any(|watch| watch.source >= requests.next_source_token)
        {
            return Err(invalid(
                "timer activation and manager request snapshots identify different state",
            ));
        }
        Ok(())
    }

    fn validate_lifecycle(&self, lifecycle: &LifecycleSnapshot) -> io::Result<()> {
        lifecycle.validate()?;
        if self.graph_digest != lifecycle.graph_digest
            || self.target != lifecycle.target
            || self.unit_count != lifecycle.unit_count
        {
            return Err(invalid(
                "timer activation snapshot and lifecycle identify different manager state",
            ));
        }
        for watch in &self.watches {
            let state = lifecycle
                .units
                .get(watch.unit as usize)
                .filter(|state| state.unit == watch.unit)
                .ok_or_else(|| invalid("timer watch refers to an unknown lifecycle unit"))?;
            if state.phase != 3
                || state.flags & 1 == 0
                || state.flags & (1 << 9) != 0
                || state.accepted_connections != 0
                || state.process_pids != [0; 5]
                || state.deadline_monotonic_ns != u64::MAX
                || state.reload_deadline_monotonic_ns != u64::MAX
            {
                return Err(invalid(
                    "timer activation watch is not owned by a stable active unit",
                ));
            }
        }
        Ok(())
    }

    pub fn encode(&self) -> io::Result<Vec<u8>> {
        self.validate()?;
        let total = TIMER_ACTIVATION_HEADER_LEN + self.watches.len() * TIMER_ACTIVATION_RECORD_LEN;
        let mut out = try_vec_with_capacity(total)?;
        out.extend_from_slice(TIMER_ACTIVATION_MAGIC);
        out.extend_from_slice(&TIMER_ACTIVATION_VERSION.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&self.graph_digest);
        out.extend_from_slice(&self.target.to_le_bytes());
        out.extend_from_slice(&self.unit_count.to_le_bytes());
        out.extend_from_slice(&(self.watches.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        debug_assert_eq!(out.len(), TIMER_ACTIVATION_HEADER_LEN);
        for watch in &self.watches {
            out.extend_from_slice(&watch.source.to_le_bytes());
            out.extend_from_slice(&watch.unit.to_le_bytes());
            out.extend_from_slice(&watch.clock.to_le_bytes());
            out.extend_from_slice(&watch.flags.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            for due in watch.due_ns {
                out.extend_from_slice(&due.to_le_bytes());
            }
            out.extend_from_slice(&watch.interval_ns.to_le_bytes());
            out.extend_from_slice(&watch.persistent_previous_ns.to_le_bytes());
            out.extend_from_slice(&watch.pending_stamp_ns.to_le_bytes());
        }
        debug_assert_eq!(out.len(), total);
        Ok(out)
    }

    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() < TIMER_ACTIVATION_HEADER_LEN
            || bytes.len() > MAX_TIMER_ACTIVATION_BYTES
            || &bytes[..8] != TIMER_ACTIVATION_MAGIC
            || read_u16(bytes, 8)? != TIMER_ACTIVATION_VERSION
            || read_u16(bytes, 10)? != 0
            || read_u32(bytes, 12)? as usize != bytes.len()
            || read_u32(bytes, 60)? != 0
        {
            return Err(invalid("timer activation header or length is malformed"));
        }
        let mut graph_digest = [0; 32];
        graph_digest.copy_from_slice(&bytes[16..48]);
        let target = read_u32(bytes, 48)?;
        let unit_count = read_u32(bytes, 52)?;
        let count = read_u32(bytes, 56)? as usize;
        let expected = TIMER_ACTIVATION_HEADER_LEN
            .checked_add(
                count
                    .checked_mul(TIMER_ACTIVATION_RECORD_LEN)
                    .ok_or_else(|| invalid("timer activation record count overflow"))?,
            )
            .ok_or_else(|| invalid("timer activation length overflow"))?;
        if count > MAX_LIFECYCLE_UNITS || expected != bytes.len() {
            return Err(invalid(
                "timer activation count does not match its envelope",
            ));
        }
        let mut watches = try_vec_with_capacity(count)?;
        for index in 0..count {
            let start = TIMER_ACTIVATION_HEADER_LEN + index * TIMER_ACTIVATION_RECORD_LEN;
            let record = &bytes[start..start + TIMER_ACTIVATION_RECORD_LEN];
            if read_u32(record, 20)? != 0 {
                return Err(invalid(
                    "timer activation record reserved bytes are nonzero",
                ));
            }
            watches.push(TimerWatchRecord {
                source: read_u64(record, 0)?,
                unit: read_u32(record, 8)?,
                clock: read_u32(record, 12)?,
                flags: read_u32(record, 16)?,
                due_ns: [
                    read_u64(record, 24)?,
                    read_u64(record, 32)?,
                    read_u64(record, 40)?,
                ],
                interval_ns: read_u64(record, 48)?,
                persistent_previous_ns: read_u64(record, 56)?,
                pending_stamp_ns: read_u64(record, 64)?,
            });
        }
        let snapshot = Self {
            graph_digest,
            target,
            unit_count,
            watches,
        };
        snapshot.validate()?;
        Ok(snapshot)
    }
}

impl StorageSnapshot {
    fn empty_for(manifest: &DescriptorManifest) -> Self {
        Self {
            graph_digest: manifest.graph_digest,
            target: manifest.target,
            unit_count: manifest.unit_count,
            mounts: Vec::new(),
            pending_unmounts: Vec::new(),
            workers: Vec::new(),
            unmounts_running: 0,
            automount_expirations: 0,
        }
    }

    fn validate(&self) -> io::Result<()> {
        if self.unit_count == 0
            || self.unit_count as usize > MAX_LIFECYCLE_UNITS
            || self.target >= self.unit_count
            || self.mounts.len() > self.unit_count as usize
            || self.pending_unmounts.len() > self.unit_count as usize
            || self.workers.len() > self.unit_count as usize * 5
        {
            return Err(invalid("storage snapshot bounds are invalid"));
        }

        let mut previous_unit = None;
        for mount in &self.mounts {
            if mount.unit >= self.unit_count
                || mount.identity == 0
                || previous_unit.is_some_and(|previous| previous >= mount.unit)
            {
                return Err(invalid("mounted identity record is invalid"));
            }
            previous_unit = Some(mount.unit);
        }

        previous_unit = None;
        for &unit in &self.pending_unmounts {
            if previous_unit.is_some_and(|previous| previous >= unit)
                || self
                    .mounts
                    .binary_search_by_key(&unit, |mount| mount.unit)
                    .is_err()
            {
                return Err(invalid("pending unmount record is invalid"));
            }
            previous_unit = Some(unit);
        }

        let mut previous_worker = None;
        let mut unmounts_running = 0u32;
        let mut automount_expirations = 0u32;
        for worker in &self.workers {
            let key = (worker.unit, worker.process as u8);
            if worker.unit >= self.unit_count
                || worker.process != ProcessRole::Main
                || !(1..=5).contains(&worker.kind)
                || previous_worker.is_some_and(|previous| previous >= key)
            {
                return Err(invalid("mount worker record is invalid"));
            }
            if worker.kind == 4 {
                unmounts_running = unmounts_running.saturating_add(1);
            } else if worker.kind == 5 {
                automount_expirations = automount_expirations.saturating_add(1);
            }
            previous_worker = Some(key);
        }
        if self.unmounts_running != unmounts_running
            || self.automount_expirations != automount_expirations
        {
            return Err(invalid("mount worker counters do not match live workers"));
        }

        let expected_len = STORAGE_HEADER_LEN
            .checked_add(
                self.mounts
                    .len()
                    .checked_mul(MOUNT_RECORD_LEN)
                    .ok_or_else(|| invalid("storage snapshot length overflow"))?,
            )
            .and_then(|length| length.checked_add(self.pending_unmounts.len() * 4))
            .and_then(|length| length.checked_add(self.workers.len() * MOUNT_WORKER_RECORD_LEN))
            .ok_or_else(|| invalid("storage snapshot length overflow"))?;
        if expected_len > MAX_STORAGE_BYTES {
            return Err(invalid("storage snapshot exceeds its bounds"));
        }
        Ok(())
    }

    fn validate_manifest(&self, manifest: &DescriptorManifest) -> io::Result<()> {
        self.validate()?;
        manifest.validate()?;
        if self.graph_digest != manifest.graph_digest
            || self.target != manifest.target
            || self.unit_count != manifest.unit_count
        {
            return Err(invalid(
                "storage snapshot and descriptor manifest identify different manager state",
            ));
        }

        let expected_capacity = self.workers.iter().try_fold(0usize, |count, worker| {
            count
                .checked_add(match worker.kind {
                    1 | 2 => 1,
                    3 => 2,
                    _ => 0,
                })
                .ok_or_else(|| invalid("storage worker count overflow"))
        })?;
        let mut expected = try_hash_map_with_capacity(expected_capacity)?;
        for worker in &self.workers {
            let process = worker.process as u8;
            match worker.kind {
                1 => {
                    *expected
                        .entry((DescriptorRole::MountReply as u8, worker.unit, process))
                        .or_insert(0usize) += 1
                }
                2 => {
                    *expected
                        .entry((DescriptorRole::CryptReply as u8, worker.unit, process))
                        .or_insert(0usize) += 1
                }
                3 => {
                    *expected
                        .entry((DescriptorRole::AutomountReply as u8, worker.unit, process))
                        .or_insert(0usize) += 1;
                    *expected
                        .entry((DescriptorRole::AutomountEvents as u8, worker.unit, process))
                        .or_insert(0usize) += 1;
                }
                4 | 5 => {}
                _ => return Err(invalid("unknown mount worker kind")),
            }
        }
        for entry in &manifest.entries {
            if !matches!(
                entry.role,
                DescriptorRole::MountReply
                    | DescriptorRole::CryptReply
                    | DescriptorRole::AutomountReply
                    | DescriptorRole::AutomountEvents
            ) {
                continue;
            }
            let unit = entry
                .unit
                .ok_or_else(|| invalid("mount worker descriptor has no unit"))?;
            let key = (entry.role as u8, unit, entry.process as u8);
            let Some(count) = expected.get_mut(&key) else {
                return Err(invalid(
                    "mount worker descriptor has no matching storage record",
                ));
            };
            if *count == 0 {
                return Err(invalid(
                    "mount worker has duplicate storage reply descriptors",
                ));
            }
            *count -= 1;
        }
        if expected.values().any(|count| *count != 0) {
            return Err(invalid(
                "mount worker storage record has no matching descriptor",
            ));
        }
        Ok(())
    }

    fn validate_lifecycle(&self, lifecycle: &LifecycleSnapshot) -> io::Result<()> {
        if self.graph_digest != lifecycle.graph_digest
            || self.target != lifecycle.target
            || self.unit_count != lifecycle.unit_count
        {
            return Err(invalid(
                "storage snapshot and lifecycle identify different manager state",
            ));
        }
        for worker in &self.workers {
            let unit = lifecycle
                .units
                .get(worker.unit as usize)
                .ok_or_else(|| invalid("mount worker unit is missing from lifecycle"))?;
            if unit.unit != worker.unit || unit.process_pids[0] == 0 {
                return Err(invalid("mount worker has no matching live main process"));
            }
        }
        Ok(())
    }

    pub fn encode(&self) -> io::Result<Vec<u8>> {
        self.validate()?;
        let total = STORAGE_HEADER_LEN
            + self.mounts.len() * MOUNT_RECORD_LEN
            + self.pending_unmounts.len() * 4
            + self.workers.len() * MOUNT_WORKER_RECORD_LEN;
        let mut out = try_vec_with_capacity(total)?;
        out.extend_from_slice(STORAGE_MAGIC);
        out.extend_from_slice(&STORAGE_VERSION.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&self.graph_digest);
        out.extend_from_slice(&self.target.to_le_bytes());
        out.extend_from_slice(&self.unit_count.to_le_bytes());
        out.extend_from_slice(&(self.mounts.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.pending_unmounts.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.workers.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.unmounts_running.to_le_bytes());
        out.extend_from_slice(&self.automount_expirations.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        debug_assert_eq!(out.len(), STORAGE_HEADER_LEN);
        for mount in &self.mounts {
            out.extend_from_slice(&mount.unit.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&mount.identity.to_le_bytes());
        }
        for unit in &self.pending_unmounts {
            out.extend_from_slice(&unit.to_le_bytes());
        }
        for worker in &self.workers {
            out.extend_from_slice(&worker.unit.to_le_bytes());
            out.push(worker.process as u8);
            out.push(worker.kind);
            out.extend_from_slice(&0u16.to_le_bytes());
        }
        debug_assert_eq!(out.len(), total);
        Ok(out)
    }

    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() < STORAGE_HEADER_LEN
            || bytes.len() > MAX_STORAGE_BYTES
            || &bytes[..8] != STORAGE_MAGIC
            || read_u16(bytes, 8)? != STORAGE_VERSION
            || read_u16(bytes, 10)? != 0
            || read_u32(bytes, 12)? as usize != bytes.len()
            || read_u32(bytes, 76)? != 0
        {
            return Err(invalid("storage snapshot header or length is malformed"));
        }
        let mut graph_digest = [0; 32];
        graph_digest.copy_from_slice(&bytes[16..48]);
        let target = read_u32(bytes, 48)?;
        let unit_count = read_u32(bytes, 52)?;
        let mount_count = read_u32(bytes, 56)? as usize;
        let pending_count = read_u32(bytes, 60)? as usize;
        let worker_count = read_u32(bytes, 64)? as usize;
        let unmounts_running = read_u32(bytes, 68)?;
        let automount_expirations = read_u32(bytes, 72)?;
        if mount_count > MAX_LIFECYCLE_UNITS
            || pending_count > MAX_LIFECYCLE_UNITS
            || worker_count > MAX_LIFECYCLE_UNITS * 5
        {
            return Err(invalid("storage snapshot record count is out of bounds"));
        }
        let mounts_end = STORAGE_HEADER_LEN
            .checked_add(
                mount_count
                    .checked_mul(MOUNT_RECORD_LEN)
                    .ok_or_else(|| invalid("storage mount count overflow"))?,
            )
            .ok_or_else(|| invalid("storage snapshot length overflow"))?;
        let pending_end = mounts_end
            .checked_add(
                pending_count
                    .checked_mul(4)
                    .ok_or_else(|| invalid("pending unmount count overflow"))?,
            )
            .ok_or_else(|| invalid("storage snapshot length overflow"))?;
        let expected_end = pending_end
            .checked_add(
                worker_count
                    .checked_mul(MOUNT_WORKER_RECORD_LEN)
                    .ok_or_else(|| invalid("mount worker count overflow"))?,
            )
            .ok_or_else(|| invalid("storage snapshot length overflow"))?;
        if expected_end != bytes.len() {
            return Err(invalid("storage snapshot counts do not match its length"));
        }

        let mut mounts = try_vec_with_capacity(mount_count)?;
        for index in 0..mount_count {
            let start = STORAGE_HEADER_LEN + index * MOUNT_RECORD_LEN;
            if read_u32(bytes, start + 4)? != 0 {
                return Err(invalid("mounted identity reserved bytes are nonzero"));
            }
            mounts.push(MountRecord {
                unit: read_u32(bytes, start)?,
                identity: read_u128(bytes, start + 8)?,
            });
        }
        let mut pending_unmounts = try_vec_with_capacity(pending_count)?;
        for index in 0..pending_count {
            pending_unmounts.push(read_u32(bytes, mounts_end + index * 4)?);
        }
        let mut workers = try_vec_with_capacity(worker_count)?;
        for index in 0..worker_count {
            let start = pending_end + index * MOUNT_WORKER_RECORD_LEN;
            if read_u16(bytes, start + 6)? != 0 {
                return Err(invalid("mount worker reserved bytes are nonzero"));
            }
            workers.push(MountWorkerRecord {
                unit: read_u32(bytes, start)?,
                process: ProcessRole::try_from(bytes[start + 4])?,
                kind: bytes[start + 5],
            });
        }
        let snapshot = Self {
            graph_digest,
            target,
            unit_count,
            mounts,
            pending_unmounts,
            workers,
            unmounts_running,
            automount_expirations,
        };
        snapshot.validate()?;
        Ok(snapshot)
    }
}

impl LogReaderSnapshot {
    fn validate(&self) -> io::Result<()> {
        if self.unit_count == 0
            || self.unit_count as usize > MAX_LIFECYCLE_UNITS
            || self.target >= self.unit_count
            || self.next_source_token == 0
            || self.readers.len() > MAX_ENTRIES
        {
            return Err(invalid("log-reader snapshot bounds are invalid"));
        }
        let mut previous = 0;
        for reader in &self.readers {
            if reader.token == 0
                || reader.token <= previous
                || reader.token >= self.next_source_token
                || reader.unit >= self.unit_count
                || reader.level > 1
                || reader.partial_line.len() > crate::logs::MAX_LINE
                || reader.tokens > 32
                || reader.refill_monotonic_ns == u64::MAX
            {
                return Err(invalid("log-reader snapshot record is invalid"));
            }
            previous = reader.token;
        }
        Ok(())
    }

    fn validate_manifest(&self, manifest: &DescriptorManifest) -> io::Result<()> {
        self.validate()?;
        manifest.validate()?;
        if self.graph_digest != manifest.graph_digest
            || self.target != manifest.target
            || self.unit_count != manifest.unit_count
        {
            return Err(invalid(
                "log-reader snapshot and descriptor manifest identify different manager state",
            ));
        }
        let mut readers = try_hash_map_with_capacity(self.readers.len())?;
        for reader in &self.readers {
            readers.insert(reader.token, reader.unit);
        }
        let descriptor_count = manifest
            .entries
            .iter()
            .filter(|entry| entry.role == DescriptorRole::LogReader)
            .count();
        let mut descriptors = try_hash_map_with_capacity(descriptor_count)?;
        for entry in &manifest.entries {
            if entry.role == DescriptorRole::LogReader {
                let token = entry
                    .source
                    .ok_or_else(|| invalid("log-reader descriptor has no source token"))?;
                let unit = entry
                    .unit
                    .ok_or_else(|| invalid("log-reader descriptor has no unit owner"))?;
                if descriptors.insert(token, unit).is_some() {
                    return Err(invalid("duplicate log-reader descriptor token"));
                }
            }
        }
        if readers != descriptors {
            return Err(invalid(
                "log-reader snapshot does not match manager descriptors",
            ));
        }
        Ok(())
    }

    fn validate_lifecycle(&self, lifecycle: &LifecycleSnapshot) -> io::Result<()> {
        self.validate()?;
        lifecycle.validate()?;
        if self.graph_digest != lifecycle.graph_digest
            || self.target != lifecycle.target
            || self.unit_count != lifecycle.unit_count
            || self.next_source_token != lifecycle.next_source_token
        {
            return Err(invalid(
                "log-reader and lifecycle snapshots identify different manager state",
            ));
        }
        Ok(())
    }

    pub fn encode(&self) -> io::Result<Vec<u8>> {
        self.validate()?;
        let payload_len = self.readers.iter().try_fold(0usize, |length, reader| {
            length
                .checked_add(LOG_READER_RECORD_LEN)
                .and_then(|length| length.checked_add(reader.partial_line.len()))
                .ok_or_else(|| invalid("log-reader snapshot length overflow"))
        })?;
        let total = LOG_READER_HEADER_LEN
            .checked_add(payload_len)
            .filter(|&length| length <= MAX_LOG_READER_BYTES && length <= u32::MAX as usize)
            .ok_or_else(|| invalid("log-reader snapshot exceeds maximum length"))?;
        let mut out = try_vec_with_capacity(total)?;
        out.extend_from_slice(LOG_READER_MAGIC);
        out.extend_from_slice(&LOG_READER_VERSION.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&self.graph_digest);
        out.extend_from_slice(&self.target.to_le_bytes());
        out.extend_from_slice(&self.unit_count.to_le_bytes());
        out.extend_from_slice(&self.next_source_token.to_le_bytes());
        out.extend_from_slice(&(self.readers.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        debug_assert_eq!(out.len(), LOG_READER_HEADER_LEN);
        for reader in &self.readers {
            out.extend_from_slice(&reader.token.to_le_bytes());
            out.extend_from_slice(&reader.unit.to_le_bytes());
            out.push(reader.level);
            out.push(u8::from(reader.dropped));
            out.push(reader.tokens);
            out.push(0);
            out.extend_from_slice(&reader.refill_monotonic_ns.to_le_bytes());
            out.extend_from_slice(&(reader.partial_line.len() as u32).to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&reader.partial_line);
        }
        debug_assert_eq!(out.len(), total);
        Ok(out)
    }

    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() < LOG_READER_HEADER_LEN || bytes.len() > MAX_LOG_READER_BYTES {
            return Err(invalid("log-reader snapshot length is out of bounds"));
        }
        if &bytes[..8] != LOG_READER_MAGIC
            || read_u16(bytes, 8)? != LOG_READER_VERSION
            || read_u16(bytes, 10)? != 0
            || read_u32(bytes, 12)? as usize != bytes.len()
            || read_u32(bytes, 68)? != 0
        {
            return Err(invalid("log-reader snapshot header is malformed"));
        }
        let mut graph_digest = [0; 32];
        graph_digest.copy_from_slice(&bytes[16..48]);
        let target = read_u32(bytes, 48)?;
        let unit_count = read_u32(bytes, 52)?;
        let next_source_token = read_u64(bytes, 56)?;
        let count = read_u32(bytes, 64)? as usize;
        if count > MAX_ENTRIES {
            return Err(invalid("log-reader count is out of bounds"));
        }
        let mut readers = try_vec_with_capacity(count)?;
        let mut offset = LOG_READER_HEADER_LEN;
        for _ in 0..count {
            let end = offset
                .checked_add(LOG_READER_RECORD_LEN)
                .ok_or_else(|| invalid("log-reader record length overflow"))?;
            let record = bytes
                .get(offset..end)
                .ok_or_else(|| invalid("truncated log-reader record"))?;
            if record[15] != 0 || read_u32(record, 28)? != 0 {
                return Err(invalid("reserved log-reader fields are nonzero"));
            }
            let line_len = read_u32(record, 24)? as usize;
            if line_len > crate::logs::MAX_LINE {
                return Err(invalid("log-reader partial line exceeds maximum length"));
            }
            let line_end = end
                .checked_add(line_len)
                .ok_or_else(|| invalid("log-reader line length overflow"))?;
            let partial_line = try_copy_slice(
                bytes
                    .get(end..line_end)
                    .ok_or_else(|| invalid("truncated log-reader partial line"))?,
            )?;
            readers.push(LogReaderRecord {
                token: read_u64(record, 0)?,
                unit: read_u32(record, 8)?,
                level: record[12],
                dropped: decode_bool(record[13])?,
                tokens: record[14],
                refill_monotonic_ns: read_u64(record, 16)?,
                partial_line,
            });
            offset = line_end;
        }
        if offset != bytes.len() {
            return Err(invalid("trailing log-reader snapshot bytes"));
        }
        let snapshot = Self {
            graph_digest,
            target,
            unit_count,
            next_source_token,
            readers,
        };
        snapshot.validate()?;
        Ok(snapshot)
    }
}

impl LogRingSnapshot {
    fn validate(&self) -> io::Result<()> {
        if self.unit_count == 0
            || self.unit_count as usize > MAX_LIFECYCLE_UNITS
            || self.target >= self.unit_count
        {
            return Err(invalid("log-ring manager identity is out of bounds"));
        }
        self.ring.validate(self.unit_count as usize)
    }

    fn validate_manifest(&self, manifest: &DescriptorManifest) -> io::Result<()> {
        self.validate()?;
        manifest.validate()?;
        if self.graph_digest != manifest.graph_digest
            || self.target != manifest.target
            || self.unit_count != manifest.unit_count
        {
            return Err(invalid(
                "log-ring snapshot and descriptor manifest identify different manager state",
            ));
        }
        Ok(())
    }

    fn validate_lifecycle(&self, lifecycle: &LifecycleSnapshot) -> io::Result<()> {
        self.validate()?;
        lifecycle.validate()?;
        if self.graph_digest != lifecycle.graph_digest
            || self.target != lifecycle.target
            || self.unit_count != lifecycle.unit_count
        {
            return Err(invalid(
                "log-ring and lifecycle snapshots identify different manager state",
            ));
        }
        Ok(())
    }

    pub fn encode(&self) -> io::Result<Vec<u8>> {
        self.validate()?;
        let payload_len = self
            .ring
            .records
            .iter()
            .try_fold(0usize, |length, record| {
                let name_len = match &record.unit {
                    crate::logs::SnapshotUnit::Live(_) => 0,
                    crate::logs::SnapshotUnit::Removed(name) => name.len(),
                };
                length
                    .checked_add(LOG_RING_RECORD_LEN)
                    .and_then(|length| length.checked_add(name_len))
                    .and_then(|length| length.checked_add(record.text.len()))
                    .ok_or_else(|| invalid("log-ring snapshot length overflow"))
            })?;
        let total = LOG_RING_HEADER_LEN
            .checked_add(payload_len)
            .filter(|&length| length <= MAX_LOG_RING_BYTES && length <= u32::MAX as usize)
            .ok_or_else(|| invalid("log-ring snapshot exceeds maximum length"))?;
        let mut out = try_vec_with_capacity(total)?;
        out.extend_from_slice(LOG_RING_MAGIC);
        out.extend_from_slice(&LOG_RING_VERSION.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&self.graph_digest);
        out.extend_from_slice(&self.target.to_le_bytes());
        out.extend_from_slice(&self.unit_count.to_le_bytes());
        out.extend_from_slice(&self.ring.cursor.epoch.to_le_bytes());
        out.extend_from_slice(&self.ring.cursor.seq.to_le_bytes());
        out.extend_from_slice(&(self.ring.records.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        debug_assert_eq!(out.len(), LOG_RING_HEADER_LEN);
        for record in &self.ring.records {
            let (unit, unit_name) = match &record.unit {
                crate::logs::SnapshotUnit::Live(id) => (*id, &[][..]),
                crate::logs::SnapshotUnit::Removed(name) => (u32::MAX, name.as_bytes()),
            };
            out.extend_from_slice(&record.seq.to_le_bytes());
            out.extend_from_slice(&record.at_ms.to_le_bytes());
            out.extend_from_slice(&record.wall_ms.to_le_bytes());
            out.extend_from_slice(&unit.to_le_bytes());
            out.push(record.level);
            out.extend_from_slice(&(unit_name.len() as u16).to_le_bytes());
            out.extend_from_slice(&(record.text.len() as u16).to_le_bytes());
            out.extend_from_slice(&[0; 3]);
            out.extend_from_slice(unit_name);
            out.extend_from_slice(record.text.as_bytes());
        }
        debug_assert_eq!(out.len(), total);
        Ok(out)
    }

    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() < LOG_RING_HEADER_LEN || bytes.len() > MAX_LOG_RING_BYTES {
            return Err(invalid("log-ring snapshot length is out of bounds"));
        }
        if &bytes[..8] != LOG_RING_MAGIC
            || read_u16(bytes, 8)? != LOG_RING_VERSION
            || read_u16(bytes, 10)? != 0
            || read_u32(bytes, 12)? as usize != bytes.len()
            || read_u32(bytes, 76)? != 0
        {
            return Err(invalid("log-ring snapshot header is malformed"));
        }
        let mut graph_digest = [0; 32];
        graph_digest.copy_from_slice(&bytes[16..48]);
        let target = read_u32(bytes, 48)?;
        let unit_count = read_u32(bytes, 52)?;
        let epoch = read_u64(bytes, 56)?;
        let sequence = read_u64(bytes, 64)?;
        let count = read_u32(bytes, 72)? as usize;
        if count > crate::logs::MAX_RECORDS {
            return Err(invalid("log-ring record count is out of bounds"));
        }
        let mut records = try_vec_with_capacity(count)?;
        let mut offset = LOG_RING_HEADER_LEN;
        for _ in 0..count {
            let record_end = offset
                .checked_add(LOG_RING_RECORD_LEN)
                .ok_or_else(|| invalid("log-ring record length overflow"))?;
            let record = bytes
                .get(offset..record_end)
                .ok_or_else(|| invalid("truncated log-ring record"))?;
            if record[41..44] != [0; 3] {
                return Err(invalid("reserved log-ring record fields are nonzero"));
            }
            let name_len = read_u16(record, 37)? as usize;
            let text_len = read_u16(record, 39)? as usize;
            if name_len > crate::logs::MAX_REMOVED_UNIT_NAME || text_len > crate::logs::MAX_LINE {
                return Err(invalid("log-ring string length is out of bounds"));
            }
            let name_end = record_end
                .checked_add(name_len)
                .ok_or_else(|| invalid("log-ring unit name length overflow"))?;
            let text_end = name_end
                .checked_add(text_len)
                .ok_or_else(|| invalid("log-ring text length overflow"))?;
            let unit = read_u32(record, 32)?;
            let unit_name = bytes
                .get(record_end..name_end)
                .ok_or_else(|| invalid("truncated log-ring unit name"))?;
            let text = bytes
                .get(name_end..text_end)
                .ok_or_else(|| invalid("truncated log-ring text"))?;
            let unit = if unit == u32::MAX {
                crate::logs::SnapshotUnit::Removed(try_clone_str(
                    std::str::from_utf8(unit_name)
                        .map_err(|_| invalid("log-ring unit name is not UTF-8"))?,
                )?)
            } else {
                if name_len != 0 {
                    return Err(invalid("live log-ring unit has an unexpected name"));
                }
                crate::logs::SnapshotUnit::Live(unit)
            };
            records.push(crate::logs::SnapshotRecord {
                at_ms: read_u64(record, 8)?,
                wall_ms: read_u128(record, 16)?,
                seq: read_u64(record, 0)?,
                unit,
                level: record[36],
                text: try_clone_str(
                    std::str::from_utf8(text).map_err(|_| invalid("log-ring text is not UTF-8"))?,
                )?,
            });
            offset = text_end;
        }
        if offset != bytes.len() {
            return Err(invalid("trailing log-ring snapshot bytes"));
        }
        let snapshot = Self {
            graph_digest,
            target,
            unit_count,
            ring: crate::logs::LogsSnapshot {
                cursor: crate::log_protocol::Cursor {
                    epoch,
                    seq: sequence,
                },
                records,
            },
        };
        snapshot.validate()?;
        Ok(snapshot)
    }
}

impl PathWatchSnapshot {
    fn validate(&self) -> io::Result<()> {
        self.validate_len().map(|_| ())
    }

    fn validate_len(&self) -> io::Result<usize> {
        if self.unit_count == 0
            || self.unit_count as usize > MAX_LIFECYCLE_UNITS
            || self.target >= self.unit_count
            || self.watches.len() > self.unit_count as usize
        {
            return Err(invalid("path-watch manager identity is out of bounds"));
        }
        let mut sources = try_hash_set_with_capacity(self.watches.len())?;
        let mut units = try_hash_set_with_capacity(self.watches.len())?;
        let mut monitors = 0usize;
        let mut routes = 0usize;
        let mut total = PATH_WATCH_HEADER_LEN;
        for watch in &self.watches {
            if watch.source == 0
                || watch.unit >= self.unit_count
                || !sources.insert(watch.source)
                || !units.insert(watch.unit)
                || watch.monitors.is_empty()
                || watch.monitors.len() > MAX_LIFECYCLE_UNITS
            {
                return Err(invalid("path-watch identity or monitor count is invalid"));
            }
            total = total
                .checked_add(PATH_WATCH_RECORD_LEN)
                .ok_or_else(|| invalid("path-watch snapshot length overflow"))?;
            monitors = monitors
                .checked_add(watch.monitors.len())
                .ok_or_else(|| invalid("path monitor count overflow"))?;
            for monitor in &watch.monitors {
                if monitor.subject_parent_fd.is_some_and(|fd| fd < 3)
                    || monitor.subject_directory_fd.is_some_and(|fd| fd < 3)
                    || (monitor.subject_directory_fd.is_some()
                        && monitor.subject_parent_fd.is_none())
                {
                    return Err(invalid("path subject descriptor references are invalid"));
                }
                total = total
                    .checked_add(PATH_MONITOR_RECORD_LEN)
                    .ok_or_else(|| invalid("path-watch snapshot length overflow"))?;
                routes = routes
                    .checked_add(monitor.routes.len())
                    .ok_or_else(|| invalid("path route count overflow"))?;
                for route in &monitor.routes {
                    if route.watch_descriptor <= 0
                        || route.child.as_ref().is_some_and(|name| {
                            name.is_empty() || name.len() > MAX_PATH_NAME_BYTES || name.contains(&0)
                        })
                        || route.glob.as_ref().is_some_and(|pattern| {
                            pattern.is_empty()
                                || pattern.len() > MAX_PATH_NAME_BYTES
                                || pattern.contains(&0)
                        })
                    {
                        return Err(invalid("path route descriptor or label is invalid"));
                    }
                    total = total
                        .checked_add(PATH_ROUTE_RECORD_LEN)
                        .and_then(|length| {
                            length.checked_add(route.child.as_ref().map_or(0, Vec::len))
                        })
                        .and_then(|length| {
                            length.checked_add(route.glob.as_ref().map_or(0, Vec::len))
                        })
                        .ok_or_else(|| invalid("path route length overflow"))?;
                }
            }
        }
        if monitors > MAX_PATH_ROUTES || routes > MAX_PATH_ROUTES {
            return Err(invalid(
                "path-watch monitor or route count is out of bounds",
            ));
        }
        if total > MAX_PATH_WATCH_BYTES || total > u32::MAX as usize {
            return Err(invalid("path-watch snapshot exceeds maximum length"));
        }
        Ok(total)
    }

    fn validate_manifest(&self, manifest: &DescriptorManifest) -> io::Result<()> {
        self.validate()?;
        manifest.validate()?;
        if self.graph_digest != manifest.graph_digest
            || self.target != manifest.target
            || self.unit_count != manifest.unit_count
        {
            return Err(invalid(
                "path-watch snapshot and descriptor manifest identify different manager state",
            ));
        }
        let activation_count = manifest
            .entries
            .iter()
            .filter(|entry| entry.role == DescriptorRole::ActivationWatch)
            .count();
        let mut activation = try_hash_map_with_capacity(activation_count)?;
        for entry in &manifest.entries {
            if entry.role == DescriptorRole::ActivationWatch
                && let Some(source) = entry.source
            {
                activation.insert(source, entry.unit);
            }
        }
        let mut watch_sources = try_hash_map_with_capacity(self.watches.len())?;
        for watch in &self.watches {
            watch_sources.insert(watch.source, watch.unit);
        }
        let subject_fd_count = self.watches.iter().try_fold(0usize, |count, watch| {
            watch.monitors.iter().try_fold(count, |count, monitor| {
                let monitor_fds = usize::from(monitor.subject_parent_fd.is_some())
                    + usize::from(monitor.subject_directory_fd.is_some());
                count
                    .checked_add(monitor_fds)
                    .ok_or_else(|| invalid("path subject descriptor count overflow"))
            })
        })?;
        let mut subject_fds = try_hash_set_with_capacity(subject_fd_count)?;
        for watch in &self.watches {
            if activation.get(&watch.source) != Some(&Some(watch.unit)) {
                return Err(invalid(
                    "path-watch source has no matching activation descriptor",
                ));
            }
            for monitor in &watch.monitors {
                for (fd, role) in [
                    (monitor.subject_parent_fd, DescriptorRole::PathSubjectParent),
                    (
                        monitor.subject_directory_fd,
                        DescriptorRole::PathSubjectDirectory,
                    ),
                ] {
                    let Some(fd) = fd else {
                        continue;
                    };
                    if !subject_fds.insert(fd) {
                        return Err(invalid("path subject descriptor is assigned twice"));
                    }
                    if !manifest.entries.iter().any(|entry| {
                        entry.fd == fd
                            && entry.role == role
                            && entry.source == Some(watch.source)
                            && entry.unit == Some(watch.unit)
                    }) {
                        return Err(invalid(
                            "path subject descriptor does not match its manifest owner",
                        ));
                    }
                }
            }
        }
        for entry in &manifest.entries {
            if matches!(
                entry.role,
                DescriptorRole::PathSubjectParent | DescriptorRole::PathSubjectDirectory
            ) && (entry
                .source
                .is_none_or(|source| !watch_sources.contains_key(&source))
                || !subject_fds.contains(&entry.fd))
            {
                return Err(invalid(
                    "path subject descriptor has no path-watch snapshot",
                ));
            }
        }
        Ok(())
    }

    pub fn encode(&self) -> io::Result<Vec<u8>> {
        let total = self.validate_len()?;
        let mut out = try_vec_with_capacity(total)?;
        out.extend_from_slice(PATH_WATCH_MAGIC);
        out.extend_from_slice(&PATH_WATCH_VERSION.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&self.graph_digest);
        out.extend_from_slice(&self.target.to_le_bytes());
        out.extend_from_slice(&self.unit_count.to_le_bytes());
        out.extend_from_slice(&(self.watches.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        debug_assert_eq!(out.len(), PATH_WATCH_HEADER_LEN);
        for watch in &self.watches {
            out.extend_from_slice(&watch.source.to_le_bytes());
            out.extend_from_slice(&watch.unit.to_le_bytes());
            out.extend_from_slice(&watch.last_fire_monotonic_ns.to_le_bytes());
            out.extend_from_slice(&(watch.monitors.len() as u32).to_le_bytes());
            for monitor in &watch.monitors {
                let flags = u32::from(monitor.observed.is_some())
                    | (u32::from(monitor.subject_parent_fd.is_some()) << 1)
                    | (u32::from(monitor.subject_directory_fd.is_some()) << 2);
                out.extend_from_slice(&flags.to_le_bytes());
                let (device, inode) = monitor.observed.unwrap_or_default();
                out.extend_from_slice(&device.to_le_bytes());
                out.extend_from_slice(&inode.to_le_bytes());
                out.extend_from_slice(&(monitor.routes.len() as u32).to_le_bytes());
                out.extend_from_slice(&monitor.subject_parent_fd.unwrap_or(0).to_le_bytes());
                out.extend_from_slice(&monitor.subject_directory_fd.unwrap_or(0).to_le_bytes());
                for route in &monitor.routes {
                    let flags = u8::from(route.terminal)
                        | (u8::from(route.child.is_some()) << 1)
                        | (u8::from(route.glob.is_some()) << 2);
                    out.extend_from_slice(&route.watch_descriptor.to_le_bytes());
                    out.push(flags);
                    out.extend_from_slice(
                        &(route.child.as_ref().map_or(0, Vec::len) as u16).to_le_bytes(),
                    );
                    out.extend_from_slice(
                        &(route.glob.as_ref().map_or(0, Vec::len) as u16).to_le_bytes(),
                    );
                    out.extend_from_slice(&[0; 3]);
                    if let Some(child) = &route.child {
                        out.extend_from_slice(child);
                    }
                    if let Some(glob) = &route.glob {
                        out.extend_from_slice(glob);
                    }
                }
            }
        }
        debug_assert_eq!(out.len(), total);
        out[12..16].copy_from_slice(&(total as u32).to_le_bytes());
        Ok(out)
    }

    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() < PATH_WATCH_HEADER_LEN || bytes.len() > MAX_PATH_WATCH_BYTES {
            return Err(invalid("path-watch snapshot length is out of bounds"));
        }
        if &bytes[..8] != PATH_WATCH_MAGIC
            || read_u16(bytes, 8)? != PATH_WATCH_VERSION
            || read_u16(bytes, 10)? != 0
            || read_u32(bytes, 12)? as usize != bytes.len()
            || read_u32(bytes, 60)? != 0
        {
            return Err(invalid("path-watch snapshot header is malformed"));
        }
        let mut graph_digest = [0; 32];
        graph_digest.copy_from_slice(&bytes[16..48]);
        let target = read_u32(bytes, 48)?;
        let unit_count = read_u32(bytes, 52)?;
        let watch_count = read_u32(bytes, 56)? as usize;
        if watch_count > MAX_LIFECYCLE_UNITS {
            return Err(invalid("path-watch count is out of bounds"));
        }
        let mut watches = try_vec_with_capacity(watch_count)?;
        let mut offset = PATH_WATCH_HEADER_LEN;
        let mut route_count = 0usize;
        for _ in 0..watch_count {
            let fixed_end = offset
                .checked_add(PATH_WATCH_RECORD_LEN)
                .ok_or_else(|| invalid("path-watch record length overflow"))?;
            let fixed = bytes
                .get(offset..fixed_end)
                .ok_or_else(|| invalid("truncated path-watch record"))?;
            let monitor_count = read_u32(fixed, 20)? as usize;
            if monitor_count == 0 || monitor_count > MAX_LIFECYCLE_UNITS {
                return Err(invalid("path-watch monitor count is out of bounds"));
            }
            let mut monitors = try_vec_with_capacity(monitor_count)?;
            offset = fixed_end;
            for _ in 0..monitor_count {
                let monitor_end = offset
                    .checked_add(PATH_MONITOR_RECORD_LEN)
                    .ok_or_else(|| invalid("path monitor length overflow"))?;
                let monitor = bytes
                    .get(offset..monitor_end)
                    .ok_or_else(|| invalid("truncated path monitor record"))?;
                let flags = read_u32(monitor, 0)?;
                if flags & !7 != 0 {
                    return Err(invalid("unknown path monitor flags"));
                }
                let observed = if flags & 1 != 0 {
                    Some((read_u64(monitor, 4)?, read_u64(monitor, 12)?))
                } else {
                    if read_u64(monitor, 4)? != 0 || read_u64(monitor, 12)? != 0 {
                        return Err(invalid("absent path identity contains values"));
                    }
                    None
                };
                let routes_in_monitor = read_u32(monitor, 20)? as usize;
                let parent_raw = read_u32(monitor, 24)?;
                let directory_raw = read_u32(monitor, 28)?;
                if (flags & 2 != 0) != (parent_raw != 0) || (flags & 4 != 0) != (directory_raw != 0)
                {
                    return Err(invalid("path subject descriptor flags are inconsistent"));
                }
                route_count = route_count
                    .checked_add(routes_in_monitor)
                    .ok_or_else(|| invalid("path route count overflow"))?;
                if route_count > MAX_PATH_ROUTES {
                    return Err(invalid("path route count is out of bounds"));
                }
                offset = monitor_end;
                let mut routes = try_vec_with_capacity(routes_in_monitor)?;
                for _ in 0..routes_in_monitor {
                    let route_end = offset
                        .checked_add(PATH_ROUTE_RECORD_LEN)
                        .ok_or_else(|| invalid("path route length overflow"))?;
                    let route = bytes
                        .get(offset..route_end)
                        .ok_or_else(|| invalid("truncated path route"))?;
                    let flags = route[4];
                    if flags & !7 != 0 || route[9..12] != [0; 3] {
                        return Err(invalid("path route flags or reserved fields are invalid"));
                    }
                    let child_len = read_u16(route, 5)? as usize;
                    let glob_len = read_u16(route, 7)? as usize;
                    if child_len > MAX_PATH_NAME_BYTES
                        || glob_len > MAX_PATH_NAME_BYTES
                        || (flags & 2 != 0) != (child_len != 0)
                        || (flags & 4 != 0) != (glob_len != 0)
                    {
                        return Err(invalid("path route label lengths are invalid"));
                    }
                    let child_end = route_end
                        .checked_add(child_len)
                        .ok_or_else(|| invalid("path child label length overflow"))?;
                    let glob_end = child_end
                        .checked_add(glob_len)
                        .ok_or_else(|| invalid("path glob label length overflow"))?;
                    let child = bytes
                        .get(route_end..child_end)
                        .ok_or_else(|| invalid("truncated path child label"))?;
                    let glob = bytes
                        .get(child_end..glob_end)
                        .ok_or_else(|| invalid("truncated path glob label"))?;
                    if child.contains(&0) || glob.contains(&0) {
                        return Err(invalid("path route label contains NUL"));
                    }
                    let child = if flags & 2 != 0 {
                        Some(try_copy_slice(child)?)
                    } else {
                        None
                    };
                    let glob = if flags & 4 != 0 {
                        Some(try_copy_slice(glob)?)
                    } else {
                        None
                    };
                    routes.push(PathRouteRecord {
                        watch_descriptor: read_u32(route, 0)? as i32,
                        child,
                        glob,
                        terminal: flags & 1 != 0,
                    });
                    offset = glob_end;
                }
                monitors.push(PathMonitorRecord {
                    observed,
                    subject_parent_fd: (flags & 2 != 0).then_some(parent_raw),
                    subject_directory_fd: (flags & 4 != 0).then_some(directory_raw),
                    routes,
                });
            }
            watches.push(PathWatchRecord {
                source: read_u64(fixed, 0)?,
                unit: read_u32(fixed, 8)?,
                last_fire_monotonic_ns: read_u64(fixed, 12)?,
                monitors,
            });
        }
        if offset != bytes.len() {
            return Err(invalid("trailing path-watch snapshot bytes"));
        }
        let snapshot = Self {
            graph_digest,
            target,
            unit_count,
            watches,
        };
        snapshot.validate()?;
        Ok(snapshot)
    }
}

impl SocketActivationSnapshot {
    fn validate(&self) -> io::Result<()> {
        if self.unit_count == 0
            || self.unit_count as usize > MAX_LIFECYCLE_UNITS
            || self.target >= self.unit_count
            || self.watches.len() > self.unit_count as usize
            || self.queues.len() > self.unit_count as usize
        {
            return Err(invalid(
                "socket-activation manager identity is out of bounds",
            ));
        }
        let mut total = SOCKET_ACTIVATION_HEADER_LEN;
        let mut previous_source = 0;
        let mut watch_units = try_hash_set_with_capacity(self.watches.len())?;
        for watch in &self.watches {
            if watch.source == 0
                || watch.source <= previous_source
                || watch.unit >= self.unit_count
                || watch.target >= self.unit_count
                || !watch_units.insert(watch.unit)
            {
                return Err(invalid("socket-watch identity or ordering is invalid"));
            }
            previous_source = watch.source;
            total = total
                .checked_add(SOCKET_WATCH_RECORD_LEN)
                .ok_or_else(|| invalid("socket-activation length overflow"))?;
        }
        let mut previous_unit = None;
        let mut accepted = 0usize;
        for queue in &self.queues {
            if queue.unit >= self.unit_count
                || previous_unit.is_some_and(|previous| queue.unit <= previous)
                || queue.fds.is_empty()
                || queue.fds.len() > MAX_ACCEPTED_CONNECTIONS_PER_UNIT
            {
                return Err(invalid("accepted-connection queue bounds are invalid"));
            }
            previous_unit = Some(queue.unit);
            accepted = accepted
                .checked_add(queue.fds.len())
                .ok_or_else(|| invalid("accepted-connection count overflow"))?;
            total = total
                .checked_add(SOCKET_QUEUE_HEADER_LEN)
                .and_then(|length| length.checked_add(queue.fds.len().checked_mul(4)?))
                .ok_or_else(|| invalid("socket-activation length overflow"))?;
        }
        if accepted > MAX_LIFECYCLE_UNITS * MAX_ACCEPTED_CONNECTIONS_PER_UNIT
            || total > MAX_SOCKET_ACTIVATION_BYTES
            || total > u32::MAX as usize
        {
            return Err(invalid("socket-activation snapshot exceeds its bounds"));
        }
        let mut queued_fds = try_hash_set_with_capacity(accepted)?;
        for queue in &self.queues {
            for &fd in &queue.fds {
                if fd < 3 || !queued_fds.insert(fd) {
                    return Err(invalid(
                        "accepted-connection descriptor is invalid or duplicated",
                    ));
                }
            }
        }
        Ok(())
    }

    fn validate_manifest(&self, manifest: &DescriptorManifest) -> io::Result<()> {
        self.validate()?;
        manifest.validate()?;
        if self.graph_digest != manifest.graph_digest
            || self.target != manifest.target
            || self.unit_count != manifest.unit_count
        {
            return Err(invalid(
                "socket-activation snapshot and descriptor manifest identify different manager state",
            ));
        }
        let activation_count = manifest
            .entries
            .iter()
            .filter(|entry| entry.role == DescriptorRole::ActivationWatch)
            .count();
        let mut activation = try_hash_map_with_capacity(activation_count)?;
        for entry in &manifest.entries {
            if entry.role == DescriptorRole::ActivationWatch
                && let Some(source) = entry.source
            {
                activation.insert(source, entry.unit);
            }
        }
        for watch in &self.watches {
            if activation.get(&watch.source) != Some(&Some(watch.unit)) {
                return Err(invalid(
                    "socket-watch source has no matching activation descriptor",
                ));
            }
        }

        let accepted_count = manifest
            .entries
            .iter()
            .filter(|entry| entry.role == DescriptorRole::AcceptedConnection)
            .count();
        let mut manifest_queues = try_hash_map_with_capacity::<u32, Vec<u32>>(accepted_count)?;
        for entry in &manifest.entries {
            if entry.role == DescriptorRole::AcceptedConnection {
                let unit = entry
                    .unit
                    .ok_or_else(|| invalid("accepted connection has no unit owner"))?;
                let fds = manifest_queues.entry(unit).or_default();
                fds.try_reserve(1).map_err(io::Error::other)?;
                fds.push(entry.fd);
            }
        }
        if manifest_queues.len() != self.queues.len() {
            return Err(invalid(
                "accepted-connection descriptors do not match their queue snapshots",
            ));
        }
        for queue in &self.queues {
            let Some(mut expected) = manifest_queues.remove(&queue.unit) else {
                return Err(invalid(
                    "accepted-connection queue has no manifest descriptors",
                ));
            };
            let mut actual = try_copy_slice(&queue.fds)?;
            expected.sort_unstable();
            actual.sort_unstable();
            if actual != expected {
                return Err(invalid(
                    "accepted-connection queue descriptors do not match their manifest owners",
                ));
            }
        }
        if !manifest_queues.is_empty() {
            return Err(invalid(
                "accepted-connection descriptor has no queue snapshot",
            ));
        }
        Ok(())
    }

    fn validate_lifecycle(&self, lifecycle: &LifecycleSnapshot) -> io::Result<()> {
        lifecycle.validate()?;
        if self.graph_digest != lifecycle.graph_digest
            || self.target != lifecycle.target
            || self.unit_count != lifecycle.unit_count
        {
            return Err(invalid(
                "socket-activation snapshot and lifecycle identify different manager state",
            ));
        }
        let mut queue_counts = try_hash_map_with_capacity(self.queues.len())?;
        for queue in &self.queues {
            queue_counts.insert(queue.unit, queue.fds.len() as u32);
        }
        for state in &lifecycle.units {
            if state.accepted_connections != queue_counts.get(&state.unit).copied().unwrap_or(0) {
                return Err(invalid(
                    "accepted-connection queue length differs from unit lifecycle state",
                ));
            }
        }
        Ok(())
    }

    pub fn encode(&self) -> io::Result<Vec<u8>> {
        self.validate()?;
        let total = self
            .watches
            .iter()
            .try_fold(SOCKET_ACTIVATION_HEADER_LEN, |length, _| {
                length.checked_add(SOCKET_WATCH_RECORD_LEN)
            })
            .and_then(|length| {
                self.queues.iter().try_fold(length, |length, queue| {
                    length
                        .checked_add(SOCKET_QUEUE_HEADER_LEN)?
                        .checked_add(queue.fds.len().checked_mul(4)?)
                })
            })
            .ok_or_else(|| invalid("socket-activation length overflow"))?;
        if total > MAX_SOCKET_ACTIVATION_BYTES || total > u32::MAX as usize {
            return Err(invalid("socket-activation snapshot exceeds its bounds"));
        }
        let mut out = try_vec_with_capacity(total)?;
        out.extend_from_slice(SOCKET_ACTIVATION_MAGIC);
        out.extend_from_slice(&SOCKET_ACTIVATION_VERSION.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&self.graph_digest);
        out.extend_from_slice(&self.target.to_le_bytes());
        out.extend_from_slice(&self.unit_count.to_le_bytes());
        out.extend_from_slice(&(self.watches.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.queues.len() as u32).to_le_bytes());
        debug_assert_eq!(out.len(), SOCKET_ACTIVATION_HEADER_LEN);
        for watch in &self.watches {
            out.extend_from_slice(&watch.source.to_le_bytes());
            out.extend_from_slice(&watch.unit.to_le_bytes());
            out.extend_from_slice(&watch.target.to_le_bytes());
            let flags = u32::from(watch.armed) | (u32::from(watch.bound_path.is_some()) << 1);
            out.extend_from_slice(&flags.to_le_bytes());
            let (device, inode) = watch.bound_path.unwrap_or_default();
            out.extend_from_slice(&device.to_le_bytes());
            out.extend_from_slice(&inode.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
        }
        for queue in &self.queues {
            out.extend_from_slice(&queue.unit.to_le_bytes());
            out.extend_from_slice(&(queue.fds.len() as u32).to_le_bytes());
            for &fd in &queue.fds {
                out.extend_from_slice(&fd.to_le_bytes());
            }
        }
        debug_assert_eq!(out.len(), total);
        Ok(out)
    }

    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() < SOCKET_ACTIVATION_HEADER_LEN
            || bytes.len() > MAX_SOCKET_ACTIVATION_BYTES
            || &bytes[..8] != SOCKET_ACTIVATION_MAGIC
            || read_u16(bytes, 8)? != SOCKET_ACTIVATION_VERSION
            || read_u16(bytes, 10)? != 0
            || read_u32(bytes, 12)? as usize != bytes.len()
        {
            return Err(invalid("socket-activation header or length is malformed"));
        }
        let mut graph_digest = [0; 32];
        graph_digest.copy_from_slice(&bytes[16..48]);
        let target = read_u32(bytes, 48)?;
        let unit_count = read_u32(bytes, 52)?;
        let watch_count = read_u32(bytes, 56)? as usize;
        let queue_count = read_u32(bytes, 60)? as usize;
        if unit_count == 0
            || unit_count as usize > MAX_LIFECYCLE_UNITS
            || watch_count > unit_count as usize
            || queue_count > unit_count as usize
        {
            return Err(invalid("socket-activation record counts are out of bounds"));
        }
        let mut offset = SOCKET_ACTIVATION_HEADER_LEN;
        let mut watches = try_vec_with_capacity(watch_count)?;
        for _ in 0..watch_count {
            let end = offset
                .checked_add(SOCKET_WATCH_RECORD_LEN)
                .ok_or_else(|| invalid("socket-watch length overflow"))?;
            let record = bytes
                .get(offset..end)
                .ok_or_else(|| invalid("truncated socket-watch record"))?;
            let flags = read_u32(record, 16)?;
            if flags & !3 != 0 || read_u32(record, 36)? != 0 {
                return Err(invalid("socket-watch flags or reserved bytes are invalid"));
            }
            let device = read_u64(record, 20)?;
            let inode = read_u64(record, 28)?;
            if flags & 2 == 0 && (device != 0 || inode != 0) {
                return Err(invalid("absent socket path identity contains values"));
            }
            watches.push(SocketWatchRecord {
                source: read_u64(record, 0)?,
                unit: read_u32(record, 8)?,
                target: read_u32(record, 12)?,
                armed: flags & 1 != 0,
                bound_path: (flags & 2 != 0).then_some((device, inode)),
            });
            offset = end;
        }
        let mut queues = try_vec_with_capacity(queue_count)?;
        let mut total_connections = 0usize;
        for _ in 0..queue_count {
            let header_end = offset
                .checked_add(SOCKET_QUEUE_HEADER_LEN)
                .ok_or_else(|| invalid("accepted-connection queue length overflow"))?;
            let header = bytes
                .get(offset..header_end)
                .ok_or_else(|| invalid("truncated accepted-connection queue"))?;
            let unit = read_u32(header, 0)?;
            let count = read_u32(header, 4)? as usize;
            if count == 0 || count > MAX_ACCEPTED_CONNECTIONS_PER_UNIT {
                return Err(invalid("accepted-connection queue count is out of bounds"));
            }
            total_connections = total_connections
                .checked_add(count)
                .ok_or_else(|| invalid("accepted-connection count overflow"))?;
            if total_connections > MAX_LIFECYCLE_UNITS * MAX_ACCEPTED_CONNECTIONS_PER_UNIT {
                return Err(invalid("accepted-connection count exceeds maximum"));
            }
            let end = header_end
                .checked_add(
                    count
                        .checked_mul(4)
                        .ok_or_else(|| invalid("accepted-connection queue byte length overflow"))?,
                )
                .ok_or_else(|| invalid("accepted-connection queue byte length overflow"))?;
            let _fds = bytes
                .get(header_end..end)
                .ok_or_else(|| invalid("truncated accepted-connection descriptors"))?;
            let mut fds = try_vec_with_capacity(count)?;
            for index in 0..count {
                fds.push(read_u32(bytes, header_end + index * 4)?);
            }
            queues.push(AcceptedConnectionQueueRecord { unit, fds });
            offset = end;
        }
        if offset != bytes.len() {
            return Err(invalid("trailing socket-activation snapshot bytes"));
        }
        let snapshot = Self {
            graph_digest,
            target,
            unit_count,
            watches,
            queues,
        };
        snapshot.validate()?;
        Ok(snapshot)
    }
}

impl HandoffSnapshot {
    pub fn validate(&self) -> io::Result<()> {
        self.lifecycle.validate_manifest(&self.manifest)?;
        self.scheduler.validate_manifest(&self.manifest)?;
        self.scheduler.validate_lifecycle(&self.lifecycle)?;
        self.requests.validate_manifest(&self.manifest)?;
        self.requests.validate_lifecycle(&self.lifecycle)?;
        self.requests.validate_sources(&self.manifest)?;
        self.log_readers.validate_manifest(&self.manifest)?;
        self.log_readers.validate_lifecycle(&self.lifecycle)?;
        self.log_ring.validate_manifest(&self.manifest)?;
        self.log_ring.validate_lifecycle(&self.lifecycle)?;
        self.path_watches.validate_manifest(&self.manifest)?;
        self.socket_activations.validate_manifest(&self.manifest)?;
        self.socket_activations
            .validate_lifecycle(&self.lifecycle)?;
        self.automounts.validate_manifest(&self.manifest)?;
        self.automounts.validate_requests(&self.requests)?;
        self.timers.validate_manifest(&self.manifest)?;
        self.timers.validate_requests(&self.requests)?;
        self.timers.validate_lifecycle(&self.lifecycle)?;
        self.storage.validate_manifest(&self.manifest)?;
        self.storage.validate_lifecycle(&self.lifecycle)?;
        let request_token_count = self
            .requests
            .clients
            .len()
            .checked_add(self.requests.log_waiters.len())
            .ok_or_else(|| invalid("manager request token count overflow"))?;
        let mut request_tokens = try_hash_set_with_capacity(request_token_count)?;
        for record in &self.requests.clients {
            request_tokens.insert(record.token);
        }
        for record in &self.requests.log_waiters {
            request_tokens.insert(record.token);
        }
        let notification_count = self
            .manifest
            .entries
            .iter()
            .filter(|entry| entry.role == DescriptorRole::NotifySocket)
            .count();
        let mut notification_units = try_hash_set_with_capacity(notification_count)?;
        for entry in &self.manifest.entries {
            if entry.role != DescriptorRole::NotifySocket {
                continue;
            }
            let unit = entry
                .unit
                .ok_or_else(|| invalid("notification descriptor has no unit owner"))?;
            let source = entry
                .source
                .ok_or_else(|| invalid("notification descriptor has no source token"))?;
            if source >= self.requests.next_source_token
                || !notification_units.insert(unit)
                || !request_tokens.insert(source)
            {
                return Err(invalid(
                    "notification source token is stale, duplicated, or shared",
                ));
            }
        }
        if self
            .log_readers
            .readers
            .iter()
            .any(|record| request_tokens.contains(&record.token))
        {
            return Err(invalid(
                "source token is shared by unrelated manager records",
            ));
        }
        let mut path_sources = try_hash_set_with_capacity(self.path_watches.watches.len())?;
        for watch in &self.path_watches.watches {
            path_sources.insert(watch.source);
        }
        let mut socket_sources = try_hash_set_with_capacity(self.socket_activations.watches.len())?;
        for watch in &self.socket_activations.watches {
            socket_sources.insert(watch.source);
        }
        let mut automount_sources = try_hash_set_with_capacity(self.automounts.watches.len())?;
        for watch in &self.automounts.watches {
            automount_sources.insert(watch.source);
        }
        let mut timer_sources = try_hash_set_with_capacity(self.timers.watches.len())?;
        for watch in &self.timers.watches {
            timer_sources.insert(watch.source);
        }
        if self.path_watches.watches.iter().any(|watch| {
            socket_sources.contains(&watch.source)
                || automount_sources.contains(&watch.source)
                || timer_sources.contains(&watch.source)
                || request_tokens.contains(&watch.source)
                || self
                    .log_readers
                    .readers
                    .iter()
                    .any(|reader| reader.token == watch.source)
        }) || self.socket_activations.watches.iter().any(|watch| {
            watch.source >= self.requests.next_source_token
                || path_sources.contains(&watch.source)
                || request_tokens.contains(&watch.source)
                || self
                    .log_readers
                    .readers
                    .iter()
                    .any(|reader| reader.token == watch.source)
        }) || self.automounts.watches.iter().any(|watch| {
            watch.source >= self.requests.next_source_token
                || path_sources.contains(&watch.source)
                || socket_sources.contains(&watch.source)
                || timer_sources.contains(&watch.source)
                || request_tokens.contains(&watch.source)
                || self
                    .log_readers
                    .readers
                    .iter()
                    .any(|reader| reader.token == watch.source)
        }) || self.timers.watches.iter().any(|watch| {
            watch.source >= self.requests.next_source_token
                || path_sources.contains(&watch.source)
                || socket_sources.contains(&watch.source)
                || automount_sources.contains(&watch.source)
                || request_tokens.contains(&watch.source)
                || self
                    .log_readers
                    .readers
                    .iter()
                    .any(|reader| reader.token == watch.source)
        }) {
            return Err(invalid(
                "activation source token is stale or shared by unrelated state",
            ));
        }
        Ok(())
    }

    /// Validate the live exec-restore subset: stable unit states, foreground
    /// main-process pidfds, optional service cgroup handles, service log
    /// readers, and exactly the requesting control connection.
    pub fn validate_supported_reexec(&self, client_fd: u32) -> io::Result<u64> {
        self.validate()?;
        let adaptive = self.scheduler.concurrency == 1;
        if adaptive != self.scheduler.pressure.is_some()
            || self
                .manifest
                .entries
                .iter()
                .any(|entry| entry.role == DescriptorRole::PressureReader)
        {
            return Err(invalid(
                "adaptive scheduling state is incomplete or uses legacy pressure descriptors",
            ));
        }
        let client_deadline = self
            .requests
            .clients
            .first()
            .map(|client| client.deadline_monotonic_ns);
        let mut lifecycle_deadlines = try_vec_with_capacity(self.lifecycle.units.len())?;
        for unit in &self.lifecycle.units {
            if unit.deadline_monotonic_ns != u64::MAX {
                lifecycle_deadlines.push((unit.unit, unit.deadline_monotonic_ns));
            }
        }
        let mut scheduler_deadlines = try_vec_with_capacity(self.scheduler.deadlines.len())?;
        for deadline in &self.scheduler.deadlines {
            scheduler_deadlines.push((deadline.unit, deadline.reload, deadline.monotonic_ns));
        }
        lifecycle_deadlines.sort_unstable();
        scheduler_deadlines.sort_unstable();
        const DEADLINE_SNAPSHOT_TOLERANCE_NS: u64 = 5_000_000;
        if scheduler_deadlines.iter().any(|(_, reload, _)| *reload)
            || scheduler_deadlines.len() != lifecycle_deadlines.len()
            || scheduler_deadlines
                .iter()
                .map(|(unit, _, deadline)| (*unit, *deadline))
                .zip(&lifecycle_deadlines)
                .any(
                    |(
                        (scheduler_unit, scheduler_deadline),
                        (lifecycle_unit, lifecycle_deadline),
                    )| {
                        scheduler_unit != *lifecycle_unit
                            || scheduler_deadline.abs_diff(*lifecycle_deadline)
                                > DEADLINE_SNAPSHOT_TOLERANCE_NS
                    },
                )
        {
            return Err(invalid(
                "unit and scheduler deadline snapshots do not match",
            ));
        }
        let expected_timer = client_deadline
            .into_iter()
            .chain(
                self.scheduler
                    .deadlines
                    .iter()
                    .map(|deadline| deadline.monotonic_ns),
            )
            .min();
        let timer_matches_next_deadline = expected_timer.is_some_and(|deadline| {
            self.scheduler.armed_monotonic_ns == u64::MAX
                || self.scheduler.armed_monotonic_ns.abs_diff(deadline) <= 5_000_000
        });
        if self.scheduler.starting != 0
            || self.scheduler.starting_storage != 0
            || self.scheduler.reap_more
            || !timer_matches_next_deadline
            || !self.scheduler.ready.is_empty()
            || self.requests.clients.len() != 1
            || !self.requests.log_waiters.is_empty()
            || self
                .automounts
                .watches
                .iter()
                .any(|watch| watch.request_kind != 0 || watch.request_token != 0)
            || !self.storage.pending_unmounts.is_empty()
            || !self.storage.workers.is_empty()
            || self.storage.unmounts_running != 0
            || self.storage.automount_expirations != 0
        {
            return Err(invalid(
                "manager is outside the supported exec-restore state",
            ));
        }

        for role in [
            DescriptorRole::Epoll,
            DescriptorRole::Signal,
            DescriptorRole::ManagerTimer,
            DescriptorRole::ControlListener,
            DescriptorRole::ControlLock,
        ] {
            if self
                .manifest
                .entries
                .iter()
                .filter(|entry| entry.role == role)
                .count()
                != 1
            {
                return Err(invalid("handoff has an invalid core descriptor set"));
            }
        }
        let client = &self.requests.clients[0];
        if client.goal.is_some() || client.start_accepted {
            return Err(invalid("re-exec client has a pending unit job"));
        }
        let mut client_entry = None;
        for entry in &self.manifest.entries {
            if entry.role == DescriptorRole::ControlClient && client_entry.replace(entry).is_some()
            {
                return Err(invalid(
                    "re-exec client descriptor does not match its request",
                ));
            }
        }
        let Some(client_entry) = client_entry else {
            return Err(invalid(
                "re-exec client descriptor does not match its request",
            ));
        };
        if client_entry.fd != client_fd || client_entry.source != Some(client.token) {
            return Err(invalid(
                "re-exec client descriptor does not match its request",
            ));
        }

        let pidfd_count = self
            .manifest
            .entries
            .iter()
            .filter(|entry| {
                entry.role == DescriptorRole::Pidfd && entry.process == ProcessRole::Main
            })
            .count();
        let cgroup_count = self
            .manifest
            .entries
            .iter()
            .filter(|entry| {
                entry.role == DescriptorRole::ProcessCgroup && entry.process == ProcessRole::Main
            })
            .count();
        let notification_count = self
            .manifest
            .entries
            .iter()
            .filter(|entry| {
                entry.role == DescriptorRole::NotifySocket && entry.process == ProcessRole::None
            })
            .count();
        let mut pidfds = try_hash_map_with_capacity::<u32, usize>(pidfd_count)?;
        let mut cgroups = try_hash_map_with_capacity::<u32, usize>(cgroup_count)?;
        let mut notifications = try_hash_map_with_capacity::<u32, usize>(notification_count)?;
        let mut timer_units = try_hash_set_with_capacity(self.timers.watches.len())?;
        for watch in &self.timers.watches {
            timer_units.insert(watch.unit);
        }
        let mut path_units = try_hash_set_with_capacity(self.path_watches.watches.len())?;
        for watch in &self.path_watches.watches {
            path_units.insert(watch.unit);
        }
        let mut socket_units = try_hash_set_with_capacity(self.socket_activations.watches.len())?;
        for watch in &self.socket_activations.watches {
            socket_units.insert(watch.unit);
        }
        let mut automount_units = try_hash_set_with_capacity(self.automounts.watches.len())?;
        for watch in &self.automounts.watches {
            automount_units.insert(watch.unit);
        }
        if self.path_watches.watches.iter().any(|watch| {
            watch.source >= self.requests.next_source_token
                || self
                    .requests
                    .clients
                    .iter()
                    .any(|client| client.token == watch.source)
                || self
                    .requests
                    .log_waiters
                    .iter()
                    .any(|waiter| waiter.token == watch.source)
                || self
                    .log_readers
                    .readers
                    .iter()
                    .any(|reader| reader.token == watch.source)
        }) {
            return Err(invalid("path activation source token is stale or shared"));
        }
        if self.socket_activations.watches.iter().any(|watch| {
            watch.source >= self.requests.next_source_token
                || self
                    .requests
                    .clients
                    .iter()
                    .any(|client| client.token == watch.source)
                || self
                    .requests
                    .log_waiters
                    .iter()
                    .any(|waiter| waiter.token == watch.source)
                || self
                    .log_readers
                    .readers
                    .iter()
                    .any(|reader| reader.token == watch.source)
        }) {
            return Err(invalid("socket activation source token is stale or shared"));
        }
        for entry in &self.manifest.entries {
            match entry.role {
                DescriptorRole::Epoll
                | DescriptorRole::Signal
                | DescriptorRole::ManagerTimer
                | DescriptorRole::ControlListener
                | DescriptorRole::ControlLock
                | DescriptorRole::ControlClient
                | DescriptorRole::PressureCpu
                | DescriptorRole::PressureMemory => {}
                DescriptorRole::Pidfd if entry.process == ProcessRole::Main => {
                    let unit = entry
                        .unit
                        .ok_or_else(|| invalid("main pidfd has no unit owner"))?;
                    *pidfds.entry(unit).or_default() += 1;
                }
                DescriptorRole::ProcessCgroup if entry.process == ProcessRole::Main => {
                    let unit = entry
                        .unit
                        .ok_or_else(|| invalid("main cgroup has no unit owner"))?;
                    *cgroups.entry(unit).or_default() += 1;
                }
                DescriptorRole::LogReader if entry.process == ProcessRole::None => {}
                DescriptorRole::NotifySocket if entry.process == ProcessRole::None => {
                    let unit = entry
                        .unit
                        .ok_or_else(|| invalid("notification socket has no unit owner"))?;
                    *notifications.entry(unit).or_default() += 1;
                }
                DescriptorRole::TimerWatch if entry.process == ProcessRole::None => {
                    if entry.unit.is_none() || entry.source.is_none() {
                        return Err(invalid("timerfd descriptor has no unit or source owner"));
                    }
                }
                DescriptorRole::ActivationWatch if entry.process == ProcessRole::None => {
                    let unit = entry
                        .unit
                        .ok_or_else(|| invalid("path activation descriptor has no unit owner"))?;
                    let source = entry
                        .source
                        .ok_or_else(|| invalid("path activation descriptor has no source owner"))?;
                    let path_watch = self
                        .path_watches
                        .watches
                        .iter()
                        .any(|watch| watch.unit == unit && watch.source == source);
                    let socket_watch = self
                        .socket_activations
                        .watches
                        .iter()
                        .any(|watch| watch.unit == unit && watch.source == source);
                    let automount_watch = self
                        .automounts
                        .watches
                        .iter()
                        .any(|watch| watch.unit == unit && watch.source == source);
                    if !path_watch && !socket_watch && !automount_watch {
                        return Err(invalid(
                            "activation descriptor has no supported path, socket, or automount record",
                        ));
                    }
                }
                DescriptorRole::ActivationControl if entry.process == ProcessRole::None => {
                    let unit = entry
                        .unit
                        .ok_or_else(|| invalid("automount control has no unit owner"))?;
                    let source = entry
                        .source
                        .ok_or_else(|| invalid("automount control has no source owner"))?;
                    if !self
                        .automounts
                        .watches
                        .iter()
                        .any(|watch| watch.unit == unit && watch.source == source)
                    {
                        return Err(invalid(
                            "automount control descriptor has no matching watch record",
                        ));
                    }
                }
                DescriptorRole::PathSubjectParent | DescriptorRole::PathSubjectDirectory
                    if entry.process == ProcessRole::None => {}
                DescriptorRole::AcceptedConnection if entry.process == ProcessRole::None => {
                    let unit = entry
                        .unit
                        .ok_or_else(|| invalid("accepted connection has no unit owner"))?;
                    if entry.source.is_some()
                        || !self
                            .socket_activations
                            .queues
                            .iter()
                            .any(|queue| queue.unit == unit && queue.fds.contains(&entry.fd))
                    {
                        return Err(invalid(
                            "accepted connection has no matching queued socket record",
                        ));
                    }
                }
                _ => return Err(invalid("handoff contains an unsupported descriptor role")),
            }
        }

        let mut active_process_units = try_hash_set_with_capacity(self.lifecycle.units.len())?;
        for unit in &self.lifecycle.units {
            let active = unit.phase == 3;
            let allowed_flags = if active {
                0b0001_1011
            } else {
                0b0100_0000_0011
            };
            let post_ready = unit.flags & (1 << 3) != 0;
            let post_done = unit.flags & (1 << 4) != 0;
            let hook_state_invalid = if active {
                post_ready != post_done
                    || post_ready != (unit.hook_indices[1] != 0)
                    || unit.hook_indices[2] != 0
            } else {
                unit.hook_indices != [0; 3]
            };
            if !matches!(unit.phase, 0 | 3 | 7)
                || unit.flags & !allowed_flags != 0
                || hook_state_invalid
                || unit.reload_deadline_monotonic_ns != u64::MAX
                || unit.process_pids[1..] != [0; 4]
                || (unit.deadline_monotonic_ns != u64::MAX
                    && (unit.phase != 3
                        || unit.flags & 1 == 0
                        || (unit.process_pids[0] <= 1
                            && !path_units.contains(&unit.unit)
                            && !automount_units.contains(&unit.unit))))
            {
                return Err(invalid(
                    "unit has unsupported process, transition, hook, deadline, or queued state",
                ));
            }
            let pid = unit.process_pids[0];
            if pid == 0 {
                if pidfds.contains_key(&unit.unit)
                    || cgroups.contains_key(&unit.unit)
                    || (unit.deadline_monotonic_ns != u64::MAX
                        && !path_units.contains(&unit.unit)
                        && !automount_units.contains(&unit.unit))
                {
                    return Err(invalid(
                        "descriptor exists for a unit without a main process",
                    ));
                }
                if timer_units.contains(&unit.unit) && (unit.phase != 3 || unit.flags & 1 == 0) {
                    return Err(invalid(
                        "timer activation watch is not attached to an active desired unit",
                    ));
                }
                if path_units.contains(&unit.unit)
                    && (unit.phase != 3
                        || unit.flags & 1 == 0
                        || unit.flags & (1 << 9) != 0
                        || unit.reload_deadline_monotonic_ns != u64::MAX)
                {
                    return Err(invalid(
                        "path activation watch is not attached to a stable active desired unit",
                    ));
                }
                if socket_units.contains(&unit.unit)
                    && (unit.phase != 3
                        || unit.flags & 1 == 0
                        || unit.flags & (1 << 9) != 0
                        || unit.deadline_monotonic_ns != u64::MAX
                        || unit.reload_deadline_monotonic_ns != u64::MAX)
                {
                    return Err(invalid(
                        "socket activation watch is not attached to a stable active desired unit",
                    ));
                }
                if automount_units.contains(&unit.unit)
                    && (unit.phase != 3
                        || unit.flags & 1 == 0
                        || unit.flags & (1 << 9) != 0
                        || (unit.deadline_monotonic_ns != u64::MAX
                            && !self.storage.mounts.iter().any(|mount| {
                                mount.unit != unit.unit
                                    && !automount_units.contains(&mount.unit)
                                    && self.lifecycle.units.get(mount.unit as usize).is_some_and(
                                        |backing| backing.phase == 3 && backing.flags & 1 != 0,
                                    )
                            }))
                        || unit.reload_deadline_monotonic_ns != u64::MAX)
                {
                    return Err(invalid(
                        "automount watch is not attached to a stable active desired unit",
                    ));
                }
                continue;
            }
            if timer_units.contains(&unit.unit)
                || path_units.contains(&unit.unit)
                || socket_units.contains(&unit.unit)
                || automount_units.contains(&unit.unit)
            {
                return Err(invalid(
                    "activation watch conflicts with a main service process",
                ));
            }
            if unit.phase != 3 || unit.flags & 1 == 0 || pid <= 1 {
                return Err(invalid("main process is not a stable active unit"));
            }
            if pidfds.get(&unit.unit) != Some(&1)
                || cgroups.get(&unit.unit).is_some_and(|count| *count != 1)
            {
                return Err(invalid("main process descriptor inventory is incomplete"));
            }
            active_process_units.insert(unit.unit);
        }
        if pidfds
            .keys()
            .any(|unit| !active_process_units.contains(unit))
            || cgroups
                .keys()
                .any(|unit| !active_process_units.contains(unit))
            || notifications
                .iter()
                .any(|(unit, count)| *count != 1 || !active_process_units.contains(unit))
            || self
                .log_readers
                .readers
                .iter()
                .any(|reader| !active_process_units.contains(&reader.unit))
        {
            return Err(invalid(
                "runtime descriptor has no active main process owner",
            ));
        }
        Ok(client.token)
    }

    pub fn encode(&self) -> io::Result<Vec<u8>> {
        self.validate()?;
        let manifest = self.manifest.encode()?;
        let lifecycle = self.lifecycle.encode()?;
        let scheduler = self.scheduler.encode()?;
        let requests = self.requests.encode()?;
        let log_readers = self.log_readers.encode()?;
        let log_ring = self.log_ring.encode()?;
        let path_watches = self.path_watches.encode()?;
        let socket_activations = self.socket_activations.encode()?;
        let automounts = self.automounts.encode()?;
        let timers = self.timers.encode()?;
        let storage = self.storage.encode()?;
        let total = HANDOFF_HEADER_LEN
            .checked_add(manifest.len())
            .and_then(|length| length.checked_add(lifecycle.len()))
            .and_then(|length| length.checked_add(scheduler.len()))
            .and_then(|length| length.checked_add(requests.len()))
            .and_then(|length| length.checked_add(log_readers.len()))
            .and_then(|length| length.checked_add(log_ring.len()))
            .and_then(|length| length.checked_add(path_watches.len()))
            .and_then(|length| length.checked_add(socket_activations.len()))
            .and_then(|length| length.checked_add(automounts.len()))
            .and_then(|length| length.checked_add(timers.len()))
            .and_then(|length| length.checked_add(storage.len()))
            .filter(|&length| length <= MAX_HANDOFF_BYTES && length <= u32::MAX as usize)
            .ok_or_else(|| invalid("complete handoff length is out of bounds"))?;
        let mut out = try_vec_with_capacity(total)?;
        out.extend_from_slice(HANDOFF_MAGIC);
        out.extend_from_slice(&HANDOFF_VERSION.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(manifest.len() as u32).to_le_bytes());
        out.extend_from_slice(&(lifecycle.len() as u32).to_le_bytes());
        out.extend_from_slice(&(scheduler.len() as u32).to_le_bytes());
        out.extend_from_slice(&(requests.len() as u32).to_le_bytes());
        out.extend_from_slice(&(log_readers.len() as u32).to_le_bytes());
        out.extend_from_slice(&(log_ring.len() as u32).to_le_bytes());
        out.extend_from_slice(&(path_watches.len() as u32).to_le_bytes());
        out.extend_from_slice(&(socket_activations.len() as u32).to_le_bytes());
        out.extend_from_slice(&(automounts.len() as u32).to_le_bytes());
        out.extend_from_slice(&(timers.len() as u32).to_le_bytes());
        out.extend_from_slice(&(storage.len() as u32).to_le_bytes());
        out.extend_from_slice(&manifest);
        out.extend_from_slice(&lifecycle);
        out.extend_from_slice(&scheduler);
        out.extend_from_slice(&requests);
        out.extend_from_slice(&log_readers);
        out.extend_from_slice(&log_ring);
        out.extend_from_slice(&path_watches);
        out.extend_from_slice(&socket_activations);
        out.extend_from_slice(&automounts);
        out.extend_from_slice(&timers);
        out.extend_from_slice(&storage);
        debug_assert_eq!(out.len(), total);
        Ok(out)
    }

    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() < HANDOFF_HEADER_LEN_V5 || bytes.len() > MAX_HANDOFF_BYTES {
            return Err(invalid("complete handoff length is out of bounds"));
        }
        if &bytes[..8] != HANDOFF_MAGIC {
            return Err(invalid("invalid complete handoff magic"));
        }
        let version = read_u16(bytes, 8)?;
        let header_len = match version {
            HANDOFF_V5_VERSION => HANDOFF_HEADER_LEN_V5,
            HANDOFF_V6_VERSION => HANDOFF_HEADER_LEN_V6,
            HANDOFF_V7_VERSION => HANDOFF_HEADER_LEN_V7,
            HANDOFF_V8_VERSION => HANDOFF_HEADER_LEN_V8,
            HANDOFF_V9_VERSION => HANDOFF_HEADER_LEN,
            HANDOFF_VERSION => HANDOFF_HEADER_LEN,
            _ => {
                return Err(invalid("unsupported complete handoff version"));
            }
        };
        if bytes.len() < header_len {
            return Err(invalid("unsupported complete handoff version"));
        }
        if read_u16(bytes, 10)? != 0 {
            return Err(invalid("reserved complete handoff fields are nonzero"));
        }
        if read_u32(bytes, 12)? as usize != bytes.len() {
            return Err(invalid("complete handoff length does not match header"));
        }
        let manifest_len = read_u32(bytes, 16)? as usize;
        let lifecycle_len = read_u32(bytes, 20)? as usize;
        let scheduler_len = read_u32(bytes, 24)? as usize;
        let request_len = read_u32(bytes, 28)? as usize;
        let log_reader_len = read_u32(bytes, 32)? as usize;
        let log_ring_len = read_u32(bytes, 36)? as usize;
        let path_watch_len = read_u32(bytes, 40)? as usize;
        let socket_activation_len = if version >= HANDOFF_V6_VERSION {
            read_u32(bytes, 44)? as usize
        } else {
            0
        };
        let automount_len = if version >= HANDOFF_V7_VERSION {
            read_u32(bytes, 48)? as usize
        } else {
            0
        };
        let timer_len = if version >= HANDOFF_V8_VERSION {
            read_u32(bytes, 52)? as usize
        } else {
            0
        };
        let storage_len = if version >= HANDOFF_V9_VERSION {
            read_u32(bytes, 56)? as usize
        } else {
            0
        };
        if manifest_len > MAX_MANIFEST_BYTES
            || lifecycle_len > MAX_LIFECYCLE_BYTES
            || scheduler_len > MAX_SCHEDULER_BYTES
            || request_len
                > REQUEST_HEADER_LEN + (MAX_CONTROL_CLIENTS + MAX_LOG_WAITERS) * REQUEST_RECORD_LEN
            || log_reader_len > MAX_LOG_READER_BYTES
            || log_ring_len > MAX_LOG_RING_BYTES
            || path_watch_len > MAX_PATH_WATCH_BYTES
            || socket_activation_len > MAX_SOCKET_ACTIVATION_BYTES
            || automount_len > MAX_AUTOMOUNT_BYTES
            || timer_len > MAX_TIMER_ACTIVATION_BYTES
            || storage_len > MAX_STORAGE_BYTES
        {
            return Err(invalid("complete handoff section length is out of bounds"));
        }
        let manifest_end = header_len
            .checked_add(manifest_len)
            .ok_or_else(|| invalid("complete handoff length overflow"))?;
        let lifecycle_end = manifest_end
            .checked_add(lifecycle_len)
            .ok_or_else(|| invalid("complete handoff length overflow"))?;
        let expected_end = lifecycle_end
            .checked_add(scheduler_len)
            .ok_or_else(|| invalid("complete handoff length overflow"))?;
        let request_end = expected_end
            .checked_add(request_len)
            .ok_or_else(|| invalid("complete handoff length overflow"))?;
        let log_reader_end = request_end
            .checked_add(log_reader_len)
            .ok_or_else(|| invalid("complete handoff length overflow"))?;
        let log_ring_end = log_reader_end
            .checked_add(log_ring_len)
            .ok_or_else(|| invalid("complete handoff length overflow"))?;
        let path_watch_end = log_ring_end
            .checked_add(path_watch_len)
            .ok_or_else(|| invalid("complete handoff length overflow"))?;
        let socket_activation_end = path_watch_end
            .checked_add(socket_activation_len)
            .ok_or_else(|| invalid("complete handoff length overflow"))?;
        let automount_end = socket_activation_end
            .checked_add(automount_len)
            .ok_or_else(|| invalid("complete handoff length overflow"))?;
        let timer_end = automount_end
            .checked_add(timer_len)
            .ok_or_else(|| invalid("complete handoff length overflow"))?;
        let storage_end = timer_end
            .checked_add(storage_len)
            .ok_or_else(|| invalid("complete handoff length overflow"))?;
        if storage_end != bytes.len() {
            return Err(invalid("complete handoff sections do not match envelope"));
        }
        let manifest = DescriptorManifest::decode(&bytes[header_len..manifest_end])?;
        let socket_activations = if version >= HANDOFF_V6_VERSION {
            SocketActivationSnapshot::decode(&bytes[path_watch_end..socket_activation_end])?
        } else {
            SocketActivationSnapshot {
                graph_digest: manifest.graph_digest,
                target: manifest.target,
                unit_count: manifest.unit_count,
                watches: Vec::new(),
                queues: Vec::new(),
            }
        };
        let automounts = if version >= HANDOFF_V7_VERSION {
            AutomountSnapshot::decode(&bytes[socket_activation_end..automount_end])?
        } else {
            AutomountSnapshot::empty_for(&manifest)
        };
        let timers = if version >= HANDOFF_V8_VERSION {
            TimerActivationSnapshot::decode(&bytes[automount_end..timer_end])?
        } else {
            TimerActivationSnapshot::empty_for(&manifest)
        };
        let storage = if version >= HANDOFF_V9_VERSION {
            StorageSnapshot::decode(&bytes[timer_end..storage_end])?
        } else {
            StorageSnapshot::empty_for(&manifest)
        };
        let snapshot = Self {
            manifest,
            lifecycle: LifecycleSnapshot::decode(&bytes[manifest_end..lifecycle_end])?,
            scheduler: SchedulerSnapshot::decode(&bytes[lifecycle_end..expected_end])?,
            requests: RequestSnapshot::decode(&bytes[expected_end..request_end])?,
            log_readers: LogReaderSnapshot::decode(&bytes[request_end..log_reader_end])?,
            log_ring: LogRingSnapshot::decode(&bytes[log_reader_end..log_ring_end])?,
            path_watches: PathWatchSnapshot::decode(&bytes[log_ring_end..path_watch_end])?,
            socket_activations,
            automounts,
            timers,
            storage,
        };
        snapshot.validate()?;
        Ok(snapshot)
    }

    pub fn to_sealed_memfd(&self) -> io::Result<OwnedFd> {
        sealed_memfd(&self.encode()?)
    }

    #[cfg(feature = "vm-reexec-test")]
    pub fn to_sealed_memfd_with_vm_fault(&self, fault: VmHandoffFault) -> io::Result<OwnedFd> {
        let mut bytes = self.encode()?;
        match fault {
            VmHandoffFault::UnsupportedEnvelopeVersion => {
                bytes[8..10].copy_from_slice(&u16::MAX.to_le_bytes());
            }
            VmHandoffFault::MalformedDescriptorManifest => {
                let reserved = HANDOFF_HEADER_LEN + 10;
                let field = bytes
                    .get_mut(reserved..reserved + 2)
                    .ok_or_else(|| invalid("handoff test manifest field is out of bounds"))?;
                field.copy_from_slice(&1u16.to_le_bytes());
            }
        }
        sealed_memfd(&bytes)
    }

    pub fn from_sealed_memfd(fd: BorrowedFd<'_>) -> io::Result<Self> {
        Self::decode(&read_sealed_memfd(fd)?)
    }
}

impl LifecycleSnapshot {
    /// Require the unit-state projection and descriptor inventory to belong
    /// to the same loaded graph and active target before considering them as
    /// parts of one handoff generation.
    pub fn validate_manifest(&self, manifest: &DescriptorManifest) -> io::Result<()> {
        self.validate()?;
        manifest.validate()?;
        if self.graph_digest != manifest.graph_digest
            || self.target != manifest.target
            || self.unit_count != manifest.unit_count
        {
            return Err(invalid(
                "lifecycle snapshot and descriptor manifest identify different manager state",
            ));
        }
        Ok(())
    }

    pub fn encode(&self) -> io::Result<Vec<u8>> {
        self.validate()?;
        let failure_bytes = self
            .units
            .iter()
            .filter_map(|unit| unit.failure.as_ref())
            .try_fold(0usize, |total, failure| {
                total
                    .checked_add(failure.len())
                    .ok_or_else(|| invalid("lifecycle snapshot length overflow"))
            })?;
        let total = LIFECYCLE_HEADER_LEN
            .checked_add(
                UNIT_RECORD_LEN
                    .checked_mul(self.units.len())
                    .ok_or_else(|| invalid("lifecycle unit count overflow"))?,
            )
            .and_then(|length| length.checked_add(failure_bytes))
            .ok_or_else(|| invalid("lifecycle snapshot length overflow"))?;
        if total > MAX_LIFECYCLE_BYTES {
            return Err(invalid("lifecycle snapshot exceeds maximum length"));
        }

        let mut out = try_vec_with_capacity(total)?;
        out.extend_from_slice(LIFECYCLE_MAGIC);
        out.extend_from_slice(&LIFECYCLE_VERSION.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&self.graph_digest);
        out.extend_from_slice(&self.target.to_le_bytes());
        out.extend_from_slice(&self.unit_count.to_le_bytes());
        out.extend_from_slice(&(self.units.len() as u32).to_le_bytes());
        out.push(match self.boot_result {
            None => 0,
            Some(false) => 1,
            Some(true) => 2,
        });
        out.extend_from_slice(&[0; 3]);
        out.extend_from_slice(&self.capture_monotonic_ns.to_le_bytes());
        out.extend_from_slice(&self.manager_started_monotonic_ns.to_le_bytes());
        out.extend_from_slice(&self.next_source_token.to_le_bytes());
        out.extend_from_slice(&self.init_ms.to_le_bytes());
        debug_assert_eq!(out.len(), LIFECYCLE_HEADER_LEN);

        for unit in &self.units {
            out.extend_from_slice(&unit.unit.to_le_bytes());
            out.push(unit.phase);
            out.push(unit.exit_class);
            out.push(unit.retries);
            out.push(0);
            out.extend_from_slice(&unit.flags.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&unit.restarts.to_le_bytes());
            for index in unit.hook_indices {
                out.extend_from_slice(&index.to_le_bytes());
            }
            out.extend_from_slice(&unit.start_monotonic_ns.to_le_bytes());
            out.extend_from_slice(&unit.ready_monotonic_ns.to_le_bytes());
            out.extend_from_slice(&unit.deadline_monotonic_ns.to_le_bytes());
            out.extend_from_slice(&unit.reload_deadline_monotonic_ns.to_le_bytes());
            out.extend_from_slice(&unit.start_at_ms.to_le_bytes());
            out.extend_from_slice(&unit.ready_at_ms.to_le_bytes());
            out.extend_from_slice(&unit.observed_runtime_us.to_le_bytes());
            out.extend_from_slice(&unit.accepted_connections.to_le_bytes());
            for pid in unit.process_pids {
                out.extend_from_slice(&pid.to_le_bytes());
            }
            let failure = unit.failure.as_deref().unwrap_or("").as_bytes();
            out.extend_from_slice(&(failure.len() as u16).to_le_bytes());
            out.extend_from_slice(failure);
        }
        debug_assert_eq!(out.len(), total);
        Ok(out)
    }

    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() < LIFECYCLE_V1_HEADER_LEN || bytes.len() > MAX_LIFECYCLE_BYTES {
            return Err(invalid("lifecycle snapshot length is out of bounds"));
        }
        if &bytes[..8] != LIFECYCLE_MAGIC {
            return Err(invalid("invalid lifecycle snapshot magic"));
        }
        let version = read_u16(bytes, 8)?;
        let (header_len, init_ms) = match version {
            LIFECYCLE_V1_VERSION => {
                if bytes.len() < LIFECYCLE_V1_HEADER_LEN || bytes[88..92] != [0; 4] {
                    return Err(invalid("malformed v1 lifecycle header"));
                }
                (LIFECYCLE_V1_HEADER_LEN, 0)
            }
            LIFECYCLE_VERSION => {
                if bytes.len() < LIFECYCLE_HEADER_LEN {
                    return Err(invalid("truncated v2 lifecycle header"));
                }
                (LIFECYCLE_HEADER_LEN, read_u64(bytes, 88)?)
            }
            _ => return Err(invalid("unsupported or malformed lifecycle header")),
        };
        if read_u16(bytes, 10)? != 0 || bytes[61..64] != [0; 3] {
            return Err(invalid("unsupported or malformed lifecycle header"));
        }
        if read_u32(bytes, 12)? as usize != bytes.len() {
            return Err(invalid("lifecycle snapshot length does not match header"));
        }
        let target = read_u32(bytes, 48)?;
        let unit_count = read_u32(bytes, 52)?;
        let count = read_u32(bytes, 56)? as usize;
        if count > MAX_LIFECYCLE_UNITS {
            return Err(invalid("lifecycle unit count is out of bounds"));
        }
        let boot_result = match bytes[60] {
            0 => None,
            1 => Some(false),
            2 => Some(true),
            _ => return Err(invalid("invalid lifecycle boot result")),
        };
        let mut graph_digest = [0; 32];
        graph_digest.copy_from_slice(&bytes[16..48]);
        let mut units = try_vec_with_capacity(count)?;
        let mut offset = header_len;
        for _ in 0..count {
            let fixed_end = offset
                .checked_add(UNIT_RECORD_LEN)
                .ok_or_else(|| invalid("lifecycle record offset overflow"))?;
            let fixed = bytes
                .get(offset..fixed_end)
                .ok_or_else(|| invalid("truncated lifecycle unit record"))?;
            if fixed[7] != 0 || read_u16(fixed, 10)? != 0 {
                return Err(invalid("reserved lifecycle unit fields are nonzero"));
            }
            let failure_len = read_u16(fixed, 108)? as usize;
            if failure_len > MAX_FAILURE_BYTES {
                return Err(invalid("lifecycle failure message is too long"));
            }
            let failure_end = fixed_end
                .checked_add(failure_len)
                .ok_or_else(|| invalid("lifecycle failure offset overflow"))?;
            let failure_bytes = bytes
                .get(fixed_end..failure_end)
                .ok_or_else(|| invalid("truncated lifecycle failure message"))?;
            let failure = if failure_len == 0 {
                None
            } else {
                Some(try_clone_str(std::str::from_utf8(failure_bytes).map_err(
                    |_| invalid("lifecycle failure message is not UTF-8"),
                )?)?)
            };
            let mut hook_indices = [0; 3];
            for (index, slot) in hook_indices.iter_mut().enumerate() {
                *slot = read_u32(fixed, 16 + index * 4)?;
            }
            let mut timestamps = [0; 7];
            for (index, slot) in timestamps.iter_mut().enumerate() {
                *slot = read_u64(fixed, 28 + index * 8)?;
            }
            let mut process_pids = [0; 5];
            for (index, slot) in process_pids.iter_mut().enumerate() {
                *slot = read_u32(fixed, 88 + index * 4)?;
            }
            units.push(UnitLifecycleRecord {
                unit: read_u32(fixed, 0)?,
                phase: fixed[4],
                exit_class: fixed[5],
                retries: fixed[6],
                flags: read_u16(fixed, 8)?,
                restarts: read_u32(fixed, 12)?,
                hook_indices,
                start_monotonic_ns: timestamps[0],
                ready_monotonic_ns: timestamps[1],
                deadline_monotonic_ns: timestamps[2],
                reload_deadline_monotonic_ns: timestamps[3],
                start_at_ms: timestamps[4],
                ready_at_ms: timestamps[5],
                observed_runtime_us: timestamps[6],
                accepted_connections: read_u32(fixed, 84)?,
                process_pids,
                failure,
            });
            offset = failure_end;
        }
        if offset != bytes.len() {
            return Err(invalid("trailing lifecycle snapshot bytes"));
        }
        let mut capture = [0; 8];
        capture.copy_from_slice(&bytes[64..72]);
        let mut started = [0; 8];
        started.copy_from_slice(&bytes[72..80]);
        let snapshot = Self {
            graph_digest,
            target,
            unit_count,
            capture_monotonic_ns: u64::from_le_bytes(capture),
            manager_started_monotonic_ns: u64::from_le_bytes(started),
            next_source_token: read_u64(bytes, 80)?,
            init_ms,
            boot_result,
            units,
        };
        snapshot.validate()?;
        Ok(snapshot)
    }

    fn validate(&self) -> io::Result<()> {
        if self.unit_count == 0
            || self.unit_count as usize > MAX_LIFECYCLE_UNITS
            || self.target >= self.unit_count
            || self.units.len() != self.unit_count as usize
            || self.next_source_token == 0
        {
            return Err(invalid("lifecycle manager identity is out of bounds"));
        }
        let mut seen = try_vec_with_capacity(self.unit_count as usize)?;
        seen.resize(self.unit_count as usize, false);
        for unit in &self.units {
            if unit.unit >= self.unit_count
                || std::mem::replace(&mut seen[unit.unit as usize], true)
            {
                return Err(invalid("lifecycle unit index is invalid or duplicated"));
            }
            if unit.phase > 7 || unit.exit_class > 4 || unit.flags & !0x07ff != 0 {
                return Err(invalid("lifecycle unit state contains unknown values"));
            }
            if unit.failure.as_ref().is_some_and(|value| {
                value.len() > MAX_FAILURE_BYTES || value.as_bytes().contains(&0)
            }) {
                return Err(invalid("lifecycle failure message is invalid"));
            }
        }
        Ok(())
    }
}

impl SchedulerSnapshot {
    pub fn encode(&self) -> io::Result<Vec<u8>> {
        self.validate()?;
        let priority_count = usize::from(self.priorities.is_some()) * self.unit_count as usize;
        let total = SCHEDULER_HEADER_LEN
            .checked_add(
                self.ready
                    .len()
                    .checked_mul(SCHEDULER_QUEUE_LEN)
                    .ok_or_else(|| invalid("scheduler queue length overflow"))?,
            )
            .and_then(|len| {
                len.checked_add(self.deadlines.len().checked_mul(SCHEDULER_DEADLINE_LEN)?)
            })
            .and_then(|len| len.checked_add(self.samples.len().checked_mul(SCHEDULER_SAMPLE_LEN)?))
            .and_then(|len| len.checked_add(priority_count.checked_mul(8)?))
            .ok_or_else(|| invalid("scheduler snapshot length overflow"))?;
        if total > MAX_SCHEDULER_BYTES {
            return Err(invalid("scheduler snapshot exceeds maximum length"));
        }

        let mut out = try_vec_with_capacity(total)?;
        out.extend_from_slice(SCHEDULER_MAGIC);
        out.extend_from_slice(&SCHEDULER_VERSION.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&self.graph_digest);
        out.extend_from_slice(&self.target.to_le_bytes());
        out.extend_from_slice(&self.unit_count.to_le_bytes());
        out.extend_from_slice(&self.cpus.to_le_bytes());
        out.extend_from_slice(&self.configured_jobs.to_le_bytes());
        out.extend_from_slice(&self.storage_jobs.unwrap_or(0).to_le_bytes());
        out.extend_from_slice(&self.effective_jobs.to_le_bytes());
        out.extend_from_slice(&self.minimum_jobs.to_le_bytes());
        out.extend_from_slice(&self.starting.to_le_bytes());
        out.extend_from_slice(&self.starting_storage.to_le_bytes());
        out.push(self.concurrency);
        out.push(self.job_policy);
        let flags = u16::from(self.reap_more) | (u16::from(self.priorities.is_some()) << 1);
        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&self.next_source_token.to_le_bytes());
        out.extend_from_slice(&self.armed_monotonic_ns.to_le_bytes());
        out.extend_from_slice(&self.priority_trained.to_le_bytes());
        out.extend_from_slice(&(self.ready.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.deadlines.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.samples.len() as u32).to_le_bytes());
        let pressure_flags = self.pressure.map_or(0, |pressure| {
            1 | (u8::from(pressure.cpu_open) << 1)
                | (u8::from(pressure.memory_open) << 2)
                | (u8::from(pressure.previous_cpu.is_some()) << 3)
                | (u8::from(pressure.previous_memory_some.is_some()) << 4)
                | (u8::from(pressure.previous_memory_full.is_some()) << 5)
                | (u8::from(pressure.initialized) << 6)
        });
        out.push(pressure_flags);
        out.extend_from_slice(&[0; 3]);
        out.extend_from_slice(
            &self
                .pressure
                .map_or(0, |pressure| pressure.current)
                .to_le_bytes(),
        );
        for value in self.pressure.map_or([0; 4], |pressure| {
            [
                pressure.sampled_monotonic_ns,
                pressure.previous_cpu.unwrap_or(0),
                pressure.previous_memory_some.unwrap_or(0),
                pressure.previous_memory_full.unwrap_or(0),
            ]
        }) {
            out.extend_from_slice(&value.to_le_bytes());
        }
        debug_assert_eq!(out.len(), SCHEDULER_HEADER_LEN);

        for item in &self.ready {
            out.extend_from_slice(&item.unit.to_le_bytes());
            out.push(u8::from(item.storage));
            out.extend_from_slice(&[0; 3]);
            out.extend_from_slice(&item.priority.to_le_bytes());
        }
        for item in &self.deadlines {
            out.extend_from_slice(&item.unit.to_le_bytes());
            out.push(u8::from(item.reload));
            out.extend_from_slice(&[0; 3]);
            out.extend_from_slice(&item.monotonic_ns.to_le_bytes());
        }
        for item in &self.samples {
            out.extend_from_slice(&item.unit.to_le_bytes());
            out.push(u8::from(item.selected));
            out.extend_from_slice(&[0; 3]);
            out.extend_from_slice(&item.duration_us.to_le_bytes());
        }
        if let Some(priorities) = &self.priorities {
            for rank in priorities {
                out.extend_from_slice(&rank.to_le_bytes());
            }
        }
        debug_assert_eq!(out.len(), total);
        Ok(out)
    }

    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() < SCHEDULER_V1_HEADER_LEN || bytes.len() > MAX_SCHEDULER_BYTES {
            return Err(invalid("scheduler snapshot length is out of bounds"));
        }
        let version = read_u16(bytes, 8)?;
        let header_len = match version {
            SCHEDULER_V1_VERSION => SCHEDULER_V1_HEADER_LEN,
            SCHEDULER_VERSION => SCHEDULER_HEADER_LEN,
            _ => return Err(invalid("unsupported or malformed scheduler header")),
        };
        if bytes.len() < header_len || &bytes[..8] != SCHEDULER_MAGIC || read_u16(bytes, 10)? != 0 {
            return Err(invalid("unsupported or malformed scheduler header"));
        }
        if read_u32(bytes, 12)? as usize != bytes.len() {
            return Err(invalid("scheduler snapshot length does not match header"));
        }
        let target = read_u32(bytes, 48)?;
        let unit_count = read_u32(bytes, 52)?;
        if unit_count == 0 || unit_count as usize > MAX_LIFECYCLE_UNITS {
            return Err(invalid("scheduler unit count is out of bounds"));
        }
        let storage_jobs = read_u32(bytes, 64)?;
        let flags = read_u16(bytes, 86)?;
        if flags & !3 != 0 {
            return Err(invalid("unknown scheduler snapshot flags"));
        }
        let priority_trained = read_u32(bytes, 104)?;
        let ready_count = read_u32(bytes, 108)? as usize;
        let deadline_count = read_u32(bytes, 112)? as usize;
        let sample_count = read_u32(bytes, 116)? as usize;
        if ready_count > unit_count as usize
            || deadline_count > unit_count as usize * 2
            || (sample_count != 0 && sample_count != unit_count as usize)
        {
            return Err(invalid("scheduler record count is out of bounds"));
        }
        let priority_count = usize::from(flags & 2 != 0) * unit_count as usize;
        let expected = header_len
            .checked_add(
                ready_count
                    .checked_mul(SCHEDULER_QUEUE_LEN)
                    .ok_or_else(|| invalid("scheduler queue count overflow"))?,
            )
            .and_then(|len| len.checked_add(deadline_count.checked_mul(SCHEDULER_DEADLINE_LEN)?))
            .and_then(|len| len.checked_add(sample_count.checked_mul(SCHEDULER_SAMPLE_LEN)?))
            .and_then(|len| len.checked_add(priority_count.checked_mul(8)?))
            .ok_or_else(|| invalid("scheduler snapshot length overflow"))?;
        if expected != bytes.len() {
            return Err(invalid(
                "scheduler record counts do not match snapshot length",
            ));
        }

        let mut graph_digest = [0; 32];
        graph_digest.copy_from_slice(&bytes[16..48]);
        let mut ready = try_vec_with_capacity(ready_count)?;
        let mut deadlines = try_vec_with_capacity(deadline_count)?;
        let mut samples = try_vec_with_capacity(sample_count)?;
        let mut offset = header_len;
        for _ in 0..ready_count {
            let record = &bytes[offset..offset + SCHEDULER_QUEUE_LEN];
            if record[5..8] != [0; 3] {
                return Err(invalid("reserved scheduler queue fields are nonzero"));
            }
            ready.push(SchedulerQueueRecord {
                unit: read_u32(record, 0)?,
                priority: read_u64(record, 8)?,
                storage: decode_bool(record[4])?,
            });
            offset += SCHEDULER_QUEUE_LEN;
        }
        for _ in 0..deadline_count {
            let record = &bytes[offset..offset + SCHEDULER_DEADLINE_LEN];
            if record[5..8] != [0; 3] {
                return Err(invalid("reserved scheduler deadline fields are nonzero"));
            }
            deadlines.push(SchedulerDeadlineRecord {
                unit: read_u32(record, 0)?,
                reload: decode_bool(record[4])?,
                monotonic_ns: read_u64(record, 8)?,
            });
            offset += SCHEDULER_DEADLINE_LEN;
        }
        for _ in 0..sample_count {
            let record = &bytes[offset..offset + SCHEDULER_SAMPLE_LEN];
            if record[5..8] != [0; 3] {
                return Err(invalid("reserved scheduler sample fields are nonzero"));
            }
            samples.push(BootSampleRecord {
                unit: read_u32(record, 0)?,
                selected: decode_bool(record[4])?,
                duration_us: read_u64(record, 8)?,
            });
            offset += SCHEDULER_SAMPLE_LEN;
        }
        let priorities = if flags & 2 != 0 {
            let mut ranks = try_vec_with_capacity(unit_count as usize)?;
            for _ in 0..unit_count {
                ranks.push(read_u64(bytes, offset)?);
                offset += 8;
            }
            Some(ranks)
        } else {
            None
        };
        let pressure = if version >= SCHEDULER_VERSION {
            let pressure_flags = bytes[SCHEDULER_V1_HEADER_LEN];
            if pressure_flags & !0x7f != 0 || bytes[121..124] != [0; 3] {
                return Err(invalid("unknown adaptive pressure snapshot flags"));
            }
            let current = read_u32(bytes, 124)?;
            let timestamp = read_u64(bytes, 128)?;
            let cpu = read_u64(bytes, 136)?;
            let memory_some = read_u64(bytes, 144)?;
            let memory_full = read_u64(bytes, 152)?;
            if pressure_flags & 1 == 0 {
                if pressure_flags != 0
                    || current != 0
                    || timestamp != 0
                    || cpu != 0
                    || memory_some != 0
                    || memory_full != 0
                {
                    return Err(invalid("absent pressure state contains values"));
                }
                None
            } else {
                let cpu_baseline = pressure_flags & (1 << 3) != 0;
                let memory_some_baseline = pressure_flags & (1 << 4) != 0;
                let memory_full_baseline = pressure_flags & (1 << 5) != 0;
                if (!cpu_baseline && cpu != 0)
                    || (!memory_some_baseline && memory_some != 0)
                    || (!memory_full_baseline && memory_full != 0)
                {
                    return Err(invalid("absent PSI baseline contains a value"));
                }
                Some(crate::scheduler::pressure::Snapshot {
                    cpu_open: pressure_flags & (1 << 1) != 0,
                    memory_open: pressure_flags & (1 << 2) != 0,
                    previous_cpu: cpu_baseline.then_some(cpu),
                    previous_memory_some: memory_some_baseline.then_some(memory_some),
                    previous_memory_full: memory_full_baseline.then_some(memory_full),
                    sampled_monotonic_ns: timestamp,
                    current,
                    initialized: pressure_flags & (1 << 6) != 0,
                })
            }
        } else {
            None
        };
        let snapshot = Self {
            graph_digest,
            target,
            unit_count,
            cpus: read_u32(bytes, 56)?,
            configured_jobs: read_u32(bytes, 60)?,
            storage_jobs: (storage_jobs != 0).then_some(storage_jobs),
            effective_jobs: read_u32(bytes, 68)?,
            minimum_jobs: read_u32(bytes, 72)?,
            starting: read_u32(bytes, 76)?,
            starting_storage: read_u32(bytes, 80)?,
            concurrency: bytes[84],
            job_policy: bytes[85],
            reap_more: flags & 1 != 0,
            next_source_token: read_u64(bytes, 88)?,
            armed_monotonic_ns: read_u64(bytes, 96)?,
            priority_trained,
            priorities,
            pressure,
            ready,
            deadlines,
            samples,
        };
        snapshot.validate()?;
        Ok(snapshot)
    }

    pub fn validate_manifest(&self, manifest: &DescriptorManifest) -> io::Result<()> {
        self.validate()?;
        manifest.validate()?;
        if self.graph_digest != manifest.graph_digest
            || self.target != manifest.target
            || self.unit_count != manifest.unit_count
        {
            return Err(invalid(
                "scheduler snapshot and descriptor manifest identify different manager state",
            ));
        }
        let cpu_readers = manifest
            .entries
            .iter()
            .filter(|entry| entry.role == DescriptorRole::PressureCpu)
            .count();
        let memory_readers = manifest
            .entries
            .iter()
            .filter(|entry| entry.role == DescriptorRole::PressureMemory)
            .count();
        let legacy_readers = manifest
            .entries
            .iter()
            .filter(|entry| entry.role == DescriptorRole::PressureReader)
            .count();
        if let Some(pressure) = self.pressure {
            if legacy_readers != 0
                || cpu_readers != usize::from(pressure.cpu_open)
                || memory_readers != usize::from(pressure.memory_open)
            {
                return Err(invalid(
                    "adaptive pressure readers do not match the descriptor manifest",
                ));
            }
        } else if cpu_readers != 0 || memory_readers != 0 {
            return Err(invalid(
                "static scheduler has adaptive pressure descriptors",
            ));
        }
        Ok(())
    }

    pub fn validate_lifecycle(&self, lifecycle: &LifecycleSnapshot) -> io::Result<()> {
        self.validate()?;
        lifecycle.validate()?;
        if self.graph_digest != lifecycle.graph_digest
            || self.target != lifecycle.target
            || self.unit_count != lifecycle.unit_count
            || self.next_source_token != lifecycle.next_source_token
        {
            return Err(invalid(
                "scheduler and unit lifecycle snapshots identify different manager state",
            ));
        }
        if self
            .pressure
            .is_some_and(|pressure| pressure.sampled_monotonic_ns > lifecycle.capture_monotonic_ns)
        {
            return Err(invalid(
                "pressure sample timestamp is from after the handoff",
            ));
        }
        Ok(())
    }

    fn validate(&self) -> io::Result<()> {
        let count = self.unit_count as usize;
        if self.unit_count == 0
            || count > MAX_LIFECYCLE_UNITS
            || self.target >= self.unit_count
            || !(1..=65_536).contains(&self.cpus)
            || !(1..=64).contains(&self.configured_jobs)
            || self
                .storage_jobs
                .is_some_and(|jobs| jobs == 0 || jobs > self.configured_jobs)
            || !(1..=self.configured_jobs).contains(&self.effective_jobs)
            || !(1..=self.effective_jobs).contains(&self.minimum_jobs)
            || self.starting > self.effective_jobs
            || self.starting_storage > self.storage_jobs.unwrap_or(self.effective_jobs)
            || self.concurrency > 1
            || self.job_policy > 3
            || self.next_source_token == 0
            || self.ready.len() > count
            || self.deadlines.len() > count * 2
            || (!self.samples.is_empty() && self.samples.len() != count)
        {
            return Err(invalid("scheduler manager state is out of bounds"));
        }
        if self.pressure.is_some_and(|pressure| {
            !pressure.validate(self.configured_jobs)
                || (pressure.initialized && pressure.current != self.effective_jobs)
        }) {
            return Err(invalid("adaptive pressure state is out of bounds"));
        }
        match &self.priorities {
            Some(ranks)
                if ranks.len() == count
                    && (1..=self.unit_count).contains(&self.priority_trained) => {}
            None if self.priority_trained == 0 => {}
            _ => return Err(invalid("scheduler priority profile is inconsistent")),
        }

        let mut queued = try_hash_set_with_capacity(self.ready.len())?;
        for (index, record) in self.ready.iter().enumerate() {
            if record.unit >= self.unit_count || !queued.insert(record.unit) {
                return Err(invalid(
                    "scheduler queue contains an invalid or duplicate unit",
                ));
            }
            if index > 0 && scheduler_queue_cmp(&self.ready[index - 1], record).is_gt() {
                return Err(invalid("scheduler queue is not canonically ordered"));
            }
        }
        let mut seen_deadlines = try_hash_set_with_capacity(self.deadlines.len())?;
        for (index, record) in self.deadlines.iter().enumerate() {
            if record.unit >= self.unit_count
                || !seen_deadlines.insert((record.reload, record.unit))
            {
                return Err(invalid("scheduler deadline is invalid or duplicated"));
            }
            if index > 0 && scheduler_deadline_cmp(&self.deadlines[index - 1], record).is_ge() {
                return Err(invalid("scheduler deadlines are not canonically ordered"));
            }
        }
        for (index, record) in self.samples.iter().enumerate() {
            if record.unit as usize != index
                || record.duration_us > crate::scheduler::MAX_START_US
                || (!record.selected && record.duration_us != 0)
            {
                return Err(invalid("scheduler boot sample is invalid"));
            }
        }
        if SCHEDULER_HEADER_LEN
            + self.ready.len() * SCHEDULER_QUEUE_LEN
            + self.deadlines.len() * SCHEDULER_DEADLINE_LEN
            + self.samples.len() * SCHEDULER_SAMPLE_LEN
            + self.priorities.as_ref().map_or(0, |ranks| ranks.len() * 8)
            > MAX_SCHEDULER_BYTES
        {
            return Err(invalid("scheduler snapshot exceeds maximum length"));
        }
        Ok(())
    }
}

fn scheduler_queue_cmp(a: &SchedulerQueueRecord, b: &SchedulerQueueRecord) -> std::cmp::Ordering {
    a.storage
        .cmp(&b.storage)
        .then_with(|| b.priority.cmp(&a.priority))
        .then_with(|| a.unit.cmp(&b.unit))
}

fn scheduler_deadline_cmp(
    a: &SchedulerDeadlineRecord,
    b: &SchedulerDeadlineRecord,
) -> std::cmp::Ordering {
    a.reload.cmp(&b.reload).then_with(|| a.unit.cmp(&b.unit))
}

fn decode_bool(value: u8) -> io::Result<bool> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(invalid("invalid scheduler boolean")),
    }
}

impl DescriptorManifest {
    /// Encode this manifest into a sealed memfd suitable for an explicit
    /// descriptor handoff after the complete manager snapshot is validated.
    pub fn to_sealed_memfd(&self) -> io::Result<OwnedFd> {
        sealed_memfd(&self.encode()?)
    }

    /// Decode a manifest from an immutable memfd, rejecting it before any
    /// descriptor transfer if the kernel seals or wire validation fail.
    pub fn from_sealed_memfd(fd: BorrowedFd<'_>) -> io::Result<Self> {
        Self::decode(&read_sealed_memfd(fd)?)
    }

    pub fn encode(&self) -> io::Result<Vec<u8>> {
        self.validate()?;
        let total = HEADER_LEN
            .checked_add(
                ENTRY_LEN
                    .checked_mul(self.entries.len())
                    .ok_or_else(|| invalid("descriptor count overflow"))?,
            )
            .ok_or_else(|| invalid("manifest length overflow"))?;
        let mut out = try_vec_with_capacity(total)?;
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&self.graph_digest);
        out.extend_from_slice(&self.target.to_le_bytes());
        out.extend_from_slice(&self.unit_count.to_le_bytes());
        out.extend_from_slice(&(self.entries.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        for entry in &self.entries {
            let flags = u16::from(entry.unit.is_some()) | (u16::from(entry.source.is_some()) << 1);
            out.extend_from_slice(&entry.fd.to_le_bytes());
            out.push(entry.role as u8);
            out.push(entry.process as u8);
            out.extend_from_slice(&flags.to_le_bytes());
            out.extend_from_slice(&entry.unit.unwrap_or(u32::MAX).to_le_bytes());
            out.extend_from_slice(&entry.source.unwrap_or(0).to_le_bytes());
        }
        debug_assert_eq!(out.len(), total);
        Ok(out)
    }

    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        if bytes.len() < HEADER_LEN || bytes.len() > MAX_MANIFEST_BYTES {
            return Err(invalid("manifest length is out of bounds"));
        }
        if &bytes[..8] != MAGIC {
            return Err(invalid("invalid manifest magic"));
        }
        let version = read_u16(bytes, 8)?;
        if !matches!(version, VERSION_V2 | VERSION) {
            return Err(invalid("unsupported manifest version"));
        }
        if read_u16(bytes, 10)? != 0 || read_u32(bytes, 60)? != 0 {
            return Err(invalid("reserved manifest fields are nonzero"));
        }
        let declared_len = read_u32(bytes, 12)? as usize;
        if declared_len != bytes.len() {
            return Err(invalid("manifest length does not match header"));
        }
        let target = read_u32(bytes, 48)?;
        let unit_count = read_u32(bytes, 52)?;
        let count = read_u32(bytes, 56)? as usize;
        if count > MAX_ENTRIES {
            return Err(invalid("descriptor count is out of bounds"));
        }
        let expected_len = HEADER_LEN
            .checked_add(
                ENTRY_LEN
                    .checked_mul(count)
                    .ok_or_else(|| invalid("descriptor count overflow"))?,
            )
            .ok_or_else(|| invalid("manifest length overflow"))?;
        if expected_len != bytes.len() {
            return Err(invalid("descriptor count does not match manifest length"));
        }
        let mut graph_digest = [0; 32];
        graph_digest.copy_from_slice(&bytes[16..48]);
        let mut entries = try_vec_with_capacity(count)?;
        let mut offset = HEADER_LEN;
        for _ in 0..count {
            let fd = read_u32(bytes, offset)?;
            if version == VERSION_V2 && bytes[offset + 4] > DescriptorRole::TimerWatch as u8 {
                return Err(invalid("manifest v2 contains an unknown descriptor role"));
            }
            let role = DescriptorRole::try_from(bytes[offset + 4])?;
            let process = ProcessRole::try_from(bytes[offset + 5])?;
            let flags = read_u16(bytes, offset + 6)?;
            if flags & !3 != 0 {
                return Err(invalid("unknown descriptor entry flags"));
            }
            let unit_raw = read_u32(bytes, offset + 8)?;
            let source_raw = read_u64(bytes, offset + 12)?;
            if (flags & 1 == 0 && unit_raw != u32::MAX)
                || (flags & 1 != 0 && unit_raw == u32::MAX)
                || (flags & 2 == 0 && source_raw != 0)
                || (flags & 2 != 0 && source_raw == 0)
            {
                return Err(invalid("descriptor entry option fields are inconsistent"));
            }
            entries.push(DescriptorEntry {
                fd,
                role,
                process,
                unit: (flags & 1 != 0).then_some(unit_raw),
                source: (flags & 2 != 0).then_some(source_raw),
            });
            offset += ENTRY_LEN;
        }
        let manifest = Self {
            graph_digest,
            target,
            unit_count,
            entries,
        };
        manifest.validate()?;
        Ok(manifest)
    }

    fn validate(&self) -> io::Result<()> {
        if self.unit_count == 0 || self.target >= self.unit_count {
            return Err(invalid("target or unit count is out of bounds"));
        }
        if self.entries.len() > MAX_ENTRIES {
            return Err(invalid("descriptor count is out of bounds"));
        }
        let mut fds = try_hash_set_with_capacity(self.entries.len())?;
        let mut core_roles = [false; 5];
        let mut pressure_readers = 0;
        let mut pressure_cpu = false;
        let mut pressure_memory = false;
        let source_count = self
            .entries
            .iter()
            .filter(|entry| entry.source.is_some())
            .count();
        let activation_count = self
            .entries
            .iter()
            .filter(|entry| {
                matches!(
                    entry.role,
                    DescriptorRole::ActivationWatch
                        | DescriptorRole::ActivationControl
                        | DescriptorRole::PathSubjectParent
                        | DescriptorRole::PathSubjectDirectory
                )
            })
            .count();
        let mut source_roles = try_hash_map_with_capacity::<u64, u64>(source_count)?;
        let mut activation_units = try_hash_map_with_capacity::<u64, u32>(activation_count)?;
        for entry in &self.entries {
            if entry.fd < 3 {
                return Err(invalid("descriptor number is not transferable"));
            }
            if !fds.insert(entry.fd) {
                return Err(invalid("duplicate descriptor number"));
            }
            if entry.unit.is_some_and(|unit| unit >= self.unit_count) {
                return Err(invalid("descriptor unit index is out of bounds"));
            }
            if entry.source == Some(0) {
                return Err(invalid("source token zero is reserved"));
            }
            if entry.source.is_some() != entry.role.has_source_owner() {
                return Err(invalid(
                    "descriptor source ownership does not match its role",
                ));
            }
            if let Some(token) = entry.source {
                const ACT_WATCH: u64 = 1;
                const ACT_CONTROL: u64 = 2;
                const PATH_PARENT: u64 = 4;
                const PATH_DIRECTORY: u64 = 8;
                let role_bit = match entry.role {
                    DescriptorRole::ActivationWatch => ACT_WATCH,
                    DescriptorRole::ActivationControl => ACT_CONTROL,
                    DescriptorRole::PathSubjectParent => PATH_PARENT,
                    DescriptorRole::PathSubjectDirectory => PATH_DIRECTORY,
                    role => 1u64 << (role as u32 + 4),
                };
                let roles = source_roles.entry(token).or_default();
                let activation_related = matches!(
                    entry.role,
                    DescriptorRole::ActivationWatch
                        | DescriptorRole::ActivationControl
                        | DescriptorRole::PathSubjectParent
                        | DescriptorRole::PathSubjectDirectory
                );
                if activation_related {
                    let unit = entry
                        .unit
                        .ok_or_else(|| invalid("activation descriptor has no unit owner"))?;
                    if activation_units
                        .insert(token, unit)
                        .is_some_and(|previous| previous != unit)
                    {
                        return Err(invalid(
                            "activation descriptors disagree about their unit owner",
                        ));
                    }
                }
                let allowed_activation = ACT_WATCH | ACT_CONTROL | PATH_PARENT | PATH_DIRECTORY;
                let invalid_activation_pair = match entry.role {
                    DescriptorRole::ActivationWatch => *roles & ACT_WATCH != 0,
                    DescriptorRole::ActivationControl => {
                        *roles & ACT_WATCH == 0 || *roles & ACT_CONTROL != 0
                    }
                    DescriptorRole::PathSubjectParent | DescriptorRole::PathSubjectDirectory => {
                        *roles & !allowed_activation != 0
                    }
                    _ => *roles != 0,
                };
                if (activation_related && *roles & !allowed_activation != 0)
                    || invalid_activation_pair
                {
                    return Err(invalid(
                        "source token is assigned to multiple runtime objects",
                    ));
                }
                *roles |= role_bit;
            }
            if entry.unit.is_some() != entry.role.has_unit_owner() {
                return Err(invalid("descriptor unit ownership does not match its role"));
            }
            if (entry.process != ProcessRole::None) != entry.role.is_process_descriptor() {
                return Err(invalid(
                    "descriptor process ownership does not match its role",
                ));
            }
            let core_index = match entry.role {
                DescriptorRole::Epoll => Some(0),
                DescriptorRole::Signal => Some(1),
                DescriptorRole::ManagerTimer => Some(2),
                DescriptorRole::ControlListener => Some(3),
                DescriptorRole::ControlLock => Some(4),
                DescriptorRole::PressureReader => {
                    pressure_readers += 1;
                    if pressure_readers > 2 {
                        return Err(invalid("too many pressure-reader descriptors"));
                    }
                    None
                }
                DescriptorRole::PressureCpu => {
                    pressure_readers += 1;
                    if std::mem::replace(&mut pressure_cpu, true) || pressure_readers > 2 {
                        return Err(invalid("duplicate or excess CPU pressure descriptor"));
                    }
                    None
                }
                DescriptorRole::PressureMemory => {
                    pressure_readers += 1;
                    if std::mem::replace(&mut pressure_memory, true) || pressure_readers > 2 {
                        return Err(invalid("duplicate or excess memory pressure descriptor"));
                    }
                    None
                }
                _ => None,
            };
            if let Some(index) = core_index
                && std::mem::replace(&mut core_roles[index], true)
            {
                return Err(invalid("duplicate manager core descriptor role"));
            }
        }
        if pressure_readers > 0
            && self.entries.iter().any(|entry| {
                entry.role == DescriptorRole::PressureReader && (pressure_cpu || pressure_memory)
            })
        {
            return Err(invalid("legacy and typed pressure descriptors are mixed"));
        }
        if source_roles.values().any(|roles| {
            let path = (1 << 2) | (1 << 3);
            roles & path != 0 && roles & 1 == 0
        }) {
            return Err(invalid("path subject descriptor has no activation watch"));
        }
        if core_roles.into_iter().any(|present| !present) {
            return Err(invalid("manifest is missing a manager core descriptor"));
        }
        if source_roles
            .values()
            .any(|roles| roles & 2 != 0 && roles & 1 == 0)
        {
            return Err(invalid(
                "activation control descriptor has no matching watch descriptor",
            ));
        }
        Ok(())
    }
}

fn try_vec_with_capacity<T>(capacity: usize) -> io::Result<Vec<T>> {
    let mut values = Vec::new();
    values
        .try_reserve_exact(capacity)
        .map_err(io::Error::other)?;
    Ok(values)
}

fn try_copy_slice<T: Copy>(source: &[T]) -> io::Result<Vec<T>> {
    let mut values = try_vec_with_capacity(source.len())?;
    values.extend_from_slice(source);
    Ok(values)
}

fn try_clone_str(source: &str) -> io::Result<String> {
    let mut value = String::new();
    value
        .try_reserve_exact(source.len())
        .map_err(io::Error::other)?;
    value.push_str(source);
    Ok(value)
}

fn try_hash_set_with_capacity<T: Eq + Hash>(capacity: usize) -> io::Result<HashSet<T>> {
    let mut values = HashSet::new();
    values.try_reserve(capacity).map_err(io::Error::other)?;
    Ok(values)
}

fn try_hash_map_with_capacity<K: Eq + Hash, V>(capacity: usize) -> io::Result<HashMap<K, V>> {
    let mut values = HashMap::new();
    values.try_reserve(capacity).map_err(io::Error::other)?;
    Ok(values)
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn read_u16(bytes: &[u8], offset: usize) -> io::Result<u16> {
    let field = bytes
        .get(offset..offset + 2)
        .ok_or_else(|| invalid("truncated manifest"))?;
    Ok(u16::from_le_bytes([field[0], field[1]]))
}

fn read_u32(bytes: &[u8], offset: usize) -> io::Result<u32> {
    let field = bytes
        .get(offset..offset + 4)
        .ok_or_else(|| invalid("truncated manifest"))?;
    Ok(u32::from_le_bytes([field[0], field[1], field[2], field[3]]))
}

fn read_u64(bytes: &[u8], offset: usize) -> io::Result<u64> {
    let field = bytes
        .get(offset..offset + 8)
        .ok_or_else(|| invalid("truncated manifest"))?;
    Ok(u64::from_le_bytes([
        field[0], field[1], field[2], field[3], field[4], field[5], field[6], field[7],
    ]))
}

fn read_u128(bytes: &[u8], offset: usize) -> io::Result<u128> {
    let field = bytes
        .get(offset..offset + 16)
        .ok_or_else(|| invalid("truncated log-ring timestamp"))?;
    Ok(u128::from_le_bytes(
        field.try_into().expect("slice length checked"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::fd::{AsFd, AsRawFd};

    #[test]
    fn handoff_allocation_reservations_report_capacity_errors() {
        assert!(try_vec_with_capacity::<u8>(usize::MAX).is_err());
        assert!(try_hash_set_with_capacity::<u8>(usize::MAX).is_err());
        assert!(try_hash_map_with_capacity::<u8, u8>(usize::MAX).is_err());
    }

    #[test]
    fn rollback_bundle_restores_replaced_descriptor_numbers() {
        let mut pipe = [-1; 2];
        // SAFETY: pipe writes two owned descriptor numbers into this array.
        assert_eq!(
            unsafe { libc::pipe2(pipe.as_mut_ptr(), libc::O_CLOEXEC) },
            0
        );
        // SAFETY: pipe2 returned two new descriptors owned by this test.
        let read_end = unsafe { OwnedFd::from_raw_fd(pipe[0]) };
        // SAFETY: pipe2 returned two new descriptors owned by this test.
        let write_end = unsafe { OwnedFd::from_raw_fd(pipe[1]) };
        let original = read_end.as_raw_fd();
        let bundle = create_rollback_bundle(&[original]).unwrap();
        // SAFETY: forget the original owners before adopting the entire bundle.
        let manifest = bundle.manifest.as_raw_fd();
        std::mem::forget(bundle.manifest);
        for backup in bundle.descriptors {
            std::mem::forget(backup);
        }
        // SAFETY: the prior owners were forgotten above and all manifest and
        // backup slots remain open, so this call can take exclusive ownership.
        let info = unsafe { read_rollback_info(manifest) }.unwrap();

        // Reserve the slot throughout this parallel test so another test
        // cannot acquire it between close and restoration.
        let mut restored = read_end;
        rustix::io::dup2(&write_end, &mut restored).unwrap();
        // SAFETY: the only destination is our continuously reserved pipe slot.
        unsafe { restore_rollback_descriptors(&info) }.unwrap();
        assert!(!fcntl_getfd(&restored).unwrap().contains(FdFlags::CLOEXEC));
        let value = [0x53u8];
        // SAFETY: write_end is a live pipe descriptor and value is readable.
        assert_eq!(
            unsafe { libc::write(write_end.as_raw_fd(), value.as_ptr().cast(), value.len(),) },
            1
        );
        let mut received = [0u8; 1];
        // SAFETY: restored is the pipe's read descriptor and received is
        // writable for the requested single byte.
        assert_eq!(
            unsafe {
                libc::read(
                    restored.as_raw_fd(),
                    received.as_mut_ptr().cast(),
                    received.len(),
                )
            },
            1
        );
        assert_eq!(received, value);
    }

    #[test]
    fn rollback_manifest_rejects_unsealed_and_malformed_payloads() {
        let mut pipe = [-1; 2];
        // SAFETY: pipe writes two owned descriptor numbers into this array.
        assert_eq!(
            unsafe { libc::pipe2(pipe.as_mut_ptr(), libc::O_CLOEXEC) },
            0
        );
        // SAFETY: pipe2 returned two new descriptors owned by this test.
        let read_end = unsafe { OwnedFd::from_raw_fd(pipe[0]) };
        // SAFETY: pipe2 returned two new descriptors owned by this test.
        let _write_end = unsafe { OwnedFd::from_raw_fd(pipe[1]) };
        let mut malformed = Vec::new();
        malformed.extend_from_slice(ROLLBACK_MAGIC);
        malformed.extend_from_slice(&ROLLBACK_VERSION.to_le_bytes());
        malformed.extend_from_slice(&0u16.to_le_bytes());
        malformed.extend_from_slice(&1u32.to_le_bytes());
        malformed.extend_from_slice(&(read_end.as_raw_fd() as u32).to_le_bytes());
        malformed.extend_from_slice(&(read_end.as_raw_fd() as u32).to_le_bytes());
        malformed.extend_from_slice(&(read_end.as_raw_fd() as u32).to_le_bytes());
        let manifest = sealed_memfd(&malformed).unwrap();
        // SAFETY: duplicate entries fail validation before ownership transfers.
        assert!(unsafe { read_rollback_info(manifest.as_raw_fd()) }.is_err());
    }

    fn sample() -> DescriptorManifest {
        DescriptorManifest {
            graph_digest: [0x5a; 32],
            target: 1,
            unit_count: 3,
            entries: vec![
                DescriptorEntry {
                    fd: 3,
                    role: DescriptorRole::Epoll,
                    process: ProcessRole::None,
                    unit: None,
                    source: None,
                },
                DescriptorEntry {
                    fd: 4,
                    role: DescriptorRole::Signal,
                    process: ProcessRole::None,
                    unit: None,
                    source: None,
                },
                DescriptorEntry {
                    fd: 5,
                    role: DescriptorRole::ManagerTimer,
                    process: ProcessRole::None,
                    unit: None,
                    source: None,
                },
                DescriptorEntry {
                    fd: 6,
                    role: DescriptorRole::ControlListener,
                    process: ProcessRole::None,
                    unit: None,
                    source: None,
                },
                DescriptorEntry {
                    fd: 7,
                    role: DescriptorRole::ControlLock,
                    process: ProcessRole::None,
                    unit: None,
                    source: None,
                },
                DescriptorEntry {
                    fd: 17,
                    role: DescriptorRole::Pidfd,
                    process: ProcessRole::Main,
                    unit: Some(2),
                    source: None,
                },
                DescriptorEntry {
                    fd: 18,
                    role: DescriptorRole::ActivationWatch,
                    process: ProcessRole::None,
                    unit: Some(1),
                    source: Some(9),
                },
                DescriptorEntry {
                    fd: 19,
                    role: DescriptorRole::ActivationControl,
                    process: ProcessRole::None,
                    unit: Some(1),
                    source: Some(9),
                },
            ],
        }
    }

    #[test]
    fn sealed_memfd_round_trips_payload_and_is_immutable() {
        let expected = sample().encode().unwrap();
        let fd = sealed_memfd(&expected).unwrap();
        assert_eq!(read_sealed_memfd(fd.as_fd()).unwrap(), expected);
        // SAFETY: `fd` owns a live memfd and F_GET_SEALS takes no pointer.
        let seals = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GET_SEALS) };
        assert_ne!(seals & libc::F_SEAL_WRITE, 0);
        // SAFETY: `fd` remains live and the pointer references one readable
        // byte; the sealed memfd is expected to reject the write.
        let write = unsafe { libc::write(fd.as_raw_fd(), b"x".as_ptr().cast(), 1) };
        assert_eq!(write, -1);
    }

    #[test]
    fn fd_inheritance_guard_clears_only_listed_cloexec_flags_and_restores_them() {
        let (read, write) = rustix::pipe::pipe_with(rustix::pipe::PipeFlags::CLOEXEC).unwrap();
        let read_fd = read.as_fd();
        let write_fd = write.as_fd();
        let listed = [read_fd];

        let guard = FdInheritanceGuard::prepare(&listed).unwrap();
        assert!(!fcntl_getfd(read_fd).unwrap().contains(FdFlags::CLOEXEC));
        assert!(fcntl_getfd(write_fd).unwrap().contains(FdFlags::CLOEXEC));

        guard.restore().unwrap();
        assert!(fcntl_getfd(read_fd).unwrap().contains(FdFlags::CLOEXEC));
        assert!(fcntl_getfd(write_fd).unwrap().contains(FdFlags::CLOEXEC));
    }

    #[test]
    fn fd_inheritance_guard_drop_restores_flags_and_duplicates_are_rejected() {
        let (read, _write) = rustix::pipe::pipe_with(rustix::pipe::PipeFlags::CLOEXEC).unwrap();
        let fd = read.as_fd();
        {
            let _guard = FdInheritanceGuard::prepare(&[fd]).unwrap();
            assert!(!fcntl_getfd(fd).unwrap().contains(FdFlags::CLOEXEC));
        }
        assert!(fcntl_getfd(fd).unwrap().contains(FdFlags::CLOEXEC));

        let duplicate = [fd, fd];
        assert!(FdInheritanceGuard::prepare(&duplicate).is_err());
        assert!(fcntl_getfd(fd).unwrap().contains(FdFlags::CLOEXEC));
    }

    #[test]
    fn fd_inheritance_guard_rolls_back_when_a_later_flag_update_fails() {
        let (read, write) = rustix::pipe::pipe_with(rustix::pipe::PipeFlags::CLOEXEC).unwrap();
        let descriptors = [read.as_fd(), write.as_fd()];
        let mut updates = 0;
        let result = FdInheritanceGuard::prepare_with(&descriptors, |fd, flags| {
            updates += 1;
            if updates == 2 {
                Err(rustix::io::Errno::IO)
            } else {
                fcntl_setfd(fd, flags)
            }
        });

        assert!(result.is_err());
        assert!(
            fcntl_getfd(read.as_fd())
                .unwrap()
                .contains(FdFlags::CLOEXEC)
        );
        assert!(
            fcntl_getfd(write.as_fd())
                .unwrap()
                .contains(FdFlags::CLOEXEC)
        );
    }

    #[test]
    fn descriptor_manifest_round_trips_through_sealed_memfd() {
        let expected = sample();
        let fd = expected.to_sealed_memfd().unwrap();
        assert_eq!(
            DescriptorManifest::from_sealed_memfd(fd.as_fd()).unwrap(),
            expected
        );
    }

    #[test]
    fn sealed_memfd_rejects_unsealed_and_out_of_bounds_payloads() {
        assert!(sealed_memfd(&[]).is_err());
        assert!(sealed_memfd(&vec![0; MAX_HANDOFF_BYTES + 1]).is_err());

        // SAFETY: name is static and flags request a new sealable memfd; the
        // resulting descriptor is wrapped exactly once below.
        let raw = unsafe {
            libc::memfd_create(
                c"rynit-unsealed-test".as_ptr(),
                libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING,
            )
        };
        assert!(raw >= 0);
        // SAFETY: successful memfd_create returned an owned descriptor.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        let mut file = std::fs::File::from(fd);
        file.write_all(b"snapshot").unwrap();
        assert!(read_sealed_memfd(file.as_fd()).is_err());
    }

    #[test]
    fn manifest_round_trips_and_is_canonical() {
        let encoded = sample().encode().unwrap();
        let decoded = DescriptorManifest::decode(&encoded).unwrap();
        assert_eq!(decoded, sample());
        assert_eq!(decoded.encode().unwrap(), encoded);
    }

    #[test]
    fn v2_manifests_keep_legacy_pressure_role_without_accepting_v3_roles() {
        let mut legacy = sample();
        legacy.entries.push(DescriptorEntry {
            fd: 20,
            role: DescriptorRole::PressureReader,
            process: ProcessRole::None,
            unit: None,
            source: None,
        });
        let mut encoded = legacy.encode().unwrap();
        encoded[8..10].copy_from_slice(&VERSION_V2.to_le_bytes());
        assert_eq!(DescriptorManifest::decode(&encoded).unwrap(), legacy);

        let mut current = sample();
        current.entries.push(DescriptorEntry {
            fd: 20,
            role: DescriptorRole::PressureCpu,
            process: ProcessRole::None,
            unit: None,
            source: None,
        });
        let mut encoded = current.encode().unwrap();
        encoded[8..10].copy_from_slice(&VERSION_V2.to_le_bytes());
        assert!(DescriptorManifest::decode(&encoded).is_err());
    }

    #[test]
    fn every_truncated_prefix_is_rejected() {
        let encoded = sample().encode().unwrap();
        for end in 0..encoded.len() {
            assert!(
                DescriptorManifest::decode(&encoded[..end]).is_err(),
                "prefix {end}"
            );
        }
    }

    #[test]
    fn rejects_header_entry_and_ownership_corruption() {
        let encoded = sample().encode().unwrap();
        let mut bad = encoded.clone();
        bad[8..10].copy_from_slice(&u16::MAX.to_le_bytes());
        assert!(DescriptorManifest::decode(&bad).is_err());
        let mut bad = encoded.clone();
        bad[14] ^= 1;
        assert!(DescriptorManifest::decode(&bad).is_err());
        let mut bad = encoded.clone();
        bad[HEADER_LEN + 4] = 255;
        assert!(DescriptorManifest::decode(&bad).is_err());
        let mut bad = encoded.clone();
        bad[HEADER_LEN + 5 * ENTRY_LEN] = 3;
        bad[HEADER_LEN + 5 * ENTRY_LEN + 1] = ProcessRole::None as u8;
        bad[HEADER_LEN + 5 * ENTRY_LEN + 6..HEADER_LEN + 5 * ENTRY_LEN + 8]
            .copy_from_slice(&0u16.to_le_bytes());
        assert!(DescriptorManifest::decode(&bad).is_err());
    }

    #[test]
    fn rejects_duplicate_fds_and_out_of_range_owners() {
        let mut value = sample();
        value.entries[1].fd = value.entries[0].fd;
        assert!(value.encode().is_err());
        let mut value = sample();
        value.entries[5].unit = Some(value.unit_count);
        assert!(value.encode().is_err());
        let mut value = sample();
        value.target = value.unit_count;
        assert!(value.encode().is_err());
    }

    #[test]
    fn rejects_role_owner_mismatches() {
        let mut value = sample();
        value.entries[0].source = Some(4);
        assert!(value.encode().is_err());
        let mut value = sample();
        value.entries[6].unit = None;
        assert!(value.encode().is_err());
        let mut value = sample();
        value.entries[5].process = ProcessRole::None;
        assert!(value.encode().is_err());
        let mut value = sample();
        value.entries[5].role = DescriptorRole::ControlListener;
        assert!(value.encode().is_err());
    }

    #[test]
    fn requires_all_core_descriptors_exactly_once() {
        let mut value = sample();
        value
            .entries
            .retain(|entry| entry.role != DescriptorRole::ControlLock);
        assert!(value.encode().is_err());
        let mut value = sample();
        value.entries.push(DescriptorEntry {
            fd: 20,
            role: DescriptorRole::ControlLock,
            process: ProcessRole::None,
            unit: None,
            source: None,
        });
        assert!(value.encode().is_err());
    }

    #[test]
    fn source_tokens_cannot_cross_runtime_objects_or_orphan_activation_control() {
        let mut value = sample();
        value.entries.push(DescriptorEntry {
            fd: 20,
            role: DescriptorRole::NotifySocket,
            process: ProcessRole::None,
            unit: Some(1),
            source: Some(9),
        });
        assert!(value.encode().is_err());

        let mut value = sample();
        value
            .entries
            .retain(|entry| entry.role != DescriptorRole::ActivationWatch);
        assert!(value.encode().is_err());
    }

    #[test]
    fn bounds_manifest_and_rejects_unrepresentable_names() {
        assert!(DescriptorManifest::decode(&vec![0; MAX_MANIFEST_BYTES + 1]).is_err());
        assert!(DescriptorRole::from_name("future-role").is_err());
        assert!(ProcessRole::from_name(Some("future-process")).is_err());
    }

    #[test]
    fn runtime_role_names_map_to_stable_wire_ids() {
        for name in [
            "epoll",
            "signal",
            "manager-timer",
            "control-listener",
            "control-lock",
            "pressure-reader",
            "pressure-cpu",
            "pressure-memory",
            "start-pre-cgroup",
            "start-pre-cleanup-cgroup",
            "service-cleanup-cgroup",
            "log-reader",
            "exec-status",
            "notify-socket",
            "control-client",
            "log-waiter",
            "cgroup-event-source",
            "activation-watch",
            "activation-control",
            "pidfd",
            "process-cgroup",
            "fork-pidfile-runtime",
            "mount-reply",
            "crypt-reply",
            "automount-reply",
            "automount-events",
            "accepted-connection",
        ] {
            let role = DescriptorRole::from_name(name).unwrap();
            assert_eq!(DescriptorRole::try_from(role as u8).unwrap(), role);
        }
        for (name, role) in [
            (None, ProcessRole::None),
            (Some("main"), ProcessRole::Main),
            (Some("start-pre"), ProcessRole::StartPre),
            (Some("start-post"), ProcessRole::StartPost),
            (Some("stop-post"), ProcessRole::StopPost),
            (Some("reload"), ProcessRole::Reload),
        ] {
            assert_eq!(ProcessRole::from_name(name).unwrap(), role);
            assert_eq!(ProcessRole::try_from(role as u8).unwrap(), role);
        }
    }

    #[test]
    fn every_runtime_descriptor_role_has_a_valid_owner_shape() {
        let mut manifest = sample();
        manifest.entries.truncate(5);
        for (index, (role, process, unit, has_source)) in [
            (DescriptorRole::PressureCpu, ProcessRole::None, None, false),
            (
                DescriptorRole::PressureMemory,
                ProcessRole::None,
                None,
                false,
            ),
            (
                DescriptorRole::StartPreCgroup,
                ProcessRole::None,
                Some(0),
                false,
            ),
            (
                DescriptorRole::StartPreCleanupCgroup,
                ProcessRole::None,
                Some(0),
                false,
            ),
            (
                DescriptorRole::ServiceCleanupCgroup,
                ProcessRole::None,
                Some(0),
                false,
            ),
            (DescriptorRole::LogReader, ProcessRole::None, Some(0), true),
            (DescriptorRole::ExecStatus, ProcessRole::None, Some(0), true),
            (
                DescriptorRole::NotifySocket,
                ProcessRole::None,
                Some(0),
                true,
            ),
            (DescriptorRole::ControlClient, ProcessRole::None, None, true),
            (DescriptorRole::LogWaiter, ProcessRole::None, None, true),
            (
                DescriptorRole::CgroupEventSource,
                ProcessRole::None,
                Some(0),
                true,
            ),
            (
                DescriptorRole::ActivationWatch,
                ProcessRole::None,
                Some(0),
                true,
            ),
            (
                DescriptorRole::ActivationControl,
                ProcessRole::None,
                Some(0),
                true,
            ),
            (
                DescriptorRole::PathSubjectParent,
                ProcessRole::None,
                Some(0),
                true,
            ),
            (
                DescriptorRole::PathSubjectDirectory,
                ProcessRole::None,
                Some(0),
                true,
            ),
            (DescriptorRole::TimerWatch, ProcessRole::None, Some(0), true),
            (DescriptorRole::Pidfd, ProcessRole::Main, Some(0), false),
            (
                DescriptorRole::ProcessCgroup,
                ProcessRole::Main,
                Some(0),
                false,
            ),
            (
                DescriptorRole::ForkPidfileRuntime,
                ProcessRole::Main,
                Some(0),
                false,
            ),
            (
                DescriptorRole::MountReply,
                ProcessRole::Main,
                Some(0),
                false,
            ),
            (
                DescriptorRole::CryptReply,
                ProcessRole::Main,
                Some(0),
                false,
            ),
            (
                DescriptorRole::AutomountReply,
                ProcessRole::Main,
                Some(0),
                false,
            ),
            (
                DescriptorRole::AutomountEvents,
                ProcessRole::Main,
                Some(0),
                false,
            ),
            (
                DescriptorRole::AcceptedConnection,
                ProcessRole::None,
                Some(0),
                false,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let fd = 30 + index as u32;
            let source = match role {
                DescriptorRole::ActivationWatch
                | DescriptorRole::ActivationControl
                | DescriptorRole::PathSubjectParent
                | DescriptorRole::PathSubjectDirectory => 99,
                _ => 100 + index as u64,
            };
            manifest.entries.push(DescriptorEntry {
                fd,
                role,
                process,
                unit,
                source: has_source.then_some(source),
            });
        }
        assert_eq!(
            DescriptorManifest::decode(&manifest.encode().unwrap()).unwrap(),
            manifest
        );
    }

    #[test]
    fn path_subject_descriptors_require_their_activation_watch() {
        let mut manifest = sample();
        manifest.entries.truncate(5);
        manifest.entries.push(DescriptorEntry {
            fd: 80,
            role: DescriptorRole::PathSubjectParent,
            process: ProcessRole::None,
            unit: Some(0),
            source: Some(99),
        });
        assert!(manifest.validate().is_err());

        manifest.entries.push(DescriptorEntry {
            fd: 81,
            role: DescriptorRole::ActivationWatch,
            process: ProcessRole::None,
            unit: Some(0),
            source: Some(99),
        });
        assert!(manifest.validate().is_ok());
        manifest.entries[5].unit = Some(1);
        assert!(manifest.validate().is_err());
    }

    fn path_watch_sample() -> PathWatchSnapshot {
        PathWatchSnapshot {
            graph_digest: [7; 32],
            target: 0,
            unit_count: 2,
            watches: vec![PathWatchRecord {
                source: 16,
                unit: 0,
                last_fire_monotonic_ns: 1_234_567,
                monitors: vec![
                    PathMonitorRecord {
                        observed: Some((8, 99)),
                        subject_parent_fd: Some(81),
                        subject_directory_fd: Some(82),
                        routes: vec![PathRouteRecord {
                            watch_descriptor: 4,
                            child: Some(vec![0xff, b'a']),
                            glob: Some(b"*.ready".to_vec()),
                            terminal: true,
                        }],
                    },
                    PathMonitorRecord {
                        observed: None,
                        subject_parent_fd: None,
                        subject_directory_fd: None,
                        routes: vec![PathRouteRecord {
                            watch_descriptor: 5,
                            child: None,
                            glob: None,
                            terminal: false,
                        }],
                    },
                ],
            }],
        }
    }

    #[test]
    fn path_watch_snapshot_round_trips_routes_and_rejects_malformed_data() {
        let snapshot = path_watch_sample();
        let encoded = snapshot.encode().unwrap();
        assert_eq!(PathWatchSnapshot::decode(&encoded).unwrap(), snapshot);
        for end in 0..encoded.len() {
            assert!(
                PathWatchSnapshot::decode(&encoded[..end]).is_err(),
                "prefix {end}"
            );
        }
        let mut bad_flags = encoded.clone();
        bad_flags[PATH_WATCH_HEADER_LEN + PATH_WATCH_RECORD_LEN + PATH_MONITOR_RECORD_LEN + 4] =
            0x80;
        assert!(PathWatchSnapshot::decode(&bad_flags).is_err());
        let mut bad_reserved = encoded.clone();
        bad_reserved[PATH_WATCH_HEADER_LEN + PATH_WATCH_RECORD_LEN + PATH_MONITOR_RECORD_LEN + 9] =
            1;
        assert!(PathWatchSnapshot::decode(&bad_reserved).is_err());
        let mut bad_descriptor = snapshot;
        bad_descriptor.watches[0].monitors[0].routes[0].watch_descriptor = 0;
        assert!(bad_descriptor.encode().is_err());
    }

    #[test]
    fn path_watch_snapshot_must_match_activation_source_and_unit() {
        let mut handoff = handoff_sample();
        handoff.manifest.entries.extend([
            DescriptorEntry {
                fd: 23,
                role: DescriptorRole::ActivationWatch,
                process: ProcessRole::None,
                unit: Some(0),
                source: Some(16),
            },
            DescriptorEntry {
                fd: 81,
                role: DescriptorRole::PathSubjectParent,
                process: ProcessRole::None,
                unit: Some(0),
                source: Some(16),
            },
            DescriptorEntry {
                fd: 82,
                role: DescriptorRole::PathSubjectDirectory,
                process: ProcessRole::None,
                unit: Some(0),
                source: Some(16),
            },
        ]);
        handoff.path_watches = path_watch_sample();
        handoff.path_watches.graph_digest = handoff.manifest.graph_digest;
        handoff.path_watches.target = handoff.manifest.target;
        handoff.path_watches.unit_count = handoff.manifest.unit_count;
        let validation = handoff.validate();
        assert!(validation.is_ok(), "{validation:?}");
        handoff.path_watches.watches[0].monitors[0].subject_directory_fd = Some(81);
        assert!(handoff.validate().is_err());
        handoff.path_watches.watches[0].monitors[0].subject_directory_fd = Some(82);
        handoff.path_watches.watches[0].monitors[0].subject_parent_fd = Some(82);
        assert!(handoff.validate().is_err());
        handoff.path_watches.watches[0].monitors[0].subject_parent_fd = Some(81);
        handoff.path_watches.watches[0].unit = 1;
        assert!(handoff.validate().is_err());
        handoff.path_watches.watches[0].unit = 0;
        handoff.path_watches.watches.clear();
        assert!(handoff.validate().is_err());
    }

    #[test]
    fn socket_activation_snapshot_round_trips_listener_identity_and_queue_order() {
        let snapshot = socket_activation_sample();
        let encoded = snapshot.encode().unwrap();
        assert_eq!(
            SocketActivationSnapshot::decode(&encoded).unwrap(),
            snapshot
        );
        for end in 0..encoded.len() {
            assert!(
                SocketActivationSnapshot::decode(&encoded[..end]).is_err(),
                "prefix {end}"
            );
        }
        let mut bad_flags = encoded.clone();
        bad_flags[SOCKET_ACTIVATION_HEADER_LEN + 16] = 0x80;
        assert!(SocketActivationSnapshot::decode(&bad_flags).is_err());
        let mut bad_reserved = encoded.clone();
        bad_reserved[SOCKET_ACTIVATION_HEADER_LEN + 36] = 1;
        assert!(SocketActivationSnapshot::decode(&bad_reserved).is_err());
        let mut duplicate_fd = snapshot;
        duplicate_fd.queues[0].fds[1] = duplicate_fd.queues[0].fds[0];
        assert!(duplicate_fd.encode().is_err());
    }

    #[test]
    fn automount_snapshot_round_trips_pending_kernel_request_and_rejects_bad_records() {
        let snapshot = AutomountSnapshot {
            graph_digest: [0x31; 32],
            target: 0,
            unit_count: 2,
            watches: vec![AutomountWatchRecord {
                source: 9,
                unit: 1,
                request_kind: 2,
                request_token: 37,
                last_attempt_monotonic_ns: 5_000_000,
            }],
        };
        let encoded = snapshot.encode().unwrap();
        assert_eq!(AutomountSnapshot::decode(&encoded).unwrap(), snapshot);
        for end in 0..encoded.len() {
            assert!(
                AutomountSnapshot::decode(&encoded[..end]).is_err(),
                "prefix {end}"
            );
        }
        let mut bad_reserved = encoded.clone();
        bad_reserved[AUTOMOUNT_HEADER_LEN + 28] = 1;
        assert!(AutomountSnapshot::decode(&bad_reserved).is_err());
        let mut bad_token = snapshot.clone();
        bad_token.watches[0].request_token = 0;
        assert!(bad_token.encode().is_err());
        let mut duplicate_source = snapshot;
        duplicate_source.watches.push(duplicate_source.watches[0]);
        assert!(duplicate_source.encode().is_err());

        let mut disarmed = TimerActivationSnapshot {
            graph_digest: [0x42; 32],
            target: 0,
            unit_count: 1,
            watches: vec![TimerWatchRecord {
                source: 1,
                unit: 0,
                clock: 2,
                flags: 0,
                due_ns: [u64::MAX; 3],
                interval_ns: u64::MAX,
                persistent_previous_ns: u64::MAX,
                pending_stamp_ns: u64::MAX,
            }],
        };
        let encoded = disarmed.encode().unwrap();
        assert_eq!(TimerActivationSnapshot::decode(&encoded).unwrap(), disarmed);
        disarmed.watches[0].pending_stamp_ns = 1;
        assert!(disarmed.encode().is_err());
    }

    #[test]
    fn automount_handoff_requires_matching_event_and_control_descriptors() {
        let mut handoff = handoff_sample();
        handoff.automounts.watches[0].request_kind = 1;
        handoff.automounts.watches[0].request_token = 44;
        assert!(handoff.validate().is_ok());
        let encoded = handoff.encode().unwrap();
        assert_eq!(HandoffSnapshot::decode(&encoded).unwrap(), handoff);

        handoff.automounts.watches[0].source = 15;
        assert!(handoff.validate().is_err());
        handoff.automounts.watches[0].source = 9;
        handoff.automounts.watches[0].unit = 0;
        assert!(handoff.validate().is_err());
        handoff.automounts.watches[0].unit = 1;
        handoff.automounts.watches[0].request_token = 0;
        assert!(handoff.validate().is_err());
    }

    #[test]
    fn timer_activation_snapshot_round_trips_deadlines_and_catch_up_state() {
        let snapshot = TimerActivationSnapshot {
            graph_digest: [0x42; 32],
            target: 0,
            unit_count: 2,
            watches: vec![TimerWatchRecord {
                source: 11,
                unit: 1,
                clock: 1,
                flags: 1,
                due_ns: [1_700_000_000_000_000_000, u64::MAX, u64::MAX],
                interval_ns: u64::MAX,
                persistent_previous_ns: 1_699_999_000_000_000_000,
                pending_stamp_ns: 1_699_999_500_000_000_000,
            }],
        };
        let encoded = snapshot.encode().unwrap();
        assert_eq!(TimerActivationSnapshot::decode(&encoded).unwrap(), snapshot);
        for end in 0..encoded.len() {
            assert!(
                TimerActivationSnapshot::decode(&encoded[..end]).is_err(),
                "prefix {end}"
            );
        }
        let mut bad_reserved = encoded.clone();
        bad_reserved[TIMER_ACTIVATION_HEADER_LEN + 20] = 1;
        assert!(TimerActivationSnapshot::decode(&bad_reserved).is_err());
        let mut bad_clock = snapshot.clone();
        bad_clock.watches[0].clock = 3;
        assert!(bad_clock.encode().is_err());
        let mut bad_pending = snapshot.clone();
        bad_pending.watches[0].flags = 0;
        assert!(bad_pending.encode().is_err());
        let mut duplicate_source = snapshot;
        duplicate_source.watches.push(duplicate_source.watches[0]);
        assert!(duplicate_source.encode().is_err());
    }

    #[test]
    fn timer_activation_snapshot_requires_its_timerfd_descriptor() {
        let mut handoff = handoff_sample();
        let timer_unit = &mut handoff.lifecycle.units[0];
        timer_unit.phase = 3;
        timer_unit.flags = 1;
        timer_unit.hook_indices = [0; 3];
        timer_unit.process_pids = [0; 5];
        timer_unit.deadline_monotonic_ns = u64::MAX;
        timer_unit.reload_deadline_monotonic_ns = u64::MAX;
        timer_unit.accepted_connections = 0;
        handoff.manifest.entries.push(DescriptorEntry {
            fd: 24,
            role: DescriptorRole::TimerWatch,
            process: ProcessRole::None,
            unit: Some(0),
            source: Some(16),
        });
        handoff.timers = TimerActivationSnapshot {
            graph_digest: handoff.manifest.graph_digest,
            target: handoff.manifest.target,
            unit_count: handoff.manifest.unit_count,
            watches: vec![TimerWatchRecord {
                source: 16,
                unit: 0,
                clock: 2,
                flags: 0,
                due_ns: [100, u64::MAX, u64::MAX],
                interval_ns: 50,
                persistent_previous_ns: u64::MAX,
                pending_stamp_ns: u64::MAX,
            }],
        };
        assert!(handoff.validate().is_ok());
        let encoded = handoff.encode().unwrap();
        assert_eq!(HandoffSnapshot::decode(&encoded).unwrap(), handoff);

        handoff.timers.watches.clear();
        assert!(handoff.validate().is_err());
        handoff.timers.watches.push(TimerWatchRecord {
            source: 16,
            unit: 1,
            clock: 2,
            flags: 0,
            due_ns: [100, u64::MAX, u64::MAX],
            interval_ns: 50,
            persistent_previous_ns: u64::MAX,
            pending_stamp_ns: u64::MAX,
        });
        assert!(handoff.validate().is_err());
    }

    #[test]
    fn storage_snapshot_round_trips_mount_identity_and_pending_unmounts() {
        let snapshot = StorageSnapshot {
            graph_digest: [0x44; 32],
            target: 1,
            unit_count: 3,
            mounts: vec![MountRecord {
                unit: 0,
                identity: (1u128 << 96) | 42,
            }],
            pending_unmounts: vec![0],
            workers: Vec::new(),
            unmounts_running: 0,
            automount_expirations: 0,
        };
        let encoded = snapshot.encode().unwrap();
        assert_eq!(StorageSnapshot::decode(&encoded).unwrap(), snapshot);
        let mut missing_mount = snapshot.clone();
        missing_mount.mounts.clear();
        assert!(missing_mount.encode().is_err());
        let mut zero_identity = snapshot.clone();
        zero_identity.mounts[0].identity = 0;
        assert!(zero_identity.encode().is_err());
    }

    #[test]
    fn storage_snapshot_binds_mount_worker_descriptors_and_live_processes() {
        let mut handoff = handoff_sample();
        handoff.manifest.entries.push(DescriptorEntry {
            fd: 23,
            role: DescriptorRole::MountReply,
            process: ProcessRole::Main,
            unit: Some(0),
            source: None,
        });
        handoff.storage.workers.push(MountWorkerRecord {
            unit: 0,
            process: ProcessRole::Main,
            kind: 1,
        });
        assert!(handoff.validate().is_ok());

        handoff.storage.workers[0].kind = 2;
        assert!(handoff.validate().is_err());
        handoff.storage.workers[0].kind = 1;
        handoff.lifecycle.units[0].process_pids[0] = 0;
        assert!(handoff.validate().is_err());
    }

    #[test]
    fn storage_snapshot_matches_every_mount_worker_kind_to_its_owned_state() {
        for kind in 1..=5 {
            let mut handoff = handoff_sample();
            let roles: &[DescriptorRole] = match kind {
                1 => &[DescriptorRole::MountReply],
                2 => &[DescriptorRole::CryptReply],
                3 => &[
                    DescriptorRole::AutomountReply,
                    DescriptorRole::AutomountEvents,
                ],
                4 | 5 => &[],
                _ => unreachable!(),
            };
            for (offset, role) in roles.iter().enumerate() {
                handoff.manifest.entries.push(DescriptorEntry {
                    fd: 23 + offset as u32,
                    role: *role,
                    process: ProcessRole::Main,
                    unit: Some(0),
                    source: None,
                });
            }
            if kind == 4 {
                handoff.storage.mounts.push(MountRecord {
                    unit: 0,
                    identity: 7,
                });
                handoff.storage.unmounts_running = 1;
            } else if kind == 5 {
                handoff.storage.automount_expirations = 1;
            }
            handoff.storage.workers.push(MountWorkerRecord {
                unit: 0,
                process: ProcessRole::Main,
                kind,
            });
            assert!(handoff.validate().is_ok(), "worker kind {kind}");
            assert!(
                handoff.validate_supported_reexec(20).is_err(),
                "worker kind {kind} must be refused before exec"
            );
        }
    }

    #[test]
    fn storage_snapshot_checks_worker_counters_and_rejects_unmatched_descriptors() {
        let mut handoff = handoff_sample();
        handoff.storage.mounts.push(MountRecord {
            unit: 0,
            identity: 7,
        });
        handoff.storage.workers.push(MountWorkerRecord {
            unit: 0,
            process: ProcessRole::Main,
            kind: 4,
        });
        handoff.storage.unmounts_running = 1;
        assert!(handoff.validate().is_ok());

        handoff.storage.unmounts_running = 0;
        assert!(handoff.validate().is_err());

        let mut unmatched = handoff_sample();
        unmatched.manifest.entries.push(DescriptorEntry {
            fd: 23,
            role: DescriptorRole::CryptReply,
            process: ProcessRole::Main,
            unit: Some(0),
            source: None,
        });
        assert!(unmatched.validate().is_err());
    }

    #[test]
    fn socket_activation_snapshot_matches_activation_and_ordered_connection_fds() {
        let mut handoff = socket_handoff_sample();
        let validation = handoff.validate();
        assert!(validation.is_ok(), "{validation:?}");
        let encoded = handoff.encode().unwrap();
        assert_eq!(HandoffSnapshot::decode(&encoded).unwrap(), handoff);

        handoff.socket_activations.queues[0].fds.swap(0, 1);
        assert!(handoff.validate().is_ok());
        let round_trip = HandoffSnapshot::decode(&handoff.encode().unwrap()).unwrap();
        assert_eq!(round_trip.socket_activations.queues[0].fds, [80, 81]);

        handoff.socket_activations.queues[0].fds.swap(0, 1);
        handoff.socket_activations.watches[0].source = 16;
        assert!(handoff.validate().is_err());
        handoff.socket_activations.watches[0].source = 15;
        handoff.socket_activations.queues[0].fds.pop();
        assert!(handoff.validate().is_err());
        handoff.socket_activations.queues[0].fds.push(80);
        handoff.lifecycle.units[0].accepted_connections = 1;
        assert!(handoff.validate().is_err());
    }

    fn socket_activation_sample() -> SocketActivationSnapshot {
        SocketActivationSnapshot {
            graph_digest: [7; 32],
            target: 0,
            unit_count: 2,
            watches: vec![SocketWatchRecord {
                source: 15,
                unit: 1,
                target: 0,
                armed: true,
                bound_path: Some((8, 99)),
            }],
            queues: vec![AcceptedConnectionQueueRecord {
                unit: 0,
                fds: vec![81, 80],
            }],
        }
    }

    fn socket_handoff_sample() -> HandoffSnapshot {
        let mut handoff = handoff_sample();
        handoff.manifest.entries.extend([
            DescriptorEntry {
                fd: 23,
                role: DescriptorRole::ActivationWatch,
                process: ProcessRole::None,
                unit: Some(1),
                source: Some(15),
            },
            DescriptorEntry {
                fd: 80,
                role: DescriptorRole::AcceptedConnection,
                process: ProcessRole::None,
                unit: Some(0),
                source: None,
            },
            DescriptorEntry {
                fd: 81,
                role: DescriptorRole::AcceptedConnection,
                process: ProcessRole::None,
                unit: Some(0),
                source: None,
            },
        ]);
        handoff.socket_activations = socket_activation_sample();
        handoff.socket_activations.graph_digest = handoff.manifest.graph_digest;
        handoff.socket_activations.target = handoff.manifest.target;
        handoff.socket_activations.unit_count = handoff.manifest.unit_count;
        handoff.lifecycle.units[0].accepted_connections = 2;
        handoff
    }

    #[test]
    fn accepts_maximum_manifest_and_rejects_the_next_entry() {
        let mut manifest = sample();
        manifest.entries.truncate(5);
        for index in manifest.entries.len()..MAX_ENTRIES {
            manifest.entries.push(DescriptorEntry {
                fd: 3 + index as u32,
                role: DescriptorRole::LogReader,
                process: ProcessRole::None,
                unit: Some(0),
                source: Some(index as u64 + 1),
            });
        }
        let encoded = manifest.encode().unwrap();
        assert_eq!(encoded.len(), MAX_MANIFEST_BYTES);
        assert_eq!(DescriptorManifest::decode(&encoded).unwrap(), manifest);
        manifest.entries.push(DescriptorEntry {
            fd: 3 + MAX_ENTRIES as u32,
            role: DescriptorRole::LogReader,
            process: ProcessRole::None,
            unit: Some(0),
            source: Some(MAX_ENTRIES as u64 + 1),
        });
        assert!(manifest.encode().is_err());
    }

    fn lifecycle_sample() -> LifecycleSnapshot {
        LifecycleSnapshot {
            graph_digest: [0x35; 32],
            target: 1,
            unit_count: 2,
            capture_monotonic_ns: 9_000_000,
            manager_started_monotonic_ns: 1_000_000,
            next_source_token: 17,
            init_ms: 27,
            boot_result: Some(true),
            units: vec![
                UnitLifecycleRecord {
                    unit: 0,
                    phase: 3,
                    exit_class: 0,
                    retries: 1,
                    flags: 0x21,
                    restarts: 4,
                    hook_indices: [2, 3, 4],
                    start_monotonic_ns: 2_000_000,
                    ready_monotonic_ns: 3_000_000,
                    deadline_monotonic_ns: u64::MAX,
                    reload_deadline_monotonic_ns: u64::MAX,
                    start_at_ms: 1,
                    ready_at_ms: 2,
                    observed_runtime_us: 300,
                    accepted_connections: 2,
                    process_pids: [10, 0, 11, 0, 12],
                    failure: None,
                },
                UnitLifecycleRecord {
                    unit: 1,
                    phase: 7,
                    exit_class: 4,
                    retries: 6,
                    flags: 0,
                    restarts: 9,
                    hook_indices: [0, 0, 0],
                    start_monotonic_ns: u64::MAX,
                    ready_monotonic_ns: u64::MAX,
                    deadline_monotonic_ns: u64::MAX,
                    reload_deadline_monotonic_ns: u64::MAX,
                    start_at_ms: u64::MAX,
                    ready_at_ms: u64::MAX,
                    observed_runtime_us: u64::MAX,
                    accepted_connections: 0,
                    process_pids: [0; 5],
                    failure: Some("exec failed: permission denied".into()),
                },
            ],
        }
    }

    #[test]
    fn lifecycle_snapshot_round_trips_variable_records() {
        let snapshot = lifecycle_sample();
        let encoded = snapshot.encode().unwrap();
        assert_eq!(LifecycleSnapshot::decode(&encoded).unwrap(), snapshot);
        let fd = sealed_memfd(&encoded).unwrap();
        assert_eq!(
            LifecycleSnapshot::decode(&read_sealed_memfd(fd.as_fd()).unwrap()).unwrap(),
            snapshot
        );
    }

    #[test]
    fn lifecycle_snapshot_decodes_v1_with_legacy_default_init_time() {
        let snapshot = lifecycle_sample();
        let encoded = snapshot.encode().unwrap();
        let mut legacy = encoded.clone();
        legacy.splice(88..96, [0; 4]);
        legacy[8..10].copy_from_slice(&LIFECYCLE_V1_VERSION.to_le_bytes());
        let length = u32::try_from(legacy.len()).unwrap();
        legacy[12..16].copy_from_slice(&length.to_le_bytes());

        let decoded = LifecycleSnapshot::decode(&legacy).unwrap();
        assert_eq!(decoded.init_ms, 0);
        assert_eq!(decoded.units, snapshot.units);
        assert_eq!(decoded.graph_digest, snapshot.graph_digest);
        assert_eq!(
            decoded.manager_started_monotonic_ns,
            snapshot.manager_started_monotonic_ns
        );
    }

    #[test]
    fn lifecycle_snapshot_preserves_manager_init_duration() {
        let snapshot = lifecycle_sample();
        let decoded = LifecycleSnapshot::decode(&snapshot.encode().unwrap()).unwrap();
        assert_eq!(decoded.init_ms, snapshot.init_ms);
    }

    #[test]
    fn lifecycle_snapshot_rejects_truncation_reserved_bits_and_bad_indexes() {
        let encoded = lifecycle_sample().encode().unwrap();
        for end in [0, 1, LIFECYCLE_HEADER_LEN - 1, encoded.len() - 1] {
            assert!(LifecycleSnapshot::decode(&encoded[..end]).is_err());
        }
        let mut reserved = encoded.clone();
        reserved[61] = 1;
        assert!(LifecycleSnapshot::decode(&reserved).is_err());
        let mut duplicate = lifecycle_sample();
        duplicate.units[1].unit = 0;
        assert!(duplicate.encode().is_err());
        let mut invalid_target = lifecycle_sample();
        invalid_target.target = 2;
        assert!(invalid_target.encode().is_err());
    }

    #[test]
    fn lifecycle_snapshot_bounds_failure_messages_and_record_count() {
        let mut too_long = lifecycle_sample();
        too_long.units[1].failure = Some("x".repeat(MAX_FAILURE_BYTES + 1));
        assert!(too_long.encode().is_err());
        let mut too_many = lifecycle_sample();
        too_many.unit_count = MAX_LIFECYCLE_UNITS as u32 + 1;
        assert!(too_many.encode().is_err());
        assert!(LifecycleSnapshot::decode(&vec![0; MAX_LIFECYCLE_BYTES + 1]).is_err());
    }

    #[test]
    fn lifecycle_snapshot_must_match_the_descriptor_manifest_generation() {
        let lifecycle = lifecycle_sample();
        let mut manifest = DescriptorManifest {
            graph_digest: lifecycle.graph_digest,
            target: lifecycle.target,
            unit_count: lifecycle.unit_count,
            entries: [
                DescriptorRole::Epoll,
                DescriptorRole::Signal,
                DescriptorRole::ManagerTimer,
                DescriptorRole::ControlListener,
                DescriptorRole::ControlLock,
            ]
            .into_iter()
            .enumerate()
            .map(|(index, role)| DescriptorEntry {
                fd: 3 + index as u32,
                role,
                process: ProcessRole::None,
                unit: None,
                source: None,
            })
            .collect(),
        };
        lifecycle.validate_manifest(&manifest).unwrap();

        manifest.target = 0;
        assert!(lifecycle.validate_manifest(&manifest).is_err());
        manifest.target = lifecycle.target;
        manifest.graph_digest[0] ^= 1;
        assert!(lifecycle.validate_manifest(&manifest).is_err());
    }

    fn scheduler_sample() -> SchedulerSnapshot {
        SchedulerSnapshot {
            graph_digest: [0x44; 32],
            target: 1,
            unit_count: 3,
            cpus: 12,
            configured_jobs: 8,
            storage_jobs: Some(2),
            effective_jobs: 4,
            minimum_jobs: 2,
            starting: 3,
            starting_storage: 1,
            concurrency: 1,
            job_policy: 2,
            reap_more: true,
            next_source_token: 19,
            armed_monotonic_ns: 9_000_000,
            priority_trained: 2,
            priorities: Some(vec![300, 200, 100]),
            pressure: Some(crate::scheduler::pressure::Snapshot {
                cpu_open: false,
                memory_open: false,
                previous_cpu: None,
                previous_memory_some: None,
                previous_memory_full: None,
                sampled_monotonic_ns: 8_000_000,
                current: 4,
                initialized: true,
            }),
            ready: vec![
                SchedulerQueueRecord {
                    unit: 0,
                    priority: 90,
                    storage: false,
                },
                SchedulerQueueRecord {
                    unit: 2,
                    priority: 70,
                    storage: false,
                },
                SchedulerQueueRecord {
                    unit: 1,
                    priority: 50,
                    storage: true,
                },
            ],
            deadlines: vec![
                SchedulerDeadlineRecord {
                    unit: 0,
                    reload: false,
                    monotonic_ns: 100,
                },
                SchedulerDeadlineRecord {
                    unit: 2,
                    reload: false,
                    monotonic_ns: 200,
                },
                SchedulerDeadlineRecord {
                    unit: 1,
                    reload: true,
                    monotonic_ns: 300,
                },
            ],
            samples: vec![
                BootSampleRecord {
                    unit: 0,
                    selected: true,
                    duration_us: 1500,
                },
                BootSampleRecord {
                    unit: 1,
                    selected: false,
                    duration_us: 0,
                },
                BootSampleRecord {
                    unit: 2,
                    selected: true,
                    duration_us: 900,
                },
            ],
        }
    }

    fn handoff_sample() -> HandoffSnapshot {
        let mut lifecycle = lifecycle_sample();
        for unit in &mut lifecycle.units {
            unit.accepted_connections = 0;
        }
        lifecycle.next_source_token = 20;
        let mut manifest = sample();
        manifest.graph_digest = lifecycle.graph_digest;
        manifest.target = lifecycle.target;
        manifest.unit_count = lifecycle.unit_count;
        manifest
            .entries
            .retain(|entry| entry.unit.is_none_or(|unit| unit < lifecycle.unit_count));
        manifest.entries.extend([
            DescriptorEntry {
                fd: 20,
                role: DescriptorRole::ControlClient,
                process: ProcessRole::None,
                unit: None,
                source: Some(17),
            },
            DescriptorEntry {
                fd: 21,
                role: DescriptorRole::LogWaiter,
                process: ProcessRole::None,
                unit: None,
                source: Some(18),
            },
            DescriptorEntry {
                fd: 22,
                role: DescriptorRole::LogReader,
                process: ProcessRole::None,
                unit: Some(0),
                source: Some(19),
            },
        ]);

        let mut scheduler = scheduler_sample();
        scheduler.graph_digest = lifecycle.graph_digest;
        scheduler.target = lifecycle.target;
        scheduler.unit_count = lifecycle.unit_count;
        scheduler.next_source_token = lifecycle.next_source_token;
        scheduler.priorities = Some(vec![300, 200]);
        scheduler
            .ready
            .retain(|record| record.unit < lifecycle.unit_count);
        scheduler
            .deadlines
            .retain(|record| record.unit < lifecycle.unit_count);
        scheduler
            .samples
            .retain(|record| record.unit < lifecycle.unit_count);
        let storage = StorageSnapshot::empty_for(&manifest);
        HandoffSnapshot {
            manifest,
            requests: RequestSnapshot {
                graph_digest: lifecycle.graph_digest,
                target: lifecycle.target,
                unit_count: lifecycle.unit_count,
                next_source_token: lifecycle.next_source_token,
                clients: vec![ControlClientRecord {
                    token: 17,
                    deadline_monotonic_ns: 10_000_000,
                    unit: Some(0),
                    goal: Some(0),
                    start_accepted: true,
                }],
                log_waiters: vec![LogWaiterRecord {
                    token: 18,
                    cursor_epoch: 3,
                    cursor_sequence: 9,
                }],
            },
            log_readers: LogReaderSnapshot {
                graph_digest: lifecycle.graph_digest,
                target: lifecycle.target,
                unit_count: lifecycle.unit_count,
                next_source_token: lifecycle.next_source_token,
                readers: vec![LogReaderRecord {
                    token: 19,
                    unit: 0,
                    level: 0,
                    partial_line: b"partial log record".to_vec(),
                    dropped: false,
                    tokens: 31,
                    refill_monotonic_ns: 5_000_000,
                }],
            },
            log_ring: LogRingSnapshot {
                graph_digest: lifecycle.graph_digest,
                target: lifecycle.target,
                unit_count: lifecycle.unit_count,
                ring: crate::logs::LogsSnapshot {
                    cursor: crate::log_protocol::Cursor { epoch: 3, seq: 9 },
                    records: vec![
                        crate::logs::SnapshotRecord {
                            at_ms: 120,
                            wall_ms: 1_700_000_000_000,
                            seq: 8,
                            unit: crate::logs::SnapshotUnit::Live(0),
                            level: 0,
                            text: "service started".to_owned(),
                        },
                        crate::logs::SnapshotRecord {
                            at_ms: 140,
                            wall_ms: 1_700_000_000_020,
                            seq: 9,
                            unit: crate::logs::SnapshotUnit::Removed("old.service".to_owned()),
                            level: 2,
                            text: "service removed".to_owned(),
                        },
                    ],
                },
            },
            path_watches: PathWatchSnapshot {
                graph_digest: lifecycle.graph_digest,
                target: lifecycle.target,
                unit_count: lifecycle.unit_count,
                watches: Vec::new(),
            },
            socket_activations: SocketActivationSnapshot {
                graph_digest: lifecycle.graph_digest,
                target: lifecycle.target,
                unit_count: lifecycle.unit_count,
                watches: Vec::new(),
                queues: Vec::new(),
            },
            automounts: AutomountSnapshot {
                graph_digest: lifecycle.graph_digest,
                target: lifecycle.target,
                unit_count: lifecycle.unit_count,
                watches: vec![AutomountWatchRecord {
                    source: 9,
                    unit: 1,
                    request_kind: 0,
                    request_token: 0,
                    last_attempt_monotonic_ns: u64::MAX,
                }],
            },
            timers: TimerActivationSnapshot {
                graph_digest: lifecycle.graph_digest,
                target: lifecycle.target,
                unit_count: lifecycle.unit_count,
                watches: Vec::new(),
            },
            storage,
            lifecycle,
            scheduler,
        }
    }

    fn encode_legacy_handoff(handoff: &HandoffSnapshot, version: u16) -> Vec<u8> {
        let current = handoff.encode().unwrap();
        let (header_len, first_omitted_section) = match version {
            HANDOFF_V5_VERSION => (HANDOFF_HEADER_LEN_V5, 44),
            HANDOFF_V6_VERSION => (HANDOFF_HEADER_LEN_V6, 48),
            HANDOFF_V7_VERSION => (HANDOFF_HEADER_LEN_V7, 52),
            HANDOFF_V8_VERSION => (HANDOFF_HEADER_LEN_V8, 56),
            HANDOFF_V9_VERSION => (HANDOFF_HEADER_LEN, 60),
            _ => panic!("unsupported test handoff version {version}"),
        };
        let omitted_len = (first_omitted_section..HANDOFF_HEADER_LEN)
            .step_by(4)
            .map(|offset| read_u32(&current, offset).unwrap() as usize)
            .sum::<usize>();
        let body_end = current.len() - omitted_len;
        let mut legacy = Vec::with_capacity(header_len + body_end - HANDOFF_HEADER_LEN);
        legacy.extend_from_slice(&current[..header_len]);
        legacy.extend_from_slice(&current[HANDOFF_HEADER_LEN..body_end]);
        legacy[8..10].copy_from_slice(&version.to_le_bytes());
        let legacy_len = legacy.len() as u32;
        legacy[12..16].copy_from_slice(&legacy_len.to_le_bytes());
        legacy
    }

    fn quiescent_handoff_sample() -> HandoffSnapshot {
        let mut handoff = handoff_sample();
        handoff.manifest.entries.retain(|entry| {
            matches!(
                entry.role,
                DescriptorRole::Epoll
                    | DescriptorRole::Signal
                    | DescriptorRole::ManagerTimer
                    | DescriptorRole::ControlListener
                    | DescriptorRole::ControlLock
                    | DescriptorRole::ControlClient
            )
        });
        handoff.lifecycle.next_source_token = 20;
        for unit in &mut handoff.lifecycle.units {
            unit.phase = 0;
            unit.flags = 0;
            unit.hook_indices = [0; 3];
            unit.deadline_monotonic_ns = u64::MAX;
            unit.reload_deadline_monotonic_ns = u64::MAX;
            unit.accepted_connections = 0;
            unit.process_pids = [0; 5];
        }
        handoff.lifecycle.units[1].phase = 3;
        handoff.lifecycle.units[1].flags = 1;
        handoff.lifecycle.boot_result = Some(true);
        handoff.requests.next_source_token = 20;
        handoff.requests.clients = vec![ControlClientRecord {
            token: 17,
            deadline_monotonic_ns: 10_000_000,
            unit: None,
            goal: None,
            start_accepted: false,
        }];
        handoff.requests.log_waiters.clear();
        handoff.log_readers.next_source_token = 20;
        handoff.log_readers.readers.clear();
        handoff.path_watches.watches.clear();
        handoff.socket_activations.watches.clear();
        handoff.socket_activations.queues.clear();
        handoff.automounts.watches.clear();
        handoff.timers.watches.clear();
        handoff.storage = StorageSnapshot::empty_for(&handoff.manifest);
        handoff.scheduler.next_source_token = 20;
        handoff.scheduler.starting = 0;
        handoff.scheduler.starting_storage = 0;
        handoff.scheduler.concurrency = 0;
        handoff.scheduler.pressure = None;
        handoff.scheduler.reap_more = false;
        handoff.scheduler.armed_monotonic_ns = u64::MAX;
        handoff.scheduler.ready.clear();
        handoff.scheduler.deadlines.clear();
        handoff.scheduler.samples.retain(|record| record.unit < 2);
        handoff
    }

    #[test]
    fn complete_handoff_round_trips_validated_sections_through_sealed_memfd() {
        let snapshot = handoff_sample();
        let encoded = snapshot.encode().unwrap();
        assert_eq!(HandoffSnapshot::decode(&encoded).unwrap(), snapshot);
        let fd = snapshot.to_sealed_memfd().unwrap();
        assert_eq!(
            HandoffSnapshot::from_sealed_memfd(fd.as_fd()).unwrap(),
            snapshot
        );
    }

    #[cfg(feature = "vm-reexec-test")]
    #[test]
    fn malformed_vm_handoff_memfds_are_sealed_and_rejected() {
        let snapshot = handoff_sample();
        for (fault, expected) in [
            (
                VmHandoffFault::UnsupportedEnvelopeVersion,
                "unsupported complete handoff version",
            ),
            (
                VmHandoffFault::MalformedDescriptorManifest,
                "reserved manifest fields are nonzero",
            ),
        ] {
            let fd = snapshot.to_sealed_memfd_with_vm_fault(fault).unwrap();
            let error = HandoffSnapshot::from_sealed_memfd(fd.as_fd()).unwrap_err();
            assert_eq!(error.to_string(), expected);
        }
    }

    #[test]
    fn v9_envelope_remains_decodable_with_its_storage_section() {
        let snapshot = handoff_sample();
        let mut encoded = snapshot.encode().unwrap();
        encoded[8..10].copy_from_slice(&HANDOFF_V9_VERSION.to_le_bytes());
        assert_eq!(HandoffSnapshot::decode(&encoded).unwrap(), snapshot);
    }

    #[test]
    fn supported_exec_subset_accepts_stable_units_and_one_idle_client() {
        let handoff = quiescent_handoff_sample();
        assert_eq!(handoff.validate_supported_reexec(20).unwrap(), 17);

        let mut armed_for_client = handoff.clone();
        armed_for_client.scheduler.armed_monotonic_ns =
            armed_for_client.requests.clients[0].deadline_monotonic_ns;
        assert_eq!(armed_for_client.validate_supported_reexec(20).unwrap(), 17);

        let mut unrelated_timer = armed_for_client;
        unrelated_timer.scheduler.armed_monotonic_ns += 5_000_001;
        assert!(unrelated_timer.validate_supported_reexec(20).is_err());

        let mut process = handoff.clone();
        process.lifecycle.units[1].process_pids[0] = 41;
        assert!(process.validate_supported_reexec(20).is_err());

        let mut pending_job = handoff;
        pending_job.requests.clients[0].unit = Some(0);
        pending_job.requests.clients[0].goal = Some(0);
        pending_job.requests.clients[0].start_accepted = true;
        assert!(pending_job.validate_supported_reexec(20).is_err());
    }

    #[test]
    fn supported_exec_subset_preserves_adaptive_pressure_baselines_and_readers() {
        let mut adaptive = quiescent_handoff_sample();
        adaptive.scheduler.concurrency = 1;
        adaptive.scheduler.effective_jobs = 3;
        adaptive.scheduler.minimum_jobs = 1;
        adaptive.scheduler.pressure = Some(crate::scheduler::pressure::Snapshot {
            cpu_open: true,
            memory_open: true,
            previous_cpu: Some(12_000),
            previous_memory_some: Some(34_000),
            previous_memory_full: Some(56_000),
            sampled_monotonic_ns: 8_500_000,
            current: 3,
            initialized: true,
        });
        adaptive.manifest.entries.extend([
            DescriptorEntry {
                fd: 23,
                role: DescriptorRole::PressureCpu,
                process: ProcessRole::None,
                unit: None,
                source: None,
            },
            DescriptorEntry {
                fd: 24,
                role: DescriptorRole::PressureMemory,
                process: ProcessRole::None,
                unit: None,
                source: None,
            },
        ]);
        assert_eq!(adaptive.validate_supported_reexec(20).unwrap(), 17);
        assert_eq!(
            HandoffSnapshot::decode(&adaptive.encode().unwrap()).unwrap(),
            adaptive
        );

        let mut missing_reader = adaptive.clone();
        missing_reader
            .manifest
            .entries
            .retain(|entry| entry.role != DescriptorRole::PressureCpu);
        assert!(missing_reader.validate_supported_reexec(20).is_err());

        let mut bad_cap = adaptive.clone();
        bad_cap.scheduler.pressure.as_mut().unwrap().current = 4;
        assert!(bad_cap.validate_supported_reexec(20).is_err());

        let mut legacy_reader = quiescent_handoff_sample();
        legacy_reader.manifest.entries.push(DescriptorEntry {
            fd: 23,
            role: DescriptorRole::PressureReader,
            process: ProcessRole::None,
            unit: None,
            source: None,
        });
        assert!(legacy_reader.validate_supported_reexec(20).is_err());
    }

    #[test]
    fn supported_exec_subset_preserves_a_path_activation_watch() {
        let mut handoff = quiescent_handoff_sample();
        handoff.manifest.entries.extend([
            DescriptorEntry {
                fd: 23,
                role: DescriptorRole::ActivationWatch,
                process: ProcessRole::None,
                unit: Some(0),
                source: Some(20),
            },
            DescriptorEntry {
                fd: 24,
                role: DescriptorRole::PathSubjectParent,
                process: ProcessRole::None,
                unit: Some(0),
                source: Some(20),
            },
        ]);
        handoff.lifecycle.units[0].phase = 3;
        handoff.lifecycle.units[0].flags = 1;
        handoff.lifecycle.next_source_token = 21;
        handoff.requests.next_source_token = 21;
        handoff.log_readers.next_source_token = 21;
        handoff.scheduler.next_source_token = 21;
        handoff.path_watches.watches.push(PathWatchRecord {
            source: 20,
            unit: 0,
            last_fire_monotonic_ns: u64::MAX,
            monitors: vec![PathMonitorRecord {
                observed: None,
                subject_parent_fd: Some(24),
                subject_directory_fd: None,
                routes: vec![PathRouteRecord {
                    watch_descriptor: 1,
                    child: Some(b"created".to_vec()),
                    glob: None,
                    terminal: true,
                }],
            }],
        });

        assert_eq!(handoff.validate_supported_reexec(20).unwrap(), 17);
        assert_eq!(
            HandoffSnapshot::decode(&handoff.encode().unwrap()).unwrap(),
            handoff
        );

        let mut missing_watch = handoff.clone();
        missing_watch
            .manifest
            .entries
            .retain(|entry| entry.role != DescriptorRole::ActivationWatch);
        assert!(missing_watch.validate_supported_reexec(20).is_err());

        let mut missing_subject = handoff.clone();
        missing_subject
            .manifest
            .entries
            .retain(|entry| entry.role != DescriptorRole::PathSubjectParent);
        assert!(missing_subject.validate_supported_reexec(20).is_err());

        let mut stale_source = handoff;
        stale_source.path_watches.watches[0].source = 21;
        assert!(stale_source.validate_supported_reexec(20).is_err());
    }

    #[test]
    fn supported_exec_subset_preserves_an_idle_socket_activation_watch() {
        let mut handoff = quiescent_handoff_sample();
        handoff.manifest.entries.push(DescriptorEntry {
            fd: 23,
            role: DescriptorRole::ActivationWatch,
            process: ProcessRole::None,
            unit: Some(0),
            source: Some(20),
        });
        handoff.lifecycle.units[0].phase = 3;
        handoff.lifecycle.units[0].flags = 1;
        handoff.lifecycle.next_source_token = 21;
        handoff.requests.next_source_token = 21;
        handoff.log_readers.next_source_token = 21;
        handoff.scheduler.next_source_token = 21;
        handoff.socket_activations.watches.push(SocketWatchRecord {
            source: 20,
            unit: 0,
            target: 1,
            armed: true,
            bound_path: Some((8, 99)),
        });

        assert_eq!(handoff.validate_supported_reexec(20).unwrap(), 17);
        assert_eq!(
            HandoffSnapshot::decode(&handoff.encode().unwrap()).unwrap(),
            handoff
        );

        let mut missing_descriptor = handoff.clone();
        missing_descriptor
            .manifest
            .entries
            .retain(|entry| entry.role != DescriptorRole::ActivationWatch);
        assert!(missing_descriptor.validate_supported_reexec(20).is_err());

        let mut stale_source = handoff;
        stale_source.socket_activations.watches[0].source = 21;
        assert!(stale_source.validate_supported_reexec(20).is_err());
    }

    #[test]
    fn supported_exec_subset_preserves_ordered_accepted_streams() {
        let mut handoff = live_main_handoff_sample();
        handoff.manifest.entries.extend([
            DescriptorEntry {
                fd: 23,
                role: DescriptorRole::ActivationWatch,
                process: ProcessRole::None,
                unit: Some(1),
                source: Some(15),
            },
            DescriptorEntry {
                fd: 80,
                role: DescriptorRole::AcceptedConnection,
                process: ProcessRole::None,
                unit: Some(0),
                source: None,
            },
            DescriptorEntry {
                fd: 81,
                role: DescriptorRole::AcceptedConnection,
                process: ProcessRole::None,
                unit: Some(0),
                source: None,
            },
        ]);
        handoff.socket_activations = socket_activation_sample();
        handoff.socket_activations.graph_digest = handoff.manifest.graph_digest;
        handoff.socket_activations.target = handoff.manifest.target;
        handoff.socket_activations.unit_count = handoff.manifest.unit_count;
        handoff.lifecycle.units[0].accepted_connections = 2;
        assert_eq!(handoff.validate_supported_reexec(20).unwrap(), 17);
        assert_eq!(
            HandoffSnapshot::decode(&handoff.encode().unwrap()).unwrap(),
            handoff
        );

        let mut missing_descriptor = handoff.clone();
        missing_descriptor
            .manifest
            .entries
            .retain(|entry| entry.fd != 81);
        assert!(missing_descriptor.validate_supported_reexec(20).is_err());

        let mut mismatched_count = handoff;
        mismatched_count.lifecycle.units[0].accepted_connections = 1;
        assert!(mismatched_count.validate_supported_reexec(20).is_err());
    }

    #[test]
    fn supported_exec_subset_preserves_an_idle_automount_watch() {
        let mut handoff = quiescent_handoff_sample();
        handoff.manifest.entries.extend([
            DescriptorEntry {
                fd: 23,
                role: DescriptorRole::ActivationWatch,
                process: ProcessRole::None,
                unit: Some(1),
                source: Some(9),
            },
            DescriptorEntry {
                fd: 24,
                role: DescriptorRole::ActivationControl,
                process: ProcessRole::None,
                unit: Some(1),
                source: Some(9),
            },
        ]);
        handoff.lifecycle.next_source_token = 20;
        handoff.requests.next_source_token = 20;
        handoff.log_readers.next_source_token = 20;
        handoff.scheduler.next_source_token = 20;
        handoff.automounts.watches.push(AutomountWatchRecord {
            source: 9,
            unit: 1,
            request_kind: 0,
            request_token: 0,
            last_attempt_monotonic_ns: u64::MAX,
        });
        handoff.storage.mounts.push(MountRecord {
            unit: 1,
            identity: 44,
        });

        assert_eq!(handoff.validate_supported_reexec(20).unwrap(), 17);
        assert_eq!(
            HandoffSnapshot::decode(&handoff.encode().unwrap()).unwrap(),
            handoff
        );

        for request_kind in [1, 2] {
            let mut pending_request = handoff.clone();
            pending_request.automounts.watches[0].request_kind = request_kind;
            pending_request.automounts.watches[0].request_token = 45;
            assert!(pending_request.validate().is_ok());
            assert!(
                pending_request.validate_supported_reexec(20).is_err(),
                "request kind {request_kind} must be refused before exec"
            );
        }

        let mut missing_control = handoff.clone();
        missing_control
            .manifest
            .entries
            .retain(|entry| entry.role != DescriptorRole::ActivationControl);
        assert!(missing_control.validate_supported_reexec(20).is_err());
    }

    #[test]
    fn supported_exec_subset_preserves_an_armed_timer_activation() {
        let mut handoff = quiescent_handoff_sample();
        handoff.manifest.entries.push(DescriptorEntry {
            fd: 8,
            role: DescriptorRole::TimerWatch,
            process: ProcessRole::None,
            unit: Some(0),
            source: Some(20),
        });
        handoff.lifecycle.units[0].phase = 3;
        handoff.lifecycle.units[0].flags = 1;
        handoff.lifecycle.next_source_token = 21;
        handoff.requests.next_source_token = 21;
        handoff.log_readers.next_source_token = 21;
        handoff.scheduler.next_source_token = 21;
        handoff.timers.watches.push(TimerWatchRecord {
            source: 20,
            unit: 0,
            clock: 2,
            flags: 0,
            due_ns: [u64::MAX, 5_000_000_000, u64::MAX],
            interval_ns: u64::MAX,
            persistent_previous_ns: u64::MAX,
            pending_stamp_ns: u64::MAX,
        });

        assert_eq!(handoff.validate_supported_reexec(20).unwrap(), 17);
        assert_eq!(
            HandoffSnapshot::decode(&handoff.encode().unwrap()).unwrap(),
            handoff
        );

        let mut missing_descriptor = handoff.clone();
        missing_descriptor
            .manifest
            .entries
            .retain(|entry| entry.role != DescriptorRole::TimerWatch);
        assert!(missing_descriptor.validate_supported_reexec(20).is_err());

        let mut inactive_unit = handoff.clone();
        inactive_unit.lifecycle.units[0].phase = 0;
        inactive_unit.lifecycle.units[0].flags = 0;
        assert!(inactive_unit.validate_supported_reexec(20).is_err());

        let mut duplicate_unit = handoff;
        duplicate_unit.manifest.entries.push(DescriptorEntry {
            fd: 9,
            role: DescriptorRole::TimerWatch,
            process: ProcessRole::None,
            unit: Some(0),
            source: Some(21),
        });
        duplicate_unit.lifecycle.next_source_token = 22;
        duplicate_unit.requests.next_source_token = 22;
        duplicate_unit.log_readers.next_source_token = 22;
        duplicate_unit.scheduler.next_source_token = 22;
        duplicate_unit.timers.watches.push(TimerWatchRecord {
            source: 21,
            unit: 0,
            clock: 2,
            flags: 0,
            due_ns: [u64::MAX, 6_000_000_000, u64::MAX],
            interval_ns: u64::MAX,
            persistent_previous_ns: u64::MAX,
            pending_stamp_ns: u64::MAX,
        });
        assert!(duplicate_unit.validate_supported_reexec(20).is_err());
    }

    fn live_main_handoff_sample() -> HandoffSnapshot {
        let mut handoff = quiescent_handoff_sample();
        handoff.lifecycle.units[0].phase = 3;
        handoff.lifecycle.units[0].flags = 1;
        handoff.lifecycle.units[0].process_pids[0] = 41;
        handoff.manifest.entries.extend([
            DescriptorEntry {
                fd: 8,
                role: DescriptorRole::Pidfd,
                process: ProcessRole::Main,
                unit: Some(0),
                source: None,
            },
            DescriptorEntry {
                fd: 9,
                role: DescriptorRole::ProcessCgroup,
                process: ProcessRole::Main,
                unit: Some(0),
                source: None,
            },
            DescriptorEntry {
                fd: 10,
                role: DescriptorRole::LogReader,
                process: ProcessRole::None,
                unit: Some(0),
                source: Some(20),
            },
            DescriptorEntry {
                fd: 11,
                role: DescriptorRole::LogReader,
                process: ProcessRole::None,
                unit: Some(0),
                source: Some(21),
            },
        ]);
        handoff.lifecycle.next_source_token = 22;
        handoff.requests.next_source_token = 22;
        handoff.log_readers.next_source_token = 22;
        handoff.log_readers.readers = vec![
            LogReaderRecord {
                token: 20,
                unit: 0,
                level: 0,
                partial_line: Vec::new(),
                dropped: false,
                tokens: 32,
                refill_monotonic_ns: 5_000_000,
            },
            LogReaderRecord {
                token: 21,
                unit: 0,
                level: 1,
                partial_line: b"partial stderr".to_vec(),
                dropped: false,
                tokens: 31,
                refill_monotonic_ns: 5_000_000,
            },
        ];
        handoff.scheduler.next_source_token = 22;
        handoff
    }

    fn live_notify_watchdog_handoff_sample() -> HandoffSnapshot {
        let mut handoff = live_main_handoff_sample();
        let deadline = 9_500_000;
        handoff.manifest.entries.push(DescriptorEntry {
            fd: 12,
            role: DescriptorRole::NotifySocket,
            process: ProcessRole::None,
            unit: Some(0),
            source: Some(22),
        });
        handoff.lifecycle.units[0].deadline_monotonic_ns = deadline;
        handoff.lifecycle.next_source_token = 23;
        handoff.requests.next_source_token = 23;
        handoff.log_readers.next_source_token = 23;
        handoff.scheduler.next_source_token = 23;
        handoff.scheduler.armed_monotonic_ns = deadline;
        handoff.scheduler.deadlines = vec![SchedulerDeadlineRecord {
            unit: 0,
            reload: false,
            monotonic_ns: deadline,
        }];
        handoff
    }

    #[test]
    fn supported_exec_subset_preserves_a_live_main_pidfd_cgroup_and_log_pipes() {
        let handoff = live_main_handoff_sample();
        assert_eq!(handoff.validate_supported_reexec(20).unwrap(), 17);
        let decoded = HandoffSnapshot::decode(&handoff.encode().unwrap()).unwrap();
        assert_eq!(decoded, handoff);

        let mut missing_pidfd = handoff.clone();
        missing_pidfd
            .manifest
            .entries
            .retain(|entry| entry.role != DescriptorRole::Pidfd);
        assert!(missing_pidfd.validate_supported_reexec(20).is_err());

        let mut wrong_log_owner = handoff;
        wrong_log_owner.log_readers.readers[1].unit = 1;
        assert!(wrong_log_owner.validate_supported_reexec(20).is_err());
    }

    #[test]
    fn supported_exec_subset_preserves_completed_start_hook_state() {
        let mut handoff = live_main_handoff_sample();
        let unit = &mut handoff.lifecycle.units[0];
        unit.flags |= (1 << 3) | (1 << 4);
        unit.hook_indices = [2, 1, 0];
        assert_eq!(handoff.validate_supported_reexec(20).unwrap(), 17);
        assert_eq!(
            HandoffSnapshot::decode(&handoff.encode().unwrap()).unwrap(),
            handoff
        );

        let mut running_hook = handoff.clone();
        running_hook.lifecycle.units[0].flags &= !(1 << 4);
        assert!(running_hook.validate_supported_reexec(20).is_err());

        let mut missing_post_index = handoff.clone();
        missing_post_index.lifecycle.units[0].hook_indices[1] = 0;
        assert!(missing_post_index.validate_supported_reexec(20).is_err());

        let mut running_stop_post = handoff;
        running_stop_post.lifecycle.units[0].hook_indices[2] = 1;
        assert!(running_stop_post.validate_supported_reexec(20).is_err());
    }

    #[test]
    fn supported_exec_subset_preserves_completed_oneshot_start_state() {
        let mut handoff = quiescent_handoff_sample();
        let unit = &mut handoff.lifecycle.units[0];
        unit.flags = 1 << 10;
        assert_eq!(handoff.validate_supported_reexec(20).unwrap(), 17);
        assert_eq!(
            HandoffSnapshot::decode(&handoff.encode().unwrap()).unwrap(),
            handoff
        );

        let mut active = live_main_handoff_sample();
        active.lifecycle.units[0].flags |= 1 << 10;
        assert!(active.validate_supported_reexec(20).is_err());
    }

    #[test]
    fn supported_exec_subset_accepts_one_owned_notification_socket() {
        let mut handoff = live_main_handoff_sample();
        handoff.manifest.entries.push(DescriptorEntry {
            fd: 12,
            role: DescriptorRole::NotifySocket,
            process: ProcessRole::None,
            unit: Some(0),
            source: Some(22),
        });
        handoff.lifecycle.next_source_token = 23;
        handoff.requests.next_source_token = 23;
        handoff.log_readers.next_source_token = 23;
        handoff.scheduler.next_source_token = 23;
        assert_eq!(handoff.validate_supported_reexec(20).unwrap(), 17);

        let mut duplicate = handoff.clone();
        duplicate.manifest.entries.push(DescriptorEntry {
            fd: 13,
            role: DescriptorRole::NotifySocket,
            process: ProcessRole::None,
            unit: Some(0),
            source: Some(23),
        });
        duplicate.lifecycle.next_source_token = 24;
        duplicate.requests.next_source_token = 24;
        duplicate.log_readers.next_source_token = 24;
        duplicate.scheduler.next_source_token = 24;
        assert!(duplicate.validate_supported_reexec(20).is_err());

        let mut orphan = quiescent_handoff_sample();
        orphan.manifest.entries.push(DescriptorEntry {
            fd: 8,
            role: DescriptorRole::NotifySocket,
            process: ProcessRole::None,
            unit: Some(0),
            source: Some(20),
        });
        orphan.lifecycle.next_source_token = 21;
        orphan.requests.next_source_token = 21;
        orphan.log_readers.next_source_token = 21;
        orphan.scheduler.next_source_token = 21;
        assert!(orphan.validate_supported_reexec(20).is_err());
    }

    #[test]
    fn supported_exec_subset_preserves_a_notify_watchdog_deadline() {
        let handoff = live_notify_watchdog_handoff_sample();
        assert_eq!(handoff.validate_supported_reexec(20).unwrap(), 17);
        assert_eq!(
            HandoffSnapshot::decode(&handoff.encode().unwrap()).unwrap(),
            handoff
        );

        let mut missing_scheduler_deadline = handoff.clone();
        missing_scheduler_deadline.scheduler.deadlines.clear();
        assert!(
            missing_scheduler_deadline
                .validate_supported_reexec(20)
                .is_err()
        );

        let mut stale_scheduler_deadline = handoff;
        stale_scheduler_deadline.scheduler.deadlines[0].monotonic_ns += 5_000_001;
        assert!(
            stale_scheduler_deadline
                .validate_supported_reexec(20)
                .is_err()
        );

        let mut independently_sampled = live_notify_watchdog_handoff_sample();
        independently_sampled.scheduler.deadlines[0].monotonic_ns += 1_000_000;
        assert_eq!(
            independently_sampled.validate_supported_reexec(20).unwrap(),
            17
        );
    }

    #[test]
    fn v5_handoff_decodes_with_path_watch_section() {
        let mut handoff = quiescent_handoff_sample();
        handoff.log_ring.ring.cursor.seq = 0;
        handoff.log_ring.ring.records.clear();
        let snapshot =
            HandoffSnapshot::decode(&encode_legacy_handoff(&handoff, HANDOFF_V5_VERSION)).unwrap();
        assert!(!snapshot.requests.clients.is_empty());
        assert_eq!(snapshot.log_ring.ring.cursor.seq, 0);
        assert!(snapshot.log_ring.ring.records.is_empty());
        assert!(snapshot.path_watches.watches.is_empty());
    }

    #[test]
    fn v5_path_route_decodes_and_matches_descriptor_owners() {
        let mut handoff = quiescent_handoff_sample();
        handoff.manifest.entries.extend([
            DescriptorEntry {
                fd: 23,
                role: DescriptorRole::ActivationWatch,
                process: ProcessRole::None,
                unit: Some(0),
                source: Some(20),
            },
            DescriptorEntry {
                fd: 24,
                role: DescriptorRole::PathSubjectParent,
                process: ProcessRole::None,
                unit: Some(0),
                source: Some(20),
            },
        ]);
        for next_source in [
            &mut handoff.lifecycle.next_source_token,
            &mut handoff.requests.next_source_token,
            &mut handoff.log_readers.next_source_token,
            &mut handoff.scheduler.next_source_token,
        ] {
            *next_source = 21;
        }
        handoff.path_watches.watches.push(PathWatchRecord {
            source: 20,
            unit: 0,
            last_fire_monotonic_ns: u64::MAX,
            monitors: vec![PathMonitorRecord {
                observed: None,
                subject_parent_fd: Some(24),
                subject_directory_fd: None,
                routes: vec![PathRouteRecord {
                    watch_descriptor: 1,
                    child: Some(b"nested".to_vec()),
                    glob: Some(b"*.ready".to_vec()),
                    terminal: true,
                }],
            }],
        });
        let snapshot =
            HandoffSnapshot::decode(&encode_legacy_handoff(&handoff, HANDOFF_V5_VERSION)).unwrap();
        assert_eq!(snapshot.path_watches.watches.len(), 1);
        let watch = &snapshot.path_watches.watches[0];
        assert_eq!(watch.source, 20);
        assert_eq!(
            watch.monitors[0].routes[0].child.as_deref(),
            Some(&b"nested"[..])
        );
        assert_eq!(
            watch.monitors[0].routes[0].glob.as_deref(),
            Some(&b"*.ready"[..])
        );
    }

    #[test]
    fn legacy_v6_seed_with_unrepresented_automount_descriptors_is_rejected() {
        let result = HandoffSnapshot::decode(&encode_legacy_handoff(
            &handoff_sample(),
            HANDOFF_V6_VERSION,
        ));
        assert!(result.is_err());

        let mut legacy = handoff_sample();
        legacy.automounts.watches.clear();
        legacy
            .manifest
            .entries
            .retain(|entry| entry.source != Some(9));
        let version_six = encode_legacy_handoff(&legacy, HANDOFF_V6_VERSION);
        let restored = HandoffSnapshot::decode(&version_six).unwrap();
        assert!(restored.automounts.watches.is_empty());
        assert!(restored.storage.mounts.is_empty());
    }

    #[test]
    fn v8_handoff_is_readable_only_when_it_has_no_unrepresented_mount_worker_state() {
        let current = handoff_sample().encode().unwrap();
        let storage_len = read_u32(&current, 56).unwrap() as usize;
        let content_end = current.len() - storage_len;
        let mut version_eight = current[..HANDOFF_HEADER_LEN_V8].to_vec();
        version_eight[8..10].copy_from_slice(&HANDOFF_V8_VERSION.to_le_bytes());
        let legacy_length = HANDOFF_HEADER_LEN_V8 + content_end - HANDOFF_HEADER_LEN;
        version_eight[12..16].copy_from_slice(&(legacy_length as u32).to_le_bytes());
        version_eight.extend_from_slice(&current[HANDOFF_HEADER_LEN..content_end]);
        let restored = HandoffSnapshot::decode(&version_eight).unwrap();
        assert!(restored.storage.mounts.is_empty());

        let mut mounted = handoff_sample();
        mounted.manifest.entries.push(DescriptorEntry {
            fd: 23,
            role: DescriptorRole::MountReply,
            process: ProcessRole::Main,
            unit: Some(0),
            source: None,
        });
        mounted.storage.workers.push(MountWorkerRecord {
            unit: 0,
            process: ProcessRole::Main,
            kind: 1,
        });
        let current = mounted.encode().unwrap();
        let storage_len = read_u32(&current, 56).unwrap() as usize;
        let content_end = current.len() - storage_len;
        let mut legacy = current[..HANDOFF_HEADER_LEN_V8].to_vec();
        legacy[8..10].copy_from_slice(&HANDOFF_V8_VERSION.to_le_bytes());
        let legacy_length = HANDOFF_HEADER_LEN_V8 + content_end - HANDOFF_HEADER_LEN;
        legacy[12..16].copy_from_slice(&(legacy_length as u32).to_le_bytes());
        legacy.extend_from_slice(&current[HANDOFF_HEADER_LEN..content_end]);
        assert!(HandoffSnapshot::decode(&legacy).is_err());
    }

    #[test]
    fn v7_automount_handoff_preserves_pending_request_state() {
        let mut handoff = socket_handoff_sample();
        handoff.automounts.watches[0].request_kind = 1;
        handoff.automounts.watches[0].request_token = 44;
        let snapshot =
            HandoffSnapshot::decode(&encode_legacy_handoff(&handoff, HANDOFF_V7_VERSION)).unwrap();
        assert_eq!(snapshot.automounts.watches.len(), 1);
        assert_eq!(snapshot.automounts.watches[0].source, 9);
        assert_eq!(snapshot.automounts.watches[0].unit, 1);
        assert_eq!(snapshot.automounts.watches[0].request_kind, 1);
        assert_eq!(snapshot.automounts.watches[0].request_token, 44);
        assert_eq!(snapshot.socket_activations.watches.len(), 1);
        assert_eq!(snapshot.socket_activations.watches[0].source, 15);
        assert!(snapshot.socket_activations.watches[0].armed);
        assert_eq!(
            snapshot.socket_activations.watches[0].bound_path,
            Some((8, 99))
        );
        assert_eq!(snapshot.socket_activations.queues[0].unit, 0);
        assert_eq!(snapshot.socket_activations.queues[0].fds, [81, 80]);
        assert_eq!(snapshot.lifecycle.units[0].accepted_connections, 2);
    }

    #[test]
    fn log_ring_snapshot_preserves_live_and_removed_units_and_rejects_corruption() {
        let mut snapshot = handoff_sample().log_ring;
        let encoded = snapshot.encode().unwrap();
        assert_eq!(LogRingSnapshot::decode(&encoded).unwrap(), snapshot);

        let mut bad_reserved = encoded.clone();
        bad_reserved[LOG_RING_HEADER_LEN + 41] = 1;
        assert!(LogRingSnapshot::decode(&bad_reserved).is_err());

        let mut bad_identity = encoded;
        bad_identity[LOG_RING_HEADER_LEN + 32..LOG_RING_HEADER_LEN + 36]
            .copy_from_slice(&99u32.to_le_bytes());
        assert!(LogRingSnapshot::decode(&bad_identity).is_err());

        snapshot.ring.records[1].seq = 10;
        assert!(snapshot.encode().is_err());
    }

    #[test]
    fn request_snapshot_rejects_bad_jobs_tokens_and_manifest_links() {
        let mut snapshot = handoff_sample();
        let encoded = snapshot.requests.encode().unwrap();
        assert_eq!(
            RequestSnapshot::decode(&encoded).unwrap(),
            snapshot.requests
        );

        snapshot.requests.clients[0].goal = Some(9);
        assert!(snapshot.requests.encode().is_err());

        let mut snapshot = handoff_sample();
        snapshot.requests.log_waiters[0].token = snapshot.requests.clients[0].token;
        assert!(snapshot.requests.encode().is_err());

        let mut snapshot = handoff_sample();
        snapshot.requests.clients[0].token = 19;
        assert!(snapshot.encode().is_err());
    }

    #[test]
    fn request_snapshot_decoder_rejects_header_record_and_count_corruption() {
        let encoded = handoff_sample().requests.encode().unwrap();
        for end in [0, 1, REQUEST_HEADER_LEN - 1, encoded.len() - 1] {
            assert!(RequestSnapshot::decode(&encoded[..end]).is_err());
        }
        let mut reserved = encoded.clone();
        reserved[REQUEST_HEADER_LEN + 22] = 1;
        assert!(RequestSnapshot::decode(&reserved).is_err());
        let mut count = encoded;
        count[64..68].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(RequestSnapshot::decode(&count).is_err());
    }

    #[test]
    fn log_reader_snapshot_round_trips_partial_line_and_rejects_invalid_state() {
        let snapshot = handoff_sample();
        let encoded = snapshot.log_readers.encode().unwrap();
        assert_eq!(
            LogReaderSnapshot::decode(&encoded).unwrap(),
            snapshot.log_readers
        );
        snapshot
            .log_readers
            .validate_manifest(&snapshot.manifest)
            .unwrap();

        let mut too_long = snapshot.log_readers.clone();
        too_long.readers[0].partial_line = vec![b'x'; crate::logs::MAX_LINE + 1];
        assert!(too_long.encode().is_err());
        let mut invalid_level = snapshot.log_readers.clone();
        invalid_level.readers[0].level = 2;
        assert!(invalid_level.encode().is_err());
        let mut bad_tokens = snapshot.log_readers.clone();
        bad_tokens.readers[0].tokens = 33;
        assert!(bad_tokens.encode().is_err());
        let mut absent_descriptor = snapshot.manifest.clone();
        absent_descriptor
            .entries
            .retain(|entry| entry.role != DescriptorRole::LogReader);
        assert!(
            snapshot
                .log_readers
                .validate_manifest(&absent_descriptor)
                .is_err()
        );
    }

    #[test]
    fn log_reader_decoder_rejects_reserved_and_trailing_bytes() {
        let mut encoded = handoff_sample().log_readers.encode().unwrap();
        encoded[LOG_READER_HEADER_LEN + 15] = 1;
        assert!(LogReaderSnapshot::decode(&encoded).is_err());
        let mut encoded = handoff_sample().log_readers.encode().unwrap();
        encoded.push(0);
        let total = encoded.len() as u32;
        encoded[12..16].copy_from_slice(&total.to_le_bytes());
        assert!(LogReaderSnapshot::decode(&encoded).is_err());
    }

    #[test]
    fn complete_handoff_rejects_truncation_bad_lengths_and_generation_mismatch() {
        let snapshot = handoff_sample();
        let encoded = snapshot.encode().unwrap();
        for end in [0, 1, HANDOFF_HEADER_LEN - 1, encoded.len() - 1] {
            assert!(HandoffSnapshot::decode(&encoded[..end]).is_err());
        }
        let mut wrong_total = encoded.clone();
        wrong_total[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(HandoffSnapshot::decode(&wrong_total).is_err());
        let mut wrong_section_sum = encoded.clone();
        wrong_section_sum[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(HandoffSnapshot::decode(&wrong_section_sum).is_err());
        let mut reserved = encoded;
        reserved[28] = 1;
        assert!(HandoffSnapshot::decode(&reserved).is_err());

        let mut mismatched = snapshot;
        mismatched.scheduler.graph_digest[0] ^= 1;
        assert!(mismatched.encode().is_err());

        let mut duplicate_source = handoff_sample();
        duplicate_source.log_readers.readers[0].token = duplicate_source.requests.clients[0].token;
        assert!(duplicate_source.encode().is_err());
    }

    #[test]
    fn scheduler_snapshot_round_trips_queues_deadlines_samples_and_adaptive_rank() {
        let snapshot = scheduler_sample();
        let encoded = snapshot.encode().unwrap();
        assert_eq!(SchedulerSnapshot::decode(&encoded).unwrap(), snapshot);

        let mut legacy = encoded[..SCHEDULER_V1_HEADER_LEN].to_vec();
        legacy.extend_from_slice(&encoded[SCHEDULER_HEADER_LEN..]);
        legacy[8..10].copy_from_slice(&SCHEDULER_V1_VERSION.to_le_bytes());
        let legacy_len = legacy.len() as u32;
        legacy[12..16].copy_from_slice(&legacy_len.to_le_bytes());
        let mut expected = snapshot;
        expected.pressure = None;
        assert_eq!(SchedulerSnapshot::decode(&legacy).unwrap(), expected);
    }

    #[test]
    fn scheduler_snapshot_rejects_truncation_bad_flags_and_inconsistent_counts() {
        let encoded = scheduler_sample().encode().unwrap();
        for end in [0, 1, SCHEDULER_HEADER_LEN - 1, encoded.len() - 1] {
            assert!(SchedulerSnapshot::decode(&encoded[..end]).is_err());
        }
        let mut reserved = encoded.clone();
        reserved[86] = 0x80;
        assert!(SchedulerSnapshot::decode(&reserved).is_err());
        let mut bad_pressure_flags = encoded.clone();
        bad_pressure_flags[SCHEDULER_V1_HEADER_LEN] = 0x80;
        assert!(SchedulerSnapshot::decode(&bad_pressure_flags).is_err());
        let mut absent_baseline_value = encoded.clone();
        absent_baseline_value[SCHEDULER_V1_HEADER_LEN + 16] = 1;
        assert!(SchedulerSnapshot::decode(&absent_baseline_value).is_err());
        let mut invalid_pressure_cap = encoded.clone();
        invalid_pressure_cap[SCHEDULER_V1_HEADER_LEN + 4..SCHEDULER_V1_HEADER_LEN + 8]
            .copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(SchedulerSnapshot::decode(&invalid_pressure_cap).is_err());
        let mut invalid_bool = encoded.clone();
        invalid_bool[SCHEDULER_HEADER_LEN + 4] = 2;
        assert!(SchedulerSnapshot::decode(&invalid_bool).is_err());
        let mut wrong_count = encoded;
        wrong_count[108..112].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(SchedulerSnapshot::decode(&wrong_count).is_err());
    }

    #[test]
    fn scheduler_snapshot_rejects_duplicate_queues_deadlines_and_bad_samples() {
        let mut duplicated_queue = scheduler_sample();
        duplicated_queue.ready[1].unit = duplicated_queue.ready[0].unit;
        assert!(duplicated_queue.encode().is_err());
        let mut duplicated_deadline = scheduler_sample();
        duplicated_deadline.deadlines[1].unit = duplicated_deadline.deadlines[0].unit;
        assert!(duplicated_deadline.encode().is_err());
        let mut invalid_sample = scheduler_sample();
        invalid_sample.samples[0].selected = false;
        assert!(invalid_sample.encode().is_err());
        let mut invalid_priority = scheduler_sample();
        invalid_priority.priority_trained = 0;
        assert!(invalid_priority.encode().is_err());
    }

    #[test]
    fn scheduler_snapshot_matches_descriptor_manifest_identity() {
        let snapshot = scheduler_sample();
        let mut manifest = DescriptorManifest {
            graph_digest: snapshot.graph_digest,
            target: snapshot.target,
            unit_count: snapshot.unit_count,
            entries: [
                DescriptorRole::Epoll,
                DescriptorRole::Signal,
                DescriptorRole::ManagerTimer,
                DescriptorRole::ControlListener,
                DescriptorRole::ControlLock,
            ]
            .into_iter()
            .enumerate()
            .map(|(index, role)| DescriptorEntry {
                fd: 3 + index as u32,
                role,
                process: ProcessRole::None,
                unit: None,
                source: None,
            })
            .collect(),
        };
        snapshot.validate_manifest(&manifest).unwrap();
        manifest.graph_digest[0] ^= 1;
        assert!(snapshot.validate_manifest(&manifest).is_err());
    }

    #[test]
    fn scheduler_snapshot_must_match_unit_lifecycle_generation() {
        let lifecycle = lifecycle_sample();
        let mut scheduler = scheduler_sample();
        scheduler.graph_digest = lifecycle.graph_digest;
        scheduler.unit_count = lifecycle.unit_count;
        scheduler.next_source_token = lifecycle.next_source_token;
        scheduler.priorities = Some(vec![300, 200]);
        scheduler.priority_trained = 1;
        scheduler.ready.retain(|item| item.unit != 2);
        scheduler.deadlines.retain(|item| item.unit != 2);
        scheduler.samples.retain(|item| item.unit != 2);
        scheduler.validate_lifecycle(&lifecycle).unwrap();

        scheduler.next_source_token += 1;
        assert!(scheduler.validate_lifecycle(&lifecycle).is_err());
    }
}
