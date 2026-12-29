//! The cache is an optimization of the active unit files, never their authority.
use super::*;
use rustix::thread::CapabilitySet;
use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddrV4, SocketAddrV6};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::time::{SystemTime, UNIX_EPOCH};

pub const PATH: &str = "/etc/rynit/graph.cache";
// Bump when the wire layout or source compiler semantics change.
const MAGIC: &[u8; 8] = b"RYNGRPH\x1e";
const MAX_CACHE: u64 = 32 * 1024 * 1024;

pub fn load(
    dirs: &[PathBuf],
    owner: u32,
    storage: StorageSources<'_>,
    path: &Path,
) -> io::Result<Graph> {
    validate_path(parent(path)?, owner, true)?;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.uid() != owner || meta.mode() & 0o022 != 0 || meta.len() > MAX_CACHE
    {
        return Err(invalid("unsafe or oversized unit graph cache"));
    }
    let capacity = usize::try_from(meta.len())
        .map_err(|_| invalid("unit graph cache size does not fit memory limits"))?;
    let mut data = Vec::new();
    data.try_reserve_exact(capacity)
        .map_err(|err| io::Error::other(format!("cannot reserve unit graph cache: {err}")))?;
    file.take(MAX_CACHE + 1).read_to_end(&mut data)?;
    let mut payload = open_payload(&data)?;
    let files = unit_files(dirs, owner)?;
    if !sources_match(&mut payload, &files, storage, owner)? {
        return Err(invalid("unit graph cache is stale"));
    }
    let graph = Graph::read(&mut payload)?;
    if !payload.is_empty() {
        return Err(invalid("unexpected data at end of unit graph cache"));
    }
    Ok(graph)
}

pub fn compile(
    dirs: &[PathBuf],
    owner: u32,
    storage: StorageSources<'_>,
    path: &Path,
) -> io::Result<usize> {
    let directory = parent(path)?;
    validate_path(directory, owner, true)?;
    let files = unit_files(dirs, owner)?;
    let sources = Sources::inspect(&files, storage, owner)?;
    let graph = Graph::load_files(files, owner, storage)?;
    if graph.units.is_empty() {
        return Err(invalid("no units found"));
    }
    let mut data = MAGIC.to_vec();
    sources.write(&mut data)?;
    graph.write(&mut data)?;
    checksum(&data).write(&mut data)?;
    if data.len() as u64 > MAX_CACHE {
        return Err(invalid("unit graph exceeds cache size limit"));
    }

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let staged = directory.join(format!(".rynit-graph.{}.{nonce}.next", std::process::id()));
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&staged)?;
    let result = (|| {
        output.write_all(&data)?;
        output.sync_all()?;
        if sources != Sources::inspect(&unit_files(dirs, owner)?, storage, owner)? {
            return Err(invalid("unit inputs changed during compilation"));
        }
        fs::rename(&staged, path)?;
        File::open(directory)?.sync_all()
    })();
    if result.is_err() {
        let _ = fs::remove_file(&staged);
    }
    result?;
    Ok(graph.units.len())
}

fn parent(path: &Path) -> io::Result<&Path> {
    path.parent()
        .filter(|directory| !directory.as_os_str().is_empty())
        .ok_or_else(|| invalid("unit cache requires a parent directory"))
}

#[derive(PartialEq, Eq)]
struct Sources {
    files: Vec<Stamp>,
    fstab: Option<Stamp>,
    crypttab: Option<Stamp>,
    passwd: Option<Stamp>,
    group: Option<Stamp>,
}

impl Sources {
    fn inspect(
        files: &BTreeMap<String, PathBuf>,
        storage: StorageSources<'_>,
        owner: u32,
    ) -> io::Result<Self> {
        Ok(Self {
            files: files
                .values()
                .map(|path| Stamp::inspect(path, owner))
                .collect::<io::Result<_>>()?,
            fstab: storage
                .fstab
                .map(|path| Stamp::inspect(path, owner))
                .transpose()?,
            crypttab: storage
                .crypttab
                .map(|path| Stamp::inspect(path, owner))
                .transpose()?,
            passwd: Stamp::inspect_optional_account(Path::new("/etc/passwd")),
            group: Stamp::inspect_optional_account(Path::new("/etc/group")),
        })
    }
}

#[derive(PartialEq, Eq)]
struct Stamp {
    path: PathBuf,
    dev: u64,
    ino: u64,
    size: u64,
    uid: u32,
    mode: u32,
    ctime: i64,
    ctime_nsec: i64,
    mtime: i64,
    mtime_nsec: i64,
}

impl Stamp {
    fn inspect(path: &Path, owner: u32) -> io::Result<Self> {
        Self::inspect_with_limit(path, owner, MAX_FILE_BYTES)
    }

    fn inspect_optional_account(path: &Path) -> Option<Self> {
        Self::inspect_account(path, 0)
    }

    fn inspect_account(path: &Path, owner: u32) -> Option<Self> {
        Self::inspect_with_limit(path, owner, MAX_ACCOUNT_FILE_BYTES).ok()
    }

    fn inspect_with_limit(path: &Path, owner: u32, max_bytes: u64) -> io::Result<Self> {
        let meta = trusted_metadata(path, owner, max_bytes)?;
        Ok(Self {
            path: path.into(),
            dev: meta.dev(),
            ino: meta.ino(),
            size: meta.len(),
            uid: meta.uid(),
            mode: meta.mode(),
            ctime: meta.ctime(),
            ctime_nsec: meta.ctime_nsec(),
            mtime: meta.mtime(),
            mtime_nsec: meta.mtime_nsec(),
        })
    }
}

// Borrow paths from the cache buffer; a fresh boot need not allocate a
// second path string or retain all source stamps while validating the graph.
struct BorrowedStamp<'a> {
    path: &'a [u8],
    dev: u64,
    ino: u64,
    size: u64,
    uid: u32,
    mode: u32,
    ctime: i64,
    ctime_nsec: i64,
    mtime: i64,
    mtime_nsec: i64,
}

impl<'a> BorrowedStamp<'a> {
    fn read(buf: &mut &'a [u8]) -> io::Result<Self> {
        let len = usize::read(buf)?;
        Ok(Self {
            path: take(buf, len)?,
            dev: u64::read(buf)?,
            ino: u64::read(buf)?,
            size: u64::read(buf)?,
            uid: u32::read(buf)?,
            mode: u32::read(buf)?,
            ctime: i64::read(buf)?,
            ctime_nsec: i64::read(buf)?,
            mtime: i64::read(buf)?,
            mtime_nsec: i64::read(buf)?,
        })
    }

    fn same_path(&self, path: &Path) -> bool {
        self.path == path.as_os_str().as_bytes() || Path::new(OsStr::from_bytes(self.path)) == path
    }

    fn matches_metadata(&self, path: &Path, meta: &fs::Metadata) -> bool {
        self.same_path(path)
            && self.dev == meta.dev()
            && self.ino == meta.ino()
            && self.size == meta.len()
            && self.uid == meta.uid()
            && self.mode == meta.mode()
            && self.ctime == meta.ctime()
            && self.ctime_nsec == meta.ctime_nsec()
            && self.mtime == meta.mtime()
            && self.mtime_nsec == meta.mtime_nsec()
    }

    fn matches(&self, path: &Path, owner: u32, max_bytes: u64) -> io::Result<bool> {
        if !self.same_path(path) {
            return Ok(false);
        }
        let meta = trusted_metadata(path, owner, max_bytes)?;
        Ok(self.matches_metadata(path, &meta))
    }
}

fn sources_match(
    buf: &mut &[u8],
    files: &BTreeMap<String, PathBuf>,
    storage: StorageSources<'_>,
    owner: u32,
) -> io::Result<bool> {
    if collection_len(buf)? != files.len() {
        return Ok(false);
    }
    for path in files.values() {
        if !BorrowedStamp::read(buf)?.matches(path, owner, MAX_FILE_BYTES)? {
            return Ok(false);
        }
    }
    for path in [storage.fstab, storage.crypttab] {
        match (bool::read(buf)?, path) {
            (true, Some(path)) => {
                if !BorrowedStamp::read(buf)?.matches(path, owner, MAX_FILE_BYTES)? {
                    return Ok(false);
                }
            }
            (false, None) => {}
            _ => return Ok(false),
        }
    }
    for path in [Path::new("/etc/passwd"), Path::new("/etc/group")] {
        let present = bool::read(buf)?;
        let meta = trusted_metadata(path, 0, MAX_ACCOUNT_FILE_BYTES).ok();
        match (present, meta) {
            (true, Some(meta)) => {
                if !BorrowedStamp::read(buf)?.matches_metadata(path, &meta) {
                    return Ok(false);
                }
            }
            (false, None) => {}
            _ => return Ok(false),
        }
    }
    Ok(true)
}

fn trusted_metadata(path: &Path, owner: u32, max_bytes: u64) -> io::Result<fs::Metadata> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.uid() != owner || meta.mode() & 0o022 != 0 || meta.len() > max_bytes
    {
        return Err(invalid(format!(
            "unsafe unit graph input {}",
            path.display()
        )));
    }
    Ok(meta)
}

fn open_payload(data: &[u8]) -> io::Result<&[u8]> {
    if data.len() as u64 > MAX_CACHE || !data.starts_with(MAGIC) || data.len() < MAGIC.len() + 8 {
        return Err(invalid("unknown or truncated unit graph cache"));
    }
    let (payload, digest) = data.split_at(data.len() - 8);
    if checksum(payload) != u64::read(&mut &digest[..])? {
        return Err(invalid("unit graph cache checksum mismatch"));
    }
    Ok(&payload[MAGIC.len()..])
}

const fn crc_table() -> [u64; 256] {
    let mut table = [0; 256];
    let mut i = 0;
    while i < table.len() {
        let mut value = i as u64;
        let mut bit = 0;
        while bit < 8 {
            value = (value >> 1) ^ (0xc96c_5795_d787_0f42 * (value & 1));
            bit += 1;
        }
        table[i] = value;
        i += 1;
    }
    table
}

fn checksum(data: &[u8]) -> u64 {
    checksum_prefixed(None, data)
}

fn checksum_prefixed(prefix: Option<u8>, data: &[u8]) -> u64 {
    const TABLE: [u64; 256] = crc_table();
    let mut crc = u64::MAX;
    if let Some(prefix) = prefix {
        crc = (crc >> 8) ^ TABLE[usize::from(crc as u8 ^ prefix)];
    }
    for &byte in data {
        crc = (crc >> 8) ^ TABLE[usize::from(crc as u8 ^ byte)];
    }
    !crc
}

/// Produce a stable identity for a compiled graph using the same canonical
/// wire representation as the on-disk cache. This is an accidental-mismatch
/// fingerprint, not a cryptographic authentication tag.
pub(crate) fn fingerprint(graph: &Graph) -> io::Result<[u8; 32]> {
    let mut encoded = Vec::new();
    graph.write(&mut encoded)?;
    let mut digest = [0; 32];
    for lane in 0..4u8 {
        let start = usize::from(lane) * 8;
        digest[start..start + 8]
            .copy_from_slice(&checksum_prefixed(Some(lane), &encoded).to_le_bytes());
    }
    Ok(digest)
}

trait Wire: Sized {
    fn write(&self, buf: &mut Vec<u8>) -> io::Result<()>;
    fn read(buf: &mut &[u8]) -> io::Result<Self>;
}

fn take<'a>(buf: &mut &'a [u8], len: usize) -> io::Result<&'a [u8]> {
    let (head, rest) = buf
        .split_at_checked(len)
        .ok_or_else(|| invalid("truncated graph field"))?;
    *buf = rest;
    Ok(head)
}

macro_rules! fixed_wire {
    ($($ty:ty),+ $(,)?) => {$(
        impl Wire for $ty {
            fn write(&self, buf: &mut Vec<u8>) -> io::Result<()> {
                buf.extend(self.to_le_bytes());
                Ok(())
            }
            fn read(buf: &mut &[u8]) -> io::Result<Self> {
                let mut value = Self::default().to_le_bytes();
                value.copy_from_slice(take(buf, std::mem::size_of::<Self>())?);
                Ok(Self::from_le_bytes(value))
            }
        }
    )+};
}
fixed_wire!(u8, u16, u32, u64, i32, i64);

impl Wire for usize {
    fn write(&self, buf: &mut Vec<u8>) -> io::Result<()> {
        u16::try_from(*self)
            .map_err(|_| invalid("graph field exceeds 16 bits"))?
            .write(buf)
    }

    fn read(buf: &mut &[u8]) -> io::Result<Self> {
        u16::read(buf).map(Self::from)
    }
}

impl Wire for bool {
    fn write(&self, buf: &mut Vec<u8>) -> io::Result<()> {
        u8::from(*self).write(buf)
    }

    fn read(buf: &mut &[u8]) -> io::Result<Self> {
        match u8::read(buf)? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(invalid("invalid graph flag")),
        }
    }
}

impl<T: Wire> Wire for Option<T> {
    fn write(&self, buf: &mut Vec<u8>) -> io::Result<()> {
        self.is_some().write(buf)?;
        if let Some(value) = self {
            value.write(buf)?;
        }
        Ok(())
    }

    fn read(buf: &mut &[u8]) -> io::Result<Self> {
        bool::read(buf)?.then(|| T::read(buf)).transpose()
    }
}

impl<T: Wire> Wire for Box<T> {
    fn write(&self, buf: &mut Vec<u8>) -> io::Result<()> {
        (**self).write(buf)
    }

    fn read(buf: &mut &[u8]) -> io::Result<Self> {
        T::read(buf).map(Box::new)
    }
}

impl<T: Wire + Default + Copy, const N: usize> Wire for [T; N] {
    fn write(&self, buf: &mut Vec<u8>) -> io::Result<()> {
        self.iter().try_for_each(|value| value.write(buf))
    }

    fn read(buf: &mut &[u8]) -> io::Result<Self> {
        let mut result = [T::default(); N];
        for value in &mut result {
            *value = T::read(buf)?;
        }
        Ok(result)
    }
}

impl Wire for CgroupLimits {
    fn write(&self, buf: &mut Vec<u8>) -> io::Result<()> {
        self.cpu_weight().write(buf)?;
        self.io_weight().write(buf)?;
        self.memory_max().write(buf)?;
        self.memory_high().write(buf)?;
        self.memory_low().write(buf)?;
        self.memory_swap_max().write(buf)
    }

    fn read(buf: &mut &[u8]) -> io::Result<Self> {
        let cpu_weight = Option::<u32>::read(buf)?;
        let io_weight = Option::<u32>::read(buf)?;
        let memory_max = Option::<u64>::read(buf)?;
        let memory_high = Option::<u64>::read(buf)?;
        let memory_low = Option::<u64>::read(buf)?;
        let memory_swap_max = Option::<u64>::read(buf)?;
        if cpu_weight.is_some_and(|weight| !(1..=10_000).contains(&weight))
            || io_weight.is_some_and(|weight| !(1..=10_000).contains(&weight))
        {
            return Err(invalid("invalid cgroup weight in graph cache"));
        }
        let mut limits = Self::default();
        if let Some(weight) = cpu_weight {
            limits.set_cpu_weight(weight);
        }
        if let Some(weight) = io_weight {
            limits.set_io_weight(weight);
        }
        if let Some(value) = memory_max {
            limits.set_memory_max(value);
        }
        if let Some(value) = memory_high {
            limits.set_memory_high(value);
        }
        if let Some(value) = memory_low {
            limits.set_memory_low(value);
        }
        if let Some(value) = memory_swap_max {
            limits.set_memory_swap_max(value);
        }
        Ok(limits)
    }
}

impl Wire for ResourceLimits {
    fn write(&self, buf: &mut Vec<u8>) -> io::Result<()> {
        self.as_array().write(buf)
    }

    fn read(buf: &mut &[u8]) -> io::Result<Self> {
        <[Option<(u64, u64)>; 4]>::read(buf).map(Self::from_array)
    }
}

impl<A: Wire, B: Wire> Wire for (A, B) {
    fn write(&self, buf: &mut Vec<u8>) -> io::Result<()> {
        self.0.write(buf)?;
        self.1.write(buf)
    }

    fn read(buf: &mut &[u8]) -> io::Result<Self> {
        Ok((A::read(buf)?, B::read(buf)?))
    }
}

fn collection_len(buf: &mut &[u8]) -> io::Result<usize> {
    let len = usize::read(buf)?;
    if len > MAX_UNITS || len > buf.len() {
        return Err(invalid("invalid graph collection length"));
    }
    Ok(len)
}

impl<T: Wire> Wire for Vec<T> {
    fn write(&self, buf: &mut Vec<u8>) -> io::Result<()> {
        self.len().write(buf)?;
        self.iter().try_for_each(|value| value.write(buf))
    }

    fn read(buf: &mut &[u8]) -> io::Result<Self> {
        let len = collection_len(buf)?;
        let mut result = Self::with_capacity(len);
        for _ in 0..len {
            result.push(T::read(buf)?);
        }
        Ok(result)
    }
}

impl Wire for SupplementaryGroups {
    fn write(&self, buf: &mut Vec<u8>) -> io::Result<()> {
        self.len().write(buf)?;
        self.iter().try_for_each(|group| group.write(buf))
    }

    fn read(buf: &mut &[u8]) -> io::Result<Self> {
        Vec::<u32>::read(buf).map(Into::into)
    }
}

impl Wire for Adjacency {
    fn write(&self, buf: &mut Vec<u8>) -> io::Result<()> {
        self.len().write(buf)?;
        for row in self.iter() {
            row.len().write(buf)?;
            for &unit in row {
                unit.write(buf)?;
            }
        }
        Ok(())
    }

    fn read(buf: &mut &[u8]) -> io::Result<Self> {
        let rows = collection_len(buf)?;
        let mut offsets = Vec::new();
        offsets
            .try_reserve_exact(rows + 1)
            .map_err(|error| io::Error::other(format!("cannot reserve graph offsets: {error}")))?;
        let mut edges = Vec::new();
        offsets.push(0);
        for _ in 0..rows {
            let count = collection_len(buf)?;
            edges.try_reserve(count).map_err(|error| {
                io::Error::other(format!("cannot reserve graph edges: {error}"))
            })?;
            for _ in 0..count {
                edges.push(u16::read(buf)?);
            }
            offsets.push(
                u32::try_from(edges.len())
                    .map_err(|_| invalid("compiled graph exceeds offset range"))?,
            );
        }
        Adjacency::from_parts(offsets, edges)
    }
}

impl<K: Wire + Ord, V: Wire> Wire for BTreeMap<K, V> {
    fn write(&self, buf: &mut Vec<u8>) -> io::Result<()> {
        self.len().write(buf)?;
        self.iter().try_for_each(|(key, value)| {
            key.write(buf)?;
            value.write(buf)
        })
    }

    fn read(buf: &mut &[u8]) -> io::Result<Self> {
        let len = collection_len(buf)?;
        let mut result = Self::new();
        for _ in 0..len {
            if result.insert(K::read(buf)?, V::read(buf)?).is_some() {
                return Err(invalid("duplicate graph map key"));
            }
        }
        Ok(result)
    }
}

fn field(buf: &mut &[u8]) -> io::Result<Vec<u8>> {
    let len = usize::read(buf)?;
    Ok(take(buf, len)?.to_vec())
}

impl Wire for String {
    fn write(&self, buf: &mut Vec<u8>) -> io::Result<()> {
        self.len().write(buf)?;
        buf.extend(self.as_bytes());
        Ok(())
    }

    fn read(buf: &mut &[u8]) -> io::Result<Self> {
        Self::from_utf8(field(buf)?).map_err(|_| invalid("invalid graph text"))
    }
}

impl Wire for PathBuf {
    fn write(&self, buf: &mut Vec<u8>) -> io::Result<()> {
        let bytes = self.as_os_str().as_bytes();
        bytes.len().write(buf)?;
        buf.extend(bytes);
        Ok(())
    }

    fn read(buf: &mut &[u8]) -> io::Result<Self> {
        field(buf).map(|bytes| Self::from(OsString::from_vec(bytes)))
    }
}

impl Wire for CapabilitySet {
    fn write(&self, buf: &mut Vec<u8>) -> io::Result<()> {
        self.bits().write(buf)
    }

    fn read(buf: &mut &[u8]) -> io::Result<Self> {
        Ok(Self::from_bits_retain(u64::read(buf)?))
    }
}

macro_rules! wire_fields {
    ($ty:ty { $($field:ident),+ $(,)? }) => {
        impl Wire for $ty {
            fn write(&self, buf: &mut Vec<u8>) -> io::Result<()> {
                $(self.$field.write(buf)?;)+
                Ok(())
            }
            fn read(buf: &mut &[u8]) -> io::Result<Self> {
                Ok(Self { $($field: Wire::read(buf)?,)+ })
            }
        }
    };
}

macro_rules! wire_tags {
    ($ty:ty { $($variant:ident $(($value:ident: $inner:ty))? = $tag:literal),+ $(,)? }) => {
        impl Wire for $ty {
            fn write(&self, buf: &mut Vec<u8>) -> io::Result<()> {
                match self {
                    $(Self::$variant $(($value))? => {
                        ($tag as u8).write(buf)?;
                        $($value.write(buf)?;)?
                    })+
                }
                Ok(())
            }
            fn read(buf: &mut &[u8]) -> io::Result<Self> {
                match u8::read(buf)? {
                    $($tag => Ok(Self::$variant $((<$inner>::read(buf)?))?),)+
                    _ => Err(invalid("unknown graph tag")),
                }
            }
        }
    };
}

wire_tags!(Kind {
    Simple = 0, Oneshot = 1, Notify = 2, Target = 3, Timer = 4, Path = 5,
    Socket = 6, Mount = 7, Automount = 8, Swap = 9, Forking = 10, Crypt = 11,
    Exec = 12,
});
wire_tags!(Trigger {
    Timer(timer: TimerSpec) = 0, Path(paths: Vec<PathSpec>) = 1,
    Socket(socket: SocketSpec) = 2, Automount(automount: AutomountSpec) = 3,
});
wire_tags!(Restart {
    Never = 0, Failure = 1, Always = 2, Success = 3, Abnormal = 4, Abort = 5, Watchdog = 6,
});
// Extends the old Console boolean byte. Existing caches and running
// graphs retain their encoding and older readers reject the new tag.
wire_tags!(ServiceOutput { Capture = 0, Console = 1, Discard = 2 });
wire_fields!(Calendar {
    year,
    weekdays,
    months,
    days,
    last_day,
    hours,
    minutes,
    seconds,
    nanosecond
});
wire_tags!(PathMode { Exists = 0, Changed = 1, DirectoryNotEmpty = 2, Modified = 3, ExistsGlob = 4 });
wire_tags!(seccomp::Profile { Hardened = 0 });
wire_tags!(ListenAddress { Unix(name: String) = 0, Inet(address: SocketAddr) = 1 });
wire_fields!(Sources {
    files,
    fstab,
    crypttab,
    passwd,
    group
});
wire_fields!(Stamp {
    path,
    dev,
    ino,
    size,
    uid,
    mode,
    ctime,
    ctime_nsec,
    mtime,
    mtime_nsec
});
wire_fields!(MountSpec {
    what,
    where_,
    filesystem,
    options
});
wire_fields!(SwapSpec {
    path,
    priority,
    zram_bytes
});
wire_fields!(Activation { unit, trigger });
wire_fields!(AutomountSpec { path, idle_secs });
wire_fields!(SocketSpec {
    address,
    stream,
    accept,
    mode,
    backlog
});
wire_fields!(TimerSpec {
    boot_ms,
    active_ms,
    interval_ms,
    calendar,
    persistent
});
wire_fields!(PathSpec { path, mode });
wire_fields!(CapabilityPolicy { bounding, ambient });
wire_fields!(MountNamespace {
    private_tmp,
    read_only
});
wire_fields!(EnvironmentFile { path, optional });
wire_fields!(PathCondition { path, negate });
wire_fields!(CryptSpec {
    name,
    device,
    key,
    read_only
});
wire_fields!(Unit {
    name,
    description,
    kind,
    activation,
    mount,
    swap,
    crypt,
    command,
    start_pre,
    start_post,
    stop_command,
    stop_post,
    reload_command,
    directory,
    pid_file,
    env,
    environment_files,
    path_conditions,
    uid,
    gid,
    supplementary_groups,
    cpu_affinity,
    no_new_privileges,
    seccomp_profile,
    mount_namespace,
    capabilities,
    output,
    restart,
    remain_after_exit,
    restart_delay_ms,
    restart_limit_burst,
    restart_reset_ms,
    restart_max_delay_ms,
    start_ms,
    stop_ms,
    watchdog_ms,
    cost_ms,
    storage_startup,
    pids_max,
    cgroup_limits,
    delegate,
    resource_limits,
    requires,
    wants,
    after,
    before,
    source,
});

impl Wire for SocketAddr {
    fn write(&self, buf: &mut Vec<u8>) -> io::Result<()> {
        match self {
            Self::V4(address) => {
                4u8.write(buf)?;
                buf.extend(address.ip().octets());
                address.port().write(buf)
            }
            Self::V6(address) => {
                6u8.write(buf)?;
                buf.extend(address.ip().octets());
                address.port().write(buf)?;
                address.flowinfo().write(buf)?;
                address.scope_id().write(buf)
            }
        }
    }

    fn read(buf: &mut &[u8]) -> io::Result<Self> {
        match u8::read(buf)? {
            4 => Ok(
                SocketAddrV4::new(Ipv4Addr::from(<[u8; 4]>::read(buf)?), u16::read(buf)?).into(),
            ),
            6 => Ok(SocketAddrV6::new(
                Ipv6Addr::from(<[u8; 16]>::read(buf)?),
                u16::read(buf)?,
                u32::read(buf)?,
                u32::read(buf)?,
            )
            .into()),
            _ => Err(invalid("invalid cached socket address family")),
        }
    }
}

impl Wire for Graph {
    fn write(&self, buf: &mut Vec<u8>) -> io::Result<()> {
        self.units.write(buf)?;
        self.requires.write(buf)?;
        self.wants.write(buf)?;
        self.prerequisites.write(buf)?;
        self.dependents.write(buf)?;
        self.triggers.len().write(buf)?;
        for &(source, target) in &self.triggers {
            usize::from(source).write(buf)?;
            target.write(buf)?;
        }
        self.topo.write(buf)
    }

    fn read(buf: &mut &[u8]) -> io::Result<Self> {
        let units = Vec::read(buf)?;
        let requires = Adjacency::read(buf)?;
        let wants = Adjacency::read(buf)?;
        let prerequisites = Adjacency::read(buf)?;
        let dependents = Adjacency::read(buf)?;
        let trigger_count = collection_len(buf)?;
        if trigger_count > units.len() {
            return Err(invalid("too many cached graph triggers"));
        }
        let mut triggers = Vec::new();
        triggers
            .try_reserve_exact(trigger_count)
            .map_err(|error| io::Error::other(format!("cannot reserve graph triggers: {error}")))?;
        for _ in 0..trigger_count {
            let source = usize::read(buf)?;
            let target = u16::read(buf)?;
            let source = u16::try_from(source).map_err(|_| invalid("invalid cached trigger"))?;
            triggers.push((source, target));
        }
        triggers.sort_unstable_by_key(|&(source, _)| source);
        if triggers.windows(2).any(|pair| pair[0].0 == pair[1].0) {
            return Err(invalid("duplicate cached graph trigger"));
        }
        let mut triggered_by = triggers
            .iter()
            .map(|&(source, target)| (target, source))
            .collect::<Vec<_>>();
        triggered_by.sort_unstable();
        let mut graph = Self {
            units,
            requires,
            wants,
            prerequisites,
            dependents,
            triggers,
            topo: Vec::read(buf)?,
            required_by: Adjacency::default(),
            triggered_by,
            rank: Vec::new(),
        };
        graph.check_compiled_edges()?;
        let n = graph.units.len();
        graph.required_by = Adjacency::reverse(n, &graph.requires)?;
        graph.rank = vec![0; n];
        graph.update_ranks()?;
        Ok(graph)
    }
}

impl Graph {
    fn check_compiled_edges(&self) -> io::Result<()> {
        let n = self.units.len();
        if n == 0
            || n > MAX_UNITS
            || self.units.iter().any(|unit| {
                !valid_name(&unit.name)
                    || unit.before.len() > MAX_EDGES_PER_UNIT
                    || unit.before.iter().any(|name| !valid_name(name))
                    || unit.stop_command.len() > 16
                    || unit
                        .stop_command
                        .iter()
                        .any(|command| command.is_empty() || !Path::new(&command[0]).is_absolute())
                    || unit.remain_after_exit && unit.kind != Kind::Oneshot
                    || unit.after.len() > MAX_EDGES_PER_UNIT
                    || unit.after.iter().any(|name| !valid_name(name))
                    || unit.uid.is_some() && unit.gid.is_none()
                    || unit.uid.is_some_and(|id| id != 0) && unit.gid == Some(0)
                    || unit.uid.is_some_and(|id| id != 0) && unit.supplementary_groups.contains(&0)
                    || unit.restart_limit_burst > 64
                    || unit.restart_reset_ms == 0
                    || unit.restart_reset_ms > 900_000
                    || unit.restart_max_delay_ms == 0
                    || unit.restart_max_delay_ms > 900_000
                    || unit.supplementary_groups.len() > MAX_SUPPLEMENTARY_GROUPS
                    || unit
                        .supplementary_groups
                        .windows(2)
                        .any(|groups| groups[0] >= groups[1])
                    || unit.environment_files.len() > MAX_ENVIRONMENT_FILES
                    || unit.path_conditions.len() > MAX_PATH_CONDITIONS
                    || (!unit.environment_files.is_empty() || !unit.path_conditions.is_empty())
                        && !unit.kind.is_service()
                    || unit.output == ServiceOutput::Discard && !unit.kind.is_service()
                    || unit
                        .environment_files
                        .iter()
                        .any(|entry| !entry.path.is_absolute())
                    || unit
                        .path_conditions
                        .iter()
                        .any(|condition| !condition.path.is_absolute())
            })
            || self
                .units
                .windows(2)
                .any(|units| units[0].name >= units[1].name)
            || [
                self.requires.len(),
                self.wants.len(),
                self.prerequisites.len(),
                self.dependents.len(),
                self.topo.len(),
            ]
            .iter()
            .any(|&len| len != n)
        {
            return Err(invalid("invalid compiled unit graph shape"));
        }
        // The 4096-unit graph bound leaves room for both the sentinel and
        // every topological position in a compact slot.
        let sentinel = n as u16;
        let mut positions = vec![sentinel; n];
        for (position, &compact_unit) in self.topo.iter().enumerate() {
            let unit = usize::from(compact_unit);
            let slot = positions
                .get_mut(unit)
                .ok_or_else(|| invalid("unknown cached unit index"))?;
            if *slot != sentinel {
                return Err(invalid("duplicate cached unit index"));
            }
            *slot = position as u16;
        }
        let mut seen = vec![sentinel; n];
        for id in 0..n {
            let compact_id = id as u16;
            let order = &self.prerequisites[id];
            if order.windows(2).any(|pair| pair[0] >= pair[1])
                || order.iter().any(|&dep| {
                    let dep = usize::from(dep);
                    dep >= n || positions[dep] >= positions[id]
                })
            {
                return Err(invalid("invalid cached dependency order"));
            }
            for list in [&self.requires[id], &self.wants[id]] {
                if list.windows(2).any(|pair| pair[0] >= pair[1])
                    || list.iter().any(|dep| order.binary_search(dep).is_err())
                {
                    return Err(invalid("invalid cached dependency edges"));
                }
            }
            for &dep in &self.dependents[id] {
                let dep = usize::from(dep);
                if dep >= n
                    || seen[dep] == compact_id
                    || self.prerequisites[dep].binary_search(&compact_id).is_err()
                {
                    return Err(invalid("invalid cached reverse edge"));
                }
                seen[dep] = compact_id;
            }
        }
        for (id, unit) in self.units.iter().enumerate() {
            let compact_id = id as u16;
            for name in &unit.after {
                if let Ok(predecessor) = self
                    .units
                    .binary_search_by(|candidate| candidate.name.cmp(name))
                    && self.prerequisites[id]
                        .binary_search(&(predecessor as u16))
                        .is_err()
                {
                    return Err(invalid("cached After ordering edge is missing"));
                }
            }
            for name in &unit.before {
                if let Ok(successor) = self
                    .units
                    .binary_search_by(|candidate| candidate.name.cmp(name))
                    && self.prerequisites[successor]
                        .binary_search(&compact_id)
                        .is_err()
                {
                    return Err(invalid("cached Before ordering edge is missing"));
                }
            }
        }
        if self.prerequisites.edge_count() != self.dependents.edge_count()
            || self.triggers.iter().any(|&(compact_source, target)| {
                let source = usize::from(compact_source);
                usize::from(target) >= n
                    || self
                        .units
                        .get(source)
                        .and_then(|unit| unit.activation.as_ref())
                        .is_none_or(|activation| {
                            activation.unit != self.units[usize::from(target)].name
                        })
            })
            || self
                .units
                .iter()
                .filter(|unit| unit.activation.is_some())
                .count()
                != self.triggers.len()
        {
            return Err(invalid("invalid cached graph links"));
        }
        Ok(())
    }
}

pub(crate) fn encode_running(
    graph: &Graph,
    boot: &String,
    wants: &Vec<String>,
) -> io::Result<Vec<u8>> {
    let mut bytes = MAGIC.to_vec();
    boot.write(&mut bytes)?;
    wants.write(&mut bytes)?;
    graph.write(&mut bytes)?;
    if bytes.len() as u64 > MAX_CACHE {
        return Err(invalid("running graph exceeds handoff limit"));
    }
    Ok(bytes)
}

pub(crate) fn decode_running(mut bytes: &[u8]) -> io::Result<(Graph, String, Vec<String>)> {
    if bytes.len() as u64 > MAX_CACHE || take(&mut bytes, MAGIC.len())? != MAGIC {
        return Err(invalid("invalid running graph header"));
    }
    let boot = String::read(&mut bytes)?;
    let wants = Vec::<String>::read(&mut bytes)?;
    let graph = Graph::read(&mut bytes)?;
    if !bytes.is_empty() {
        return Err(invalid("trailing running graph data"));
    }
    Ok((graph, boot, wants))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt, symlink};

    #[test]
    fn service_output_preserves_legacy_console_bytes_and_round_trips_discard() {
        for (old_console, mode) in [
            (false, ServiceOutput::Capture),
            (true, ServiceOutput::Console),
        ] {
            let mut encoded = Vec::new();
            old_console.write(&mut encoded).unwrap();
            assert_eq!(ServiceOutput::read(&mut encoded.as_slice()).unwrap(), mode);
            let mut updated = Vec::new();
            mode.write(&mut updated).unwrap();
            assert_eq!(updated, encoded);
        }
        assert!(ServiceOutput::read(&mut &[3][..]).is_err());
        let mut encoded = Vec::new();
        ServiceOutput::Discard.write(&mut encoded).unwrap();
        assert_eq!(
            ServiceOutput::read(&mut encoded.as_slice()).unwrap(),
            ServiceOutput::Discard
        );
    }

    #[test]
    fn compact_resource_limits_preserve_graph_cache_wire_bytes() {
        let mut compact_cgroup = CgroupLimits::default();
        compact_cgroup.set_cpu_weight(250);
        compact_cgroup.set_io_weight(9_999);
        compact_cgroup.set_memory_max(64 * 1024 * 1024);
        compact_cgroup.set_memory_high(48 * 1024 * 1024);
        compact_cgroup.set_memory_low(4 * 1024 * 1024);
        compact_cgroup.set_memory_swap_max(0);

        let mut expected = Vec::new();
        Some(250u32).write(&mut expected).unwrap();
        Some(9_999u32).write(&mut expected).unwrap();
        Some(64 * 1024 * 1024u64).write(&mut expected).unwrap();
        Some(48 * 1024 * 1024u64).write(&mut expected).unwrap();
        Some(4 * 1024 * 1024u64).write(&mut expected).unwrap();
        Some(0u64).write(&mut expected).unwrap();
        let mut actual = Vec::new();
        compact_cgroup.write(&mut actual).unwrap();
        assert_eq!(actual, expected);

        let legacy_resources = [
            Some((32, 48)),
            Some((0, 0)),
            None,
            Some((u64::MAX, u64::MAX)),
        ];
        let compact_resources = ResourceLimits::from_array(legacy_resources);
        expected.clear();
        legacy_resources.write(&mut expected).unwrap();
        actual.clear();
        compact_resources.write(&mut actual).unwrap();
        assert_eq!(actual, expected);
        assert_eq!(compact_resources.as_array(), legacy_resources);
        assert_eq!(compact_resources.get(4), None);
    }

    struct Tree {
        root: PathBuf,
        dirs: [PathBuf; 2],
        owner: u32,
    }

    impl Tree {
        fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("rynit-graph-{}-{name}", std::process::id()));
            fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
            let dirs = [root.join("package"), root.join("local")];
            for dir in &dirs {
                fs::create_dir(dir).unwrap();
            }
            Self {
                root,
                dirs,
                owner: rustix::process::geteuid().as_raw(),
            }
        }

        fn cache(&self) -> PathBuf {
            self.root.join("graph.cache")
        }

        fn unit(&self, name: &str, text: &str) {
            fs::write(self.dirs[0].join(name), text).unwrap();
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn direct_stamp_comparison_checks_path_metadata_and_safety() {
        let tree = Tree::new("stamp-comparison");
        let path = tree.dirs[0].join("default.target");
        tree.unit("default.target", "[Unit]\nDescription=initial\n");
        let owned = Stamp::inspect(&path, tree.owner).unwrap();
        let mut encoded = Vec::new();
        owned.write(&mut encoded).unwrap();
        for end in 0..encoded.len() {
            assert!(BorrowedStamp::read(&mut &encoded[..end]).is_err());
        }
        let mut input = encoded.as_slice();
        let stamp = BorrowedStamp::read(&mut input).unwrap();
        assert!(input.is_empty());
        assert!(stamp.matches(&path, tree.owner, MAX_FILE_BYTES).unwrap());
        let equivalent = tree.dirs[0].join(".").join("default.target");
        assert!(
            stamp
                .matches(&equivalent, tree.owner, MAX_FILE_BYTES)
                .unwrap()
        );
        let meta = trusted_metadata(&path, tree.owner, MAX_FILE_BYTES).unwrap();
        // The first two bytes encode the path length. Every remaining byte
        // represents the path or a metadata field and must affect validation.
        for offset in 2..encoded.len() {
            let mut modified = encoded.clone();
            modified[offset] ^= 1;
            let changed = BorrowedStamp::read(&mut modified.as_slice()).unwrap();
            assert!(!changed.matches_metadata(&path, &meta), "byte {offset}");
        }

        let alias = tree.dirs[0].join("alias.target");
        fs::hard_link(&path, &alias).unwrap();
        assert!(!stamp.matches(&alias, tree.owner, MAX_FILE_BYTES).unwrap());
        assert!(stamp.matches(&path, tree.owner, 1).is_err());
        fs::write(&path, "[Unit]\nDescription=changed content\n").unwrap();
        assert!(!stamp.matches(&path, tree.owner, MAX_FILE_BYTES).unwrap());
        fs::set_permissions(&path, fs::Permissions::from_mode(0o666)).unwrap();
        assert!(stamp.matches(&path, tree.owner, MAX_FILE_BYTES).is_err());
    }

    #[test]
    fn graph_fingerprint_is_stable_and_tracks_compiled_changes() {
        let tree = Tree::new("fingerprint");
        tree.unit("default.target", "[Unit]\nDescription=Default\n");
        let graph = Graph::load(&tree.dirs, tree.owner).unwrap();
        let digest = fingerprint(&graph).unwrap();
        assert_eq!(digest, fingerprint(&graph).unwrap());

        let mut changed = graph;
        changed.units[0].description.push_str(" changed");
        assert_ne!(digest, fingerprint(&changed).unwrap());
    }

    #[test]
    fn prefixed_checksum_matches_the_previous_wire_encoding() {
        let data = [0, 1, 0x7f, 0x80, 0xff, b'R', b'Y', b'N'];
        for prefix in 0..=u8::MAX {
            let mut encoded = Vec::with_capacity(data.len() + 1);
            encoded.push(prefix);
            encoded.extend_from_slice(&data);
            assert_eq!(checksum_prefixed(Some(prefix), &data), checksum(&encoded));
        }
        assert_eq!(checksum_prefixed(None, &data), checksum(&data));
    }

    #[test]
    fn named_credentials_resolve_before_graph_cache_round_trip() {
        let mut accounts = AccountResolver {
            users: Some(
                parse_passwd("worker:x:1234:1234:Worker:/var/lib/worker:/usr/bin/nologin\n")
                    .unwrap(),
            ),
            groups: Some(parse_group("workers:x:1234:worker\nlogs:x:2345:worker\n").unwrap()),
        };
        let worker = Unit::parse_with_accounts(
            "worker.service",
            "[Service]\nExecStart=/usr/bin/true\nUser=worker\nGroup=workers\nSupplementaryGroups=logs\n",
            PathBuf::new(),
            &mut accounts,
        )
        .unwrap();
        let target = Unit::parse(
            "default.target",
            "[Unit]\nRequires=worker.service\n",
            PathBuf::new(),
        )
        .unwrap();
        let graph = Graph::compile(vec![target, worker]).unwrap();
        let mut encoded = Vec::new();
        graph.write(&mut encoded).unwrap();
        let mut input = encoded.as_slice();
        let decoded = Graph::read(&mut input).unwrap();
        assert!(input.is_empty());
        let worker = decoded
            .units
            .iter()
            .find(|unit| unit.name == "worker.service")
            .unwrap();
        assert_eq!(worker.uid, Some(1234));
        assert_eq!(worker.gid, Some(1234));
        assert_eq!(worker.supplementary_groups.as_slice(), &[1234, 2345]);
    }

    #[test]
    fn account_database_metadata_invalidates_cached_sources() {
        let tree = Tree::new("account-sources");
        let passwd = tree.root.join("passwd");
        fs::write(
            &passwd,
            "worker:x:1234:1234:Worker:/home/worker:/usr/bin/nologin\n",
        )
        .unwrap();
        let before = Stamp::inspect_account(&passwd, tree.owner).unwrap();
        fs::write(
            &passwd,
            "worker:x:1235:1234:Worker:/home/worker:/usr/bin/nologin\n",
        )
        .unwrap();
        let after = Stamp::inspect_account(&passwd, tree.owner).unwrap();
        assert!(before != after);
    }

    #[test]
    fn cache_decoder_rejects_invalid_cached_credentials() {
        let mut graph = Graph::compile(vec![
            Unit::parse(
                "worker.service",
                "[Service]\nExecStart=/usr/bin/true\n",
                PathBuf::new(),
            )
            .unwrap(),
        ])
        .unwrap();

        for (uid, gid, groups) in [
            (None, None, vec![2, 1]),
            (Some(1000), Some(1000), vec![0]),
            (None, None, (1..=33).collect()),
        ] {
            graph.units[0].uid = uid;
            graph.units[0].gid = gid;
            graph.units[0].supplementary_groups = groups.into();
            let mut encoded = Vec::new();
            graph.write(&mut encoded).unwrap();
            assert!(Graph::read(&mut encoded.as_slice()).is_err());
        }

        graph.units[0].supplementary_groups = SupplementaryGroups::default();
        graph.units[0].uid = Some(1000);
        graph.units[0].gid = None;
        let mut encoded = Vec::new();
        graph.write(&mut encoded).unwrap();
        assert!(Graph::read(&mut encoded.as_slice()).is_err());
    }

    #[test]
    fn shared_supplementary_groups_keep_the_legacy_wire_bytes() {
        let groups: SupplementaryGroups = vec![1234, 2345].into();
        let mut encoded = Vec::new();
        groups.write(&mut encoded).unwrap();
        assert_eq!(encoded, [2, 0, 0xd2, 0x04, 0, 0, 0x29, 0x09, 0, 0]);

        let decoded = SupplementaryGroups::read(&mut encoded.as_slice()).unwrap();
        assert_eq!(decoded.as_slice(), &[1234, 2345]);

        let mut empty = Vec::new();
        SupplementaryGroups::default().write(&mut empty).unwrap();
        assert_eq!(empty, [0, 0]);
    }

    #[test]
    fn cache_round_trips_launch_policy_activation_and_native_fstab() {
        let tree = Tree::new("roundtrip");
        tree.unit("default.target", "[Unit]\nRequires=worker.service local-fs.service simple.service exec.service\nWants=worker.timer worker.path media.automount\n");
        tree.unit(
            "simple.service",
            "[Service]\nType=simple\nExecStart=/usr/bin/true\n",
        );
        tree.unit(
            "exec.service",
            "[Service]\nType=exec\nExecStart=/usr/bin/true\n",
        );
        tree.unit("worker.service", concat!(
            "[Unit]\nConditionPathExists=/run/ready\nConditionPathExists=!/run/disabled\nBefore=local-fs.service\n",
            "[Service]\nType=notify\nExecStart=/usr/bin/true world\nExecStartPre=/usr/bin/echo prepare\nExecStartPost=/usr/bin/echo started\nExecReload=/usr/bin/echo reload\nExecStopPost=/usr/bin/echo cleanup\nUser=123\nGroup=345\nDelegate=yes\n",
            "SupplementaryGroups=25 31\nCPUAffinity=0,3-5\nWorkingDirectory=/tmp\nEnvironment=KEY=VALUE\nEnvironmentFile=-/etc/default/worker\n",
            "LimitNOFILE=123:456\nCPUWeight=100\nIOWeight=20\nMemoryMax=2M\n",
            "CapabilityBoundingSet=CAP_CHOWN\nAmbientCapabilities=CAP_CHOWN\nSeccompProfile=hardened\n",
            "PrivateTmp=yes\nReadOnlyPaths=/usr /etc\n",
            "WatchdogSec=5s\nRestart=on-failure\nRestartSec=250ms\n",
            "RestartLimitBurst=12\nRestartResetSec=45s\nRestartMaxDelaySec=3s\n",
        ));
        for (name, policy) in [
            ("none", "no"),
            ("failure", "on-failure"),
            ("always", "always"),
            ("success", "on-success"),
            ("abnormal", "on-abnormal"),
            ("abort", "on-abort"),
            ("watchdog", "on-watchdog"),
        ] {
            tree.unit(
                &format!("restart-{name}.service"),
                &format!("[Service]\nExecStart=/usr/bin/true\nRestart={policy}\n"),
            );
        }
        tree.unit(
            "worker.timer",
            "[Timer]\nOnCalendar=weekly\nOnCalendar=hourly\nOnCalendar=*-*-* *:*:*.375\nOnCalendar=*-02-last 00:00:00\nPersistent=yes\n",
        );
        tree.unit(
            "worker.path",
            "[Path]\nPathChanged=/run/work\nPathExists=/run/ready\nPathModified=/run/live\nPathExistsGlob=/run/jobs/*.ready\n",
        );
        tree.unit("worker.socket", "[Socket]\nListenStream=unix:work\n");
        tree.unit(
            "worker-accept.socket",
            "[Socket]\nListenStream=unix:accept\nAccept=yes\n",
        );
        tree.unit(
            "worker-accept.service",
            "[Service]\nType=exec\nExecStart=/bin/cat\nCaptureOutput=no\n",
        );
        tree.unit(
            "extra.socket",
            "[Socket]\nService=worker.service\nListenDatagram=[::1]:1234\n",
        );
        tree.unit(
            "media.mount",
            "[Mount]\nWhat=tmpfs\nWhere=/tmp/media\nType=tmpfs\n",
        );
        tree.unit("media.automount", "[Automount]\nWhere=/tmp/media\n");
        tree.unit(
            "local-fs.service",
            "[Service]\nType=oneshot\nExecStart=/usr/bin/mount -a\n",
        );
        tree.unit(
            "retained.service",
            "[Service]\nType=oneshot\nExecStart=/usr/bin/true\nExecStop=/usr/bin/echo stopping\nRemainAfterExit=yes\n",
        );
        let fstab = tree.root.join("fstab");
        fs::write(
            &fstab,
            "tmpfs /tmp/cache-fstab tmpfs nodev 0 0\n/tmp/file none swap noauto,pri=30 0 0\n",
        )
        .unwrap();

        let cache = tree.cache();
        let storage = StorageSources {
            fstab: Some(&fstab),
            crypttab: None,
        };
        let count = compile(&tree.dirs, tree.owner, storage, &cache).unwrap();
        let expected = Graph::load_with_fstab(&tree.dirs, tree.owner, Some(&fstab)).unwrap();
        assert_eq!(count, expected.units.len());
        assert!(
            expected
                .units
                .iter()
                .find(|unit| unit.name == "worker.service")
                .unwrap()
                .delegate
        );
        let worker = expected
            .units
            .iter()
            .find(|unit| unit.name == "worker.service")
            .unwrap();
        assert_eq!(worker.restart_limit_burst, 12);
        assert_eq!(worker.restart_reset_ms, 45_000);
        assert_eq!(worker.restart_max_delay_ms, 3_000);
        assert_eq!(
            load(&tree.dirs, tree.owner, storage, &cache).unwrap(),
            expected
        );
        assert_eq!(
            expected.units[expected.lookup("worker-accept.service").unwrap()].output,
            ServiceOutput::Discard
        );
        assert_eq!(
            expected
                .units
                .iter()
                .find(|unit| unit.name == "worker.service")
                .unwrap()
                .stop_post,
            [vec!["/usr/bin/echo".to_owned(), "cleanup".to_owned()]]
        );
        assert_eq!(
            expected
                .units
                .iter()
                .find(|unit| unit.name == "worker.service")
                .unwrap()
                .start_post,
            [vec!["/usr/bin/echo".to_owned(), "started".to_owned()]]
        );
        let retained = expected
            .units
            .iter()
            .find(|unit| unit.name == "retained.service")
            .unwrap();
        assert!(retained.remain_after_exit);
        assert_eq!(
            retained.stop_command,
            [vec!["/usr/bin/echo".to_owned(), "stopping".to_owned()]]
        );
        assert_eq!(
            expected
                .units
                .iter()
                .find(|unit| unit.name == "worker.service")
                .unwrap()
                .restart_delay_ms,
            250
        );
        assert!(load(&tree.dirs, tree.owner, StorageSources::default(), &cache).is_err());
        fs::write(&fstab, "tmpfs /tmp/cache-fstab tmpfs nosuid 0 0\n").unwrap();
        assert!(load(&tree.dirs, tree.owner, storage, &cache).is_err());
    }

    #[test]
    fn cache_rejects_missing_compiled_before_edge() {
        let early =
            Unit::parse("early.target", "[Unit]\nBefore=late.target", PathBuf::new()).unwrap();
        let late = Unit::parse("late.target", "[Unit]\nDescription=late", PathBuf::new()).unwrap();
        let mut graph = Graph::compile(vec![early, late]).unwrap();
        let early_id = graph.lookup("early.target").unwrap();
        let late_id = graph.lookup("late.target").unwrap();
        graph.prerequisites.clear_row(late_id).unwrap();
        graph.dependents.clear_row(early_id).unwrap();

        let mut encoded = Vec::new();
        graph.write(&mut encoded).unwrap();
        assert!(Graph::read(&mut encoded.as_slice()).is_err());
    }

    #[test]
    fn cache_detects_precedence_permission_changes_and_corruption() {
        let tree = Tree::new("freshness");
        let cache = tree.cache();
        tree.unit("default.target", "[Unit]\nRequires=worker.service\n");
        tree.unit("worker.service", "[Service]\nExecStart=/bin/true\n");
        compile(&tree.dirs, tree.owner, StorageSources::default(), &cache).unwrap();

        let unit = tree.dirs[1].join("worker.service");
        fs::write(&unit, "[Service]\nExecStart=/bin/false\n").unwrap();
        assert!(load(&tree.dirs, tree.owner, StorageSources::default(), &cache).is_err());
        compile(&tree.dirs, tree.owner, StorageSources::default(), &cache).unwrap();
        tree.unit("worker.service", "ignored lower-precedence definition");
        let loaded = load(&tree.dirs, tree.owner, StorageSources::default(), &cache).unwrap();
        assert_eq!(loaded.units[1].command, ["/bin/false"]);
        let good = fs::read(&cache).unwrap();

        fs::set_permissions(&unit, fs::Permissions::from_mode(0o666)).unwrap();
        assert!(load(&tree.dirs, tree.owner, StorageSources::default(), &cache).is_err());
        assert!(compile(&tree.dirs, tree.owner, StorageSources::default(), &cache).is_err());
        assert_eq!(fs::read(&cache).unwrap(), good);
        fs::remove_file(&unit).unwrap();
        symlink(tree.dirs[0].join("worker.service"), &unit).unwrap();
        assert!(load(&tree.dirs, tree.owner, StorageSources::default(), &cache).is_err());
        fs::remove_file(&unit).unwrap();
        assert!(load(&tree.dirs, tree.owner, StorageSources::default(), &cache).is_err());

        assert_eq!(checksum(b"123456789"), 0x995d_c9bb_df19_39fa);
        for end in [0, MAGIC.len(), good.len() - 1] {
            assert!(open_payload(&good[..end]).is_err());
        }
        let mut damaged = good;
        damaged[20] ^= 1;
        assert!(open_payload(&damaged).is_err());
    }

    #[test]
    fn cache_rejects_previous_schema_before_decoding_service_kinds() {
        let tree = Tree::new("old-schema");
        tree.unit("default.target", "[Unit]\nRequires=worker.service\n");
        tree.unit(
            "worker.service",
            "[Service]\nType=exec\nExecStart=/usr/bin/true\n",
        );
        let cache = tree.cache();
        let storage = StorageSources::default();
        compile(&tree.dirs, tree.owner, storage, &cache).unwrap();
        let mut old = fs::read(&cache).unwrap();
        old[..8].copy_from_slice(b"RYNGRPH\x1c");
        fs::write(&cache, old).unwrap();
        assert!(load(&tree.dirs, tree.owner, storage, &cache).is_err());
    }

    #[test]
    fn cache_decoder_rejects_bad_indexes_and_cycles() {
        let tree = Tree::new("edges");
        tree.unit("default.target", "[Unit]\nRequires=worker.service\n");
        tree.unit("worker.service", "[Service]\nExecStart=/bin/true\n");
        let mut graph = Graph::load(&tree.dirs, tree.owner).unwrap();

        graph.topo = vec![0, 1];
        let mut bytes = Vec::new();
        graph.write(&mut bytes).unwrap();
        assert!(Graph::read(&mut bytes.as_slice()).is_err());

        graph.topo = vec![1, 0];
        graph.dependents.insert_sorted_row(1, 4096, false).unwrap();
        bytes.clear();
        graph.write(&mut bytes).unwrap();
        assert!(Graph::read(&mut bytes.as_slice()).is_err());
    }

    #[test]
    fn cache_tracks_crypttab_provenance_and_round_trips_a_mapping() {
        let tree = Tree::new("crypttab");
        tree.unit(
            "local-fs.service",
            "[Service]\nType=oneshot\nExecStart=/usr/bin/mount -a\n",
        );
        let fstab = tree.root.join("fstab");
        let crypttab = tree.root.join("crypttab");
        fs::write(&fstab, "/dev/mapper/data /mnt/data ext4 defaults 0 0\n").unwrap();
        fs::write(&crypttab, "data /dev/vdb /etc/keys/data luks,noauto\n").unwrap();
        let storage = StorageSources {
            fstab: Some(&fstab),
            crypttab: Some(&crypttab),
        };
        let cache = tree.cache();
        compile(&tree.dirs, tree.owner, storage, &cache).unwrap();
        let graph = Graph::load_with_storage(&tree.dirs, tree.owner, storage).unwrap();
        assert_eq!(
            load(&tree.dirs, tree.owner, storage, &cache).unwrap(),
            graph
        );
        fs::write(
            &crypttab,
            "data /dev/vdb /etc/keys/data luks,noauto,readonly\n",
        )
        .unwrap();
        assert!(load(&tree.dirs, tree.owner, storage, &cache).is_err());
    }
}
