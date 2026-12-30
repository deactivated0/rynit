pub use crate::calendar::Calendar;
use crate::capabilities::{self, CapabilityPolicy};
use crate::crypttab::CryptSpec;
use crate::mount_config::MountSpec;
use crate::seccomp;
use rustix::thread::CapabilitySet;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::net::SocketAddr;
use std::ops::{Deref, Index};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

#[path = "graph_cache.rs"]
pub mod cache;

const MAX_UNITS: usize = 4096;
// Graph cardinality also bounds every deduplicated per-unit prerequisite count.
const _: () = assert!(MAX_UNITS <= u16::MAX as usize);
const _: () = assert!(MAX_UNITS * MAX_UNITS <= u32::MAX as usize);
const MAX_FILE_BYTES: u64 = 16 * 1024;
const MAX_EDGES_PER_UNIT: usize = 128;
const MAX_READ_ONLY_PATHS: usize = 16;
pub(crate) const MAX_HOOK_COMMANDS: usize = 16;
pub const MAX_SERVICE_SOCKETS: usize = 16;
const _: () = assert!(MAX_SERVICE_SOCKETS <= u8::MAX as usize);
pub const MAX_SUPPLEMENTARY_GROUPS: usize = 32;
const MAX_ACCOUNT_FILE_BYTES: u64 = 1024 * 1024;

fn try_vec_with_capacity<T>(capacity: usize) -> io::Result<Vec<T>> {
    let mut values = Vec::new();
    values
        .try_reserve_exact(capacity)
        .map_err(io::Error::other)?;
    Ok(values)
}

fn first_duplicate_unit<T: PartialEq>(entries: &[(T, usize)]) -> Option<usize> {
    entries
        .windows(2)
        .filter(|pair| pair[0].0 == pair[1].0)
        .map(|pair| pair[1].1)
        .min()
}

fn sort_unit_index<T: Ord>(entries: &mut [(T, usize)]) {
    entries.sort_unstable_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)));
}

#[inline]
fn compact_unit_id(id: usize) -> u16 {
    debug_assert!(id < MAX_UNITS);
    id as u16
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct UserRecord {
    name: String,
    uid: u32,
    gid: u32,
}

#[derive(Default)]
struct UserDatabase {
    by_name: BTreeMap<String, UserRecord>,
    by_id: BTreeMap<u32, Vec<UserRecord>>,
}

#[derive(Default)]
struct GroupDatabase {
    by_name: BTreeMap<String, u32>,
    by_user: BTreeMap<String, BTreeSet<u32>>,
}

#[derive(Default)]
struct AccountResolver {
    users: Option<UserDatabase>,
    groups: Option<GroupDatabase>,
}

impl AccountResolver {
    fn user(&mut self, value: &str) -> io::Result<Option<UserRecord>> {
        if self.users.is_none() {
            self.users = Some(parse_passwd(&read_account_file("/etc/passwd")?)?);
        }
        let users = self
            .users
            .as_ref()
            .ok_or_else(|| invalid("local user database was not loaded"))?;
        if let Ok(id) = numeric_id(value) {
            let records = users.by_id.get(&id).map(Vec::as_slice).unwrap_or_default();
            return Ok(records.first().cloned());
        }
        users
            .by_name
            .get(value)
            .cloned()
            .map(Some)
            .ok_or_else(|| invalid(format!("unknown local user {value:?}")))
    }

    fn group_id(&mut self, value: &str) -> io::Result<u32> {
        if let Ok(id) = numeric_id(value) {
            return Ok(id);
        }
        if self.groups.is_none() {
            self.groups = Some(parse_group(&read_account_file("/etc/group")?)?);
        }
        self.groups
            .as_ref()
            .and_then(|groups| groups.by_name.get(value))
            .copied()
            .ok_or_else(|| invalid(format!("unknown local group {value:?}")))
    }

    fn default_groups(&mut self, user: &UserRecord, primary_gid: u32) -> io::Result<Vec<u32>> {
        if self.groups.is_none() {
            self.groups = Some(parse_group(&read_account_file("/etc/group")?)?);
        }
        let groups = self
            .groups
            .as_ref()
            .and_then(|groups| groups.by_user.get(&user.name));
        default_group_ids(groups, primary_gid)
    }
}

fn default_group_ids(groups: Option<&BTreeSet<u32>>, primary_gid: u32) -> io::Result<Vec<u32>> {
    let group_count = groups.map_or(0, BTreeSet::len);
    let has_primary = groups.is_some_and(|groups| groups.contains(&primary_gid));
    let count = group_count
        .checked_add(usize::from(!has_primary))
        .ok_or_else(|| invalid("local account group count overflows"))?;
    if count > MAX_SUPPLEMENTARY_GROUPS {
        return Err(invalid(
            "local account has more than 32 default supplementary groups",
        ));
    }

    let mut gids = try_vec_with_capacity(count)?;
    if let Some(groups) = groups {
        gids.extend(groups.iter().copied());
    }
    if !has_primary {
        let position = gids.binary_search(&primary_gid).unwrap_err();
        gids.insert(position, primary_gid);
    }
    Ok(gids)
}

fn numeric_id(value: &str) -> io::Result<u32> {
    value
        .parse::<u32>()
        .ok()
        .filter(|&id| id != u32::MAX)
        .ok_or_else(|| invalid("expected a valid numeric ID or local account name"))
}

fn reserve_account_buffer(length: u64) -> io::Result<Vec<u8>> {
    let capacity = usize::try_from(length).map_err(io::Error::other)?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(capacity)
        .map_err(io::Error::other)?;
    Ok(bytes)
}

fn read_account_file(path: &str) -> io::Result<String> {
    let mut options = OpenOptions::new();
    options
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    let file = options.open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file()
        || metadata.uid() != 0
        || metadata.mode() & 0o022 != 0
        || metadata.len() > MAX_ACCOUNT_FILE_BYTES
    {
        return Err(invalid(
            "account database has unsafe ownership, mode, type, or size",
        ));
    }
    let mut bytes = reserve_account_buffer(metadata.len())?;
    file.take(MAX_ACCOUNT_FILE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_ACCOUNT_FILE_BYTES {
        return Err(invalid("account database exceeds the size limit"));
    }
    String::from_utf8(bytes).map_err(|_| invalid("account database is not UTF-8"))
}

fn parse_passwd(text: &str) -> io::Result<UserDatabase> {
    let mut database = UserDatabase::default();
    for line in text
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        let mut fields = line.split(':');
        let (
            Some(name),
            Some(_password),
            Some(uid),
            Some(gid),
            Some(_gecos),
            Some(_home),
            Some(_shell),
        ) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        )
        else {
            continue;
        };
        if fields.next().is_some() || !valid_account_name(name) {
            continue;
        }
        let (Some(uid), Some(gid)) = (
            uid.parse::<u32>().ok().filter(|id| *id != u32::MAX),
            gid.parse::<u32>().ok().filter(|id| *id != u32::MAX),
        ) else {
            continue;
        };
        let record = UserRecord {
            name: name.to_owned(),
            uid,
            gid,
        };
        if let Some(previous) = database.by_name.insert(record.name.clone(), record.clone())
            && previous != record
        {
            return Err(invalid("account database contains an ambiguous user name"));
        }
        let by_id = database.by_id.entry(uid).or_default();
        if !by_id.contains(&record) {
            by_id.push(record);
        }
    }
    Ok(database)
}

fn parse_group(text: &str) -> io::Result<GroupDatabase> {
    let mut database = GroupDatabase::default();
    for line in text
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        let mut fields = line.split(':');
        let (Some(name), Some(_password), Some(gid), Some(members)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if fields.next().is_some() || !valid_account_name(name) {
            continue;
        }
        let Some(gid) = gid.parse::<u32>().ok().filter(|id| *id != u32::MAX) else {
            continue;
        };
        if let Some(previous) = database.by_name.insert(name.to_owned(), gid)
            && previous != gid
        {
            return Err(invalid("account database contains an ambiguous group name"));
        }
        for user in members.split(',').filter(|user| valid_account_name(user)) {
            database
                .by_user
                .entry(user.to_owned())
                .or_default()
                .insert(gid);
        }
    }
    Ok(database)
}

fn valid_account_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Kind {
    #[default]
    Simple,
    Exec,
    Oneshot,
    Notify,
    Target,
    Timer,
    Path,
    Socket,
    Mount,
    Automount,
    Swap,
    Forking,
    Crypt,
}

impl Kind {
    pub fn is_service(self) -> bool {
        matches!(
            self,
            Self::Simple | Self::Exec | Self::Oneshot | Self::Notify | Self::Forking
        )
    }

    pub fn is_storage_job(self) -> bool {
        matches!(
            self,
            Self::Mount | Self::Automount | Self::Swap | Self::Crypt
        )
    }

    pub fn service_type(self) -> Option<&'static str> {
        match self {
            Self::Simple => Some("simple"),
            Self::Exec => Some("exec"),
            Self::Oneshot => Some("oneshot"),
            Self::Notify => Some("notify"),
            Self::Forking => Some("forking"),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SwapSpec {
    pub path: PathBuf,
    pub priority: Option<u16>,
    pub zram_bytes: Option<u64>,
}

pub(crate) fn swap_priority_value(value: &str) -> io::Result<u16> {
    value
        .parse()
        .ok()
        .filter(|&priority| priority <= 32767)
        .ok_or_else(|| invalid("swap priority must be between 0 and 32767"))
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Activation {
    pub unit: String,
    pub trigger: Trigger,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Trigger {
    Timer(TimerSpec),
    Path(Vec<PathSpec>),
    Socket(SocketSpec),
    Automount(AutomountSpec),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AutomountSpec {
    pub path: PathBuf,
    pub idle_secs: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SocketSpec {
    pub address: ListenAddress,
    pub stream: bool,
    pub accept: bool,
    pub mode: u32,
    pub backlog: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ListenAddress {
    Unix(String),
    Inet(SocketAddr),
}

impl ListenAddress {
    fn parse(value: &str) -> io::Result<Self> {
        if let Some(name) = value
            .strip_prefix("unix:")
            .or_else(|| value.strip_prefix("/run/rynit/sockets/"))
        {
            if name.len() <= 64
                && name
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            {
                return Ok(Self::Unix(name.into()));
            }
        } else if let Ok(address) = value.parse::<SocketAddr>()
            && address.port() != 0
        {
            return Ok(Self::Inet(address));
        }
        Err(invalid(
            "expected a numeric IP address and nonzero port, or unix:NAME",
        ))
    }
}

impl std::fmt::Display for ListenAddress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unix(name) => write!(f, "unix:{name}"),
            Self::Inet(address) => address.fmt(f),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct TimerSpec {
    pub boot_ms: Option<u64>,
    pub active_ms: Option<u64>,
    pub interval_ms: Option<u64>,
    pub calendar: Vec<Calendar>,
    pub persistent: bool,
}

const MAX_CALENDAR_RULES_PER_TIMER: usize = 32;
const MAX_PATH_CONDITIONS_PER_UNIT: usize = 32;
const MAX_ENVIRONMENT_FILES: usize = 16;
const MAX_ENVIRONMENT_FILE_BYTES: u64 = 64 * 1024;
const MAX_ENVIRONMENT_VARIABLES: usize = 512;
const MAX_PATH_CONDITIONS: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PathSpec {
    pub path: PathBuf,
    pub mode: PathMode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PathMode {
    Exists,
    ExistsGlob,
    Changed,
    Modified,
    DirectoryNotEmpty,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Restart {
    #[default]
    Never,
    Failure,
    Always,
    Success,
    Abnormal,
    Abort,
    Watchdog,
}

const MEMORY_MAX_PRESENT: u8 = 1 << 0;
const MEMORY_HIGH_PRESENT: u8 = 1 << 1;
const MEMORY_LOW_PRESENT: u8 = 1 << 2;
const MEMORY_SWAP_MAX_PRESENT: u8 = 1 << 3;

/// Compact cgroup settings stored inline in a unit.
///
/// `0` means that a weight is absent; valid configured weights start at one.
/// The four memory values use explicit presence bits because zero and
/// `u64::MAX` are both valid settings.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct CgroupLimits {
    memory: [u64; 4],
    cpu_weight: u16,
    io_weight: u16,
    present: u8,
}

impl CgroupLimits {
    pub fn configured(self) -> bool {
        self.cpu_weight != 0 || self.io_weight != 0 || self.present != 0
    }

    pub fn cpu_weight(self) -> Option<u32> {
        (self.cpu_weight != 0).then_some(u32::from(self.cpu_weight))
    }

    pub fn io_weight(self) -> Option<u32> {
        (self.io_weight != 0).then_some(u32::from(self.io_weight))
    }

    pub fn memory_max(self) -> Option<u64> {
        (self.present & MEMORY_MAX_PRESENT != 0).then_some(self.memory[0])
    }

    pub fn memory_high(self) -> Option<u64> {
        (self.present & MEMORY_HIGH_PRESENT != 0).then_some(self.memory[1])
    }

    pub fn memory_low(self) -> Option<u64> {
        (self.present & MEMORY_LOW_PRESENT != 0).then_some(self.memory[2])
    }

    pub fn memory_swap_max(self) -> Option<u64> {
        (self.present & MEMORY_SWAP_MAX_PRESENT != 0).then_some(self.memory[3])
    }

    pub(crate) fn set_cpu_weight(&mut self, weight: u32) {
        debug_assert!((1..=10_000).contains(&weight));
        self.cpu_weight = weight as u16;
    }

    pub(crate) fn set_io_weight(&mut self, weight: u32) {
        debug_assert!((1..=10_000).contains(&weight));
        self.io_weight = weight as u16;
    }

    pub(crate) fn set_memory_max(&mut self, value: u64) {
        self.memory[0] = value;
        self.present |= MEMORY_MAX_PRESENT;
    }

    pub(crate) fn set_memory_high(&mut self, value: u64) {
        self.memory[1] = value;
        self.present |= MEMORY_HIGH_PRESENT;
    }

    pub(crate) fn set_memory_low(&mut self, value: u64) {
        self.memory[2] = value;
        self.present |= MEMORY_LOW_PRESENT;
    }

    pub(crate) fn set_memory_swap_max(&mut self, value: u64) {
        self.memory[3] = value;
        self.present |= MEMORY_SWAP_MAX_PRESENT;
    }
}

/// Process limits are uncommon, so units without them keep only a null slot.
/// The allocated value retains both endpoint values, including zero and MAX.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResourceLimits {
    inner: Option<Box<ResourceLimitValues>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct ResourceLimitValues {
    values: [u64; 8],
    present: u8,
}

// Preserve the hash of the previous inline representation so stored advisory
// boot-scheduling fingerprints continue to identify the same unit definitions.
impl std::hash::Hash for ResourceLimits {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        let empty = ResourceLimitValues::default();
        let limits = self.inner.as_deref().unwrap_or(&empty);
        limits.values.hash(state);
        limits.present.hash(state);
    }
}

impl ResourceLimits {
    pub fn get(&self, index: usize) -> Option<(u64, u64)> {
        if index >= 4 {
            return None;
        }
        let limits = self.inner.as_deref()?;
        let present = 1u8 << index;
        (limits.present & present != 0)
            .then(|| (limits.values[index * 2], limits.values[index * 2 + 1]))
    }

    pub fn as_array(&self) -> [Option<(u64, u64)>; 4] {
        let Some(limits) = self.inner.as_deref() else {
            return [None; 4];
        };
        std::array::from_fn(|index| {
            (limits.present & (1u8 << index) != 0)
                .then(|| (limits.values[index * 2], limits.values[index * 2 + 1]))
        })
    }

    pub(crate) fn set(&mut self, index: usize, value: Option<(u64, u64)>) {
        assert!(index < 4, "resource limit index out of range");
        let present = 1u8 << index;
        match value {
            Some((soft, hard)) => {
                let limits = self.inner.get_or_insert_with(Box::default);
                limits.values[index * 2] = soft;
                limits.values[index * 2 + 1] = hard;
                limits.present |= present;
            }
            None => {
                if let Some(limits) = &mut self.inner {
                    limits.values[index * 2] = 0;
                    limits.values[index * 2 + 1] = 0;
                    limits.present &= !present;
                    if limits.present == 0 {
                        self.inner = None;
                    }
                }
            }
        }
    }

    pub(crate) fn from_array(values: [Option<(u64, u64)>; 4]) -> Self {
        let mut result = Self::default();
        for (index, value) in values.into_iter().enumerate() {
            result.set(index, value);
        }
        result
    }
}

const _: () = assert!(std::mem::size_of::<CgroupLimits>() == 40);
const _: () = assert!(std::mem::size_of::<ResourceLimits>() == std::mem::size_of::<usize>());

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MountNamespace {
    pub private_tmp: bool,
    pub read_only: Vec<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EnvironmentFile {
    pub path: PathBuf,
    pub optional: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PathCondition {
    pub path: PathBuf,
    pub negate: bool,
}

/// Immutable supplementary-group IDs shared by unit clones and child launch
/// closures. Empty policies keep no allocation.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct SupplementaryGroups(Option<Arc<[u32]>>);

impl SupplementaryGroups {
    pub fn as_slice(&self) -> &[u32] {
        self.0.as_deref().unwrap_or_default()
    }
}

impl Deref for SupplementaryGroups {
    type Target = [u32];

    fn deref(&self) -> &Self::Target {
        self.as_slice()
    }
}

impl From<Vec<u32>> for SupplementaryGroups {
    fn from(groups: Vec<u32>) -> Self {
        if groups.is_empty() {
            Self::default()
        } else {
            Self(Some(Arc::from(groups)))
        }
    }
}

const _: () =
    assert!(std::mem::size_of::<SupplementaryGroups>() == 2 * std::mem::size_of::<usize>());

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServiceOutput {
    Capture = 0,
    Console = 1,
    Discard = 2,
}

impl std::hash::Hash for ServiceOutput {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        // Keep the old Console boolean's encoding in advisory scheduler keys.
        state.write_u8(*self as u8);
    }
}

impl ServiceOutput {
    pub(crate) fn log_streams(self, accepted_socket: bool) -> usize {
        if self == Self::Capture {
            2 - usize::from(accepted_socket)
        } else {
            0
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Unit {
    pub name: String,
    pub description: String,
    pub kind: Kind,
    pub activation: Option<Box<Activation>>,
    pub mount: Option<Box<MountSpec>>,
    pub swap: Option<Box<SwapSpec>>,
    pub crypt: Option<Box<CryptSpec>>,
    pub command: Vec<String>,
    pub start_pre: Vec<Vec<String>>,
    pub start_post: Vec<Vec<String>>,
    pub stop_command: Vec<Vec<String>>,
    pub stop_post: Vec<Vec<String>>,
    pub reload_command: Vec<String>,
    pub directory: Option<PathBuf>,
    pub pid_file: Option<PathBuf>,
    pub env: BTreeMap<String, String>,
    pub environment_files: Vec<EnvironmentFile>,
    pub path_conditions: Vec<PathCondition>,
    pub uid: Option<u32>,
    pub gid: Option<u32>,
    pub supplementary_groups: SupplementaryGroups,
    pub cpu_affinity: Option<Box<[u64; 16]>>,
    pub no_new_privileges: bool,
    pub seccomp_profile: Option<seccomp::Profile>,
    pub mount_namespace: Option<Box<MountNamespace>>,
    pub capabilities: CapabilityPolicy,
    pub output: ServiceOutput,
    pub restart: Restart,
    pub remain_after_exit: bool,
    pub restart_delay_ms: u64,
    pub restart_limit_burst: u8,
    pub restart_reset_ms: u64,
    pub restart_max_delay_ms: u64,
    pub start_ms: u64,
    pub stop_ms: u64,
    pub watchdog_ms: Option<u64>,
    pub cost_ms: u64,
    pub storage_startup: bool,
    pub pids_max: u32,
    pub cgroup_limits: CgroupLimits,
    /// Give the service a bounded cgroup v2 subtree for managing its own
    /// descendants. The manager continues enforcing limits at the parent.
    pub delegate: bool,
    // NOFILE, CORE, AS, NPROC; absent entries inherit the manager's limits.
    pub resource_limits: ResourceLimits,
    pub requires: Vec<String>,
    pub wants: Vec<String>,
    pub after: Vec<String>,
    pub before: Vec<String>,
    pub source: PathBuf,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Graph {
    pub units: Vec<Unit>,
    pub requires: Adjacency,
    pub wants: Adjacency,
    pub prerequisites: Adjacency,
    pub dependents: Adjacency,
    pub required_by: Adjacency,
    triggers: Vec<(u16, u16)>,
    triggered_by: Vec<(u16, u16)>,
    pub topo: Vec<u16>,
    pub rank: Vec<u64>,
}

/// Contiguous adjacency rows addressed by a compact offset table.
///
/// The service graph is immutable during normal supervision, so one shared ID
/// allocation avoids a `Vec` header and heap allocation for every unit row.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Adjacency {
    offsets: Vec<u32>,
    edges: Vec<u16>,
}

impl Adjacency {
    fn with_row_capacity(rows: usize) -> io::Result<Self> {
        let mut offsets = try_vec_with_capacity(rows.saturating_add(1))?;
        offsets.push(0);
        Ok(Self {
            offsets,
            edges: Vec::new(),
        })
    }

    pub fn len(&self) -> usize {
        self.offsets.len().saturating_sub(1)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn edge_count(&self) -> usize {
        self.edges.len()
    }

    pub(crate) fn from_parts(offsets: Vec<u32>, edges: Vec<u16>) -> io::Result<Self> {
        if offsets.len() > MAX_UNITS + 1
            || offsets.first() != Some(&0)
            || offsets.last().copied() != u32::try_from(edges.len()).ok()
            || offsets.windows(2).any(|pair| pair[0] > pair[1])
        {
            return Err(invalid("invalid compiled graph adjacency offsets"));
        }
        Ok(Self { offsets, edges })
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &[u16]> + ExactSizeIterator + '_ {
        (0..self.len()).map(|row| self.row(row))
    }

    fn row(&self, row: usize) -> &[u16] {
        let start = self.offsets[row] as usize;
        let end = self.offsets[row + 1] as usize;
        &self.edges[start..end]
    }

    fn push_row(&mut self, values: &[u16]) -> io::Result<()> {
        if self.len() >= MAX_UNITS {
            return Err(invalid("too many compiled graph adjacency rows"));
        }
        let edge_count = self
            .edges
            .len()
            .checked_add(values.len())
            .and_then(|count| u32::try_from(count).ok())
            .ok_or_else(|| invalid("compiled graph exceeds offset range"))?;
        self.edges
            .try_reserve(values.len())
            .map_err(io::Error::other)?;
        self.offsets.try_reserve(1).map_err(io::Error::other)?;
        self.edges.extend_from_slice(values);
        self.offsets.push(edge_count);
        Ok(())
    }

    #[cfg(test)]
    fn from_rows(rows: Vec<Vec<u16>>) -> io::Result<Self> {
        let edge_count = rows.iter().try_fold(0usize, |count, row| {
            count
                .checked_add(row.len())
                .ok_or_else(|| invalid("compiled graph edge count overflows"))
        })?;
        let edge_count = u32::try_from(edge_count)
            .map_err(|_| invalid("compiled graph exceeds offset range"))?;
        let mut result = Self {
            offsets: try_vec_with_capacity(rows.len().saturating_add(1))?,
            edges: try_vec_with_capacity(edge_count as usize)?,
        };
        result.offsets.push(0);
        for row in rows {
            result.edges.extend(row);
            result.offsets.push(result.edges.len() as u32);
        }
        Ok(result)
    }

    fn from_sorted_pairs(rows: usize, pairs: &[(u16, u16)]) -> io::Result<Self> {
        if rows > MAX_UNITS
            || pairs.iter().any(|&(row, _)| usize::from(row) >= rows)
            || pairs
                .windows(2)
                .any(|pair| (pair[0].0, pair[0].1) >= (pair[1].0, pair[1].1))
        {
            return Err(invalid("compiled graph adjacency pairs are invalid"));
        }
        u32::try_from(pairs.len()).map_err(|_| invalid("compiled graph exceeds offset range"))?;
        let mut offsets = try_vec_with_capacity(rows.saturating_add(1))?;
        let mut edges = try_vec_with_capacity(pairs.len())?;
        offsets.push(0);
        let mut next_pair = 0;
        for row in 0..rows {
            while pairs
                .get(next_pair)
                .is_some_and(|&(target, _)| usize::from(target) == row)
            {
                edges.push(pairs[next_pair].1);
                next_pair += 1;
            }
            offsets.push(edges.len() as u32);
        }
        debug_assert_eq!(next_pair, pairs.len());
        Self::from_parts(offsets, edges)
    }

    fn reverse(rows: usize, source: &Self) -> io::Result<Self> {
        if source.len() != rows {
            return Err(invalid("compiled graph adjacency row count mismatch"));
        }
        let mut counts = try_vec_with_capacity(rows)?;
        counts.resize(rows, 0u16);
        for row in source.iter() {
            for &target in row {
                let count = counts
                    .get_mut(usize::from(target))
                    .ok_or_else(|| invalid("compiled graph contains an unknown unit index"))?;
                *count = count
                    .checked_add(1)
                    .ok_or_else(|| invalid("compiled graph reverse degree overflows"))?;
            }
        }

        let mut offsets = try_vec_with_capacity(rows.saturating_add(1))?;
        offsets.push(0u32);
        for count in counts {
            let next = offsets
                .last()
                .copied()
                .unwrap_or_default()
                .checked_add(u32::from(count))
                .ok_or_else(|| invalid("compiled graph exceeds offset range"))?;
            offsets.push(next);
        }
        let edge_count = offsets.last().copied().unwrap_or_default() as usize;
        let mut edges = try_vec_with_capacity(edge_count)?;
        edges.resize(edge_count, 0u16);
        let mut cursors = try_vec_with_capacity(rows)?;
        cursors.extend_from_slice(&offsets[..rows]);
        for (source_id, row) in source.iter().enumerate() {
            for &target in row {
                let target = usize::from(target);
                let position = cursors[target] as usize;
                edges[position] = compact_unit_id(source_id);
                cursors[target] += 1;
            }
        }
        Self::from_parts(offsets, edges)
    }

    pub(crate) fn merge_row(&mut self, row: usize, additions: &[u16]) -> io::Result<()> {
        if additions.is_empty() {
            return Ok(());
        }
        let current = self.row(row);
        let capacity = current
            .len()
            .checked_add(additions.len())
            .ok_or_else(|| invalid("compiled graph edge count overflows"))?;
        let mut merged = try_vec_with_capacity(capacity)?;
        let (mut old, mut new) = (0, 0);
        while old < current.len() || new < additions.len() {
            let value = match (current.get(old), additions.get(new)) {
                (Some(&left), Some(&right)) if left < right => {
                    old += 1;
                    left
                }
                (Some(&left), Some(&right)) if right < left => {
                    new += 1;
                    right
                }
                (Some(&same), Some(_)) => {
                    old += 1;
                    new += 1;
                    same
                }
                (Some(&left), None) => {
                    old += 1;
                    left
                }
                (None, Some(&right)) => {
                    new += 1;
                    right
                }
                (None, None) => break,
            };
            merged.push(value);
        }
        self.replace_row(row, &merged)
    }

    pub(crate) fn insert_sorted_pairs(
        &mut self,
        additions: &[(usize, u16, bool)],
    ) -> io::Result<()> {
        if additions.is_empty() {
            return Ok(());
        }
        if additions.iter().any(|addition| addition.0 >= self.len())
            || additions
                .windows(2)
                .any(|pair| (pair[0].0, pair[0].1) >= (pair[1].0, pair[1].1))
        {
            return Err(invalid("compiled graph adjacency updates are not sorted"));
        }
        let edge_count = self
            .edges
            .len()
            .checked_add(additions.len())
            .and_then(|count| u32::try_from(count).ok())
            .ok_or_else(|| invalid("compiled graph exceeds offset range"))?;
        let rows = self.len();
        let mut offsets = try_vec_with_capacity(rows.saturating_add(1))?;
        let mut edges = try_vec_with_capacity(edge_count as usize)?;
        offsets.push(0);
        let mut next_addition = 0;
        for row in 0..rows {
            let current = self.row(row);
            let start_addition = next_addition;
            while additions
                .get(next_addition)
                .is_some_and(|addition| addition.0 == row)
            {
                next_addition += 1;
            }
            if start_addition == next_addition {
                edges.extend_from_slice(current);
            } else {
                let preserve_last = additions[start_addition].2;
                if additions[start_addition..next_addition]
                    .iter()
                    .any(|addition| addition.2 != preserve_last)
                    || preserve_last && current.is_empty()
                {
                    return Err(invalid("invalid deferred graph adjacency update"));
                }
                let ordinary_len = current.len() - usize::from(preserve_last);
                let ordinary = &current[..ordinary_len];
                let mut old = 0;
                for &(_, value, _) in &additions[start_addition..next_addition] {
                    while old < ordinary.len() && ordinary[old] < value {
                        edges.push(ordinary[old]);
                        old += 1;
                    }
                    if old < ordinary.len() && ordinary[old] == value {
                        old += 1;
                    }
                    edges.push(value);
                }
                edges.extend_from_slice(&ordinary[old..]);
                if preserve_last {
                    edges.push(current[ordinary_len]);
                }
            }
            offsets.push(edges.len() as u32);
        }
        debug_assert_eq!(next_addition, additions.len());
        self.offsets = offsets;
        self.edges = edges;
        Ok(())
    }

    fn append_pairs(&mut self, additions: &[(usize, u16)]) -> io::Result<()> {
        if additions.is_empty() {
            return Ok(());
        }
        if additions.iter().any(|addition| addition.0 >= self.len())
            || additions
                .windows(2)
                .any(|pair| (pair[0].0, pair[0].1) > (pair[1].0, pair[1].1))
        {
            return Err(invalid("compiled graph adjacency appends are not sorted"));
        }
        let edge_count = self
            .edges
            .len()
            .checked_add(additions.len())
            .and_then(|count| u32::try_from(count).ok())
            .ok_or_else(|| invalid("compiled graph exceeds offset range"))?;
        let rows = self.len();
        let mut offsets = try_vec_with_capacity(rows.saturating_add(1))?;
        let mut edges = try_vec_with_capacity(edge_count as usize)?;
        offsets.push(0);
        let mut next_addition = 0;
        for row in 0..rows {
            edges.extend_from_slice(self.row(row));
            while additions
                .get(next_addition)
                .is_some_and(|addition| addition.0 == row)
            {
                edges.push(additions[next_addition].1);
                next_addition += 1;
            }
            offsets.push(edges.len() as u32);
        }
        debug_assert_eq!(next_addition, additions.len());
        self.offsets = offsets;
        self.edges = edges;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn insert_sorted_row(
        &mut self,
        row: usize,
        value: u16,
        preserve_last: bool,
    ) -> io::Result<()> {
        let current = self.row(row);
        let ordinary_len = current.len() - usize::from(preserve_last);
        let position = current[..ordinary_len].partition_point(|&existing| existing < value);
        if position < ordinary_len && current[position] == value
            || preserve_last && current.last() == Some(&value)
        {
            return Ok(());
        }
        let mut updated = try_vec_with_capacity(current.len().saturating_add(1))?;
        updated.extend_from_slice(&current[..position]);
        updated.push(value);
        updated.extend_from_slice(&current[position..]);
        self.replace_row(row, &updated)
    }

    #[cfg(test)]
    pub(crate) fn clear_row(&mut self, row: usize) -> io::Result<()> {
        self.replace_row(row, &[])
    }

    fn replace_row(&mut self, row: usize, values: &[u16]) -> io::Result<()> {
        let start = self.offsets[row] as usize;
        let end = self.offsets[row + 1] as usize;
        let old_len = end - start;
        let total = self
            .edges
            .len()
            .checked_sub(old_len)
            .and_then(|count| count.checked_add(values.len()))
            .and_then(|count| u32::try_from(count).ok())
            .ok_or_else(|| invalid("compiled graph exceeds offset range"))?;
        self.edges
            .try_reserve(values.len().saturating_sub(old_len))
            .map_err(io::Error::other)?;
        self.edges.splice(start..end, values.iter().copied());
        let new_len = values.len();
        if new_len >= old_len {
            let delta = (new_len - old_len) as u32;
            for offset in &mut self.offsets[row + 1..] {
                *offset += delta;
            }
        } else {
            let delta = (old_len - new_len) as u32;
            for offset in &mut self.offsets[row + 1..] {
                *offset -= delta;
            }
        }
        debug_assert_eq!(self.edges.len(), total as usize);
        Ok(())
    }
}

impl Index<usize> for Adjacency {
    type Output = [u16];

    fn index(&self, row: usize) -> &Self::Output {
        self.row(row)
    }
}

#[derive(Clone, Copy, Default)]
pub struct StorageSources<'a> {
    pub fstab: Option<&'a Path>,
    pub crypttab: Option<&'a Path>,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn limit_number(value: &str) -> io::Result<u64> {
    if value == "infinity" {
        return Ok(u64::MAX);
    }
    let (digits, multiplier) = match value.as_bytes().last() {
        Some(b'K') => (&value[..value.len() - 1], 1024u64),
        Some(b'M') => (&value[..value.len() - 1], 1024u64.pow(2)),
        Some(b'G') => (&value[..value.len() - 1], 1024u64.pow(3)),
        Some(b'T') => (&value[..value.len() - 1], 1024u64.pow(4)),
        _ => (value, 1),
    };
    digits
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(multiplier))
        .filter(|&n| n != u64::MAX)
        .ok_or_else(|| invalid("invalid resource limit"))
}

fn resource_limit(value: &str) -> io::Result<(u64, u64)> {
    let (soft, hard) = value.split_once(':').unwrap_or((value, value));
    let (soft, hard) = (limit_number(soft)?, limit_number(hard)?);
    if soft > hard {
        return Err(invalid("soft resource limit exceeds hard limit"));
    }
    Ok((soft, hard))
}

fn cpu_affinity(input: &str) -> io::Result<Box<[u64; 16]>> {
    let mut mask = Box::new([0u64; 16]);
    let max_cpus = (mask.len() * u64::BITS as usize).min(rustix::thread::CpuSet::MAX_CPU);
    let mut any = false;
    for part in input
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
    {
        let (start, end) = part.split_once('-').unwrap_or((part, part));
        let start = start
            .parse::<usize>()
            .map_err(|_| invalid("invalid CPU affinity"))?;
        let end = end
            .parse::<usize>()
            .map_err(|_| invalid("invalid CPU affinity"))?;
        if start > end || end >= max_cpus {
            return Err(invalid(format!(
                "CPU affinity must use CPUs 0 through {}",
                max_cpus.saturating_sub(1)
            )));
        }
        for cpu in start..=end {
            mask[cpu / 64] |= 1u64 << (cpu % 64);
        }
        any = true;
    }
    if !any {
        return Err(invalid("CPU affinity cannot be empty"));
    }
    Ok(mask)
}

pub fn valid_name(name: &str) -> bool {
    name.len() <= 96
        && name
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.@".contains(&b))
        && !name.contains("..")
        && [
            ".service",
            ".target",
            ".timer",
            ".path",
            ".socket",
            ".mount",
            ".automount",
            ".swap",
            ".crypt",
        ]
        .iter()
        .any(|end| name.ends_with(end))
}

pub fn unit_name(name: &str) -> String {
    if name.contains('.') {
        name.into()
    } else {
        format!("{name}.service")
    }
}

fn arguments(input: &str) -> io::Result<Vec<String>> {
    let mut args = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    let mut started = false;
    let mut chars = input.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '\\' if quote != Some('\'') => {
                let escaped = chars.next().ok_or_else(|| invalid("trailing backslash"))?;
                try_push_char(&mut word, escaped)?;
                started = true;
            }
            '\'' | '"' if quote == Some(ch) => quote = None,
            '\'' | '"' if quote.is_none() => {
                quote = Some(ch);
                started = true;
            }
            ' ' | '\t' if quote.is_none() => {
                if started {
                    args.try_reserve(1).map_err(io::Error::other)?;
                    args.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            _ => {
                try_push_char(&mut word, ch)?;
                started = true;
            }
        }
    }
    if quote.is_some() {
        return Err(invalid("unterminated quote"));
    }
    if started {
        args.try_reserve(1).map_err(io::Error::other)?;
        args.push(word);
    }
    Ok(args)
}

fn try_push_char(output: &mut String, value: char) -> io::Result<()> {
    let needed = value.len_utf8();
    if output.capacity() - output.len() < needed {
        output.try_reserve(needed).map_err(io::Error::other)?;
    }
    output.push(value);
    Ok(())
}

fn try_push_str(output: &mut String, value: &str) -> io::Result<()> {
    if output.capacity() - output.len() < value.len() {
        output.try_reserve(value.len()).map_err(io::Error::other)?;
    }
    output.push_str(value);
    Ok(())
}

/// Return unit text suitable for sharing after replacing inline environment
/// values. Malformed `Environment=` directives are redacted as a whole so a
/// parse error cannot accidentally reveal their contents.
pub fn redact_inline_environment(input: &str) -> String {
    try_redact_inline_environment(input).unwrap_or_default()
}

/// Fallibly redact inline environment assignments before returning unit text.
/// On error, callers must not fall back to the original unredacted input.
pub fn try_redact_inline_environment(input: &str) -> io::Result<String> {
    let mut output = String::new();
    output.try_reserve(input.len()).map_err(io::Error::other)?;
    for line in input.split_inclusive('\n') {
        let (body, ending) = if let Some(body) = line.strip_suffix("\r\n") {
            (body, "\r\n")
        } else if let Some(body) = line.strip_suffix('\n') {
            (body, "\n")
        } else {
            (line, "")
        };
        let Some((key, value)) = body.split_once('=') else {
            try_push_str(&mut output, line)?;
            continue;
        };
        if key.trim() != "Environment" {
            try_push_str(&mut output, line)?;
            continue;
        }

        let trimmed = value.trim();
        if trimmed.is_empty() {
            try_push_str(&mut output, line)?;
            continue;
        }

        let assignments = match arguments(trimmed) {
            Ok(assignments) => assignments,
            Err(error) if error.kind() == io::ErrorKind::InvalidData => Vec::new(),
            Err(error) => return Err(error),
        };
        let mut redacted = String::new();
        let mut valid = !assignments.is_empty();
        for assignment in assignments {
            let Some((name, _)) = assignment.split_once('=') else {
                valid = false;
                break;
            };
            if !valid_environment_key(name) {
                valid = false;
                break;
            }
            if !redacted.is_empty() {
                try_push_str(&mut redacted, " ")?;
            }
            try_push_str(&mut redacted, name)?;
            try_push_str(&mut redacted, "=[REDACTED]")?;
        }
        let leading = value.len() - value.trim_start().len();
        let trailing = value.len() - value.trim_end().len();
        try_push_str(&mut output, key)?;
        try_push_str(&mut output, "=")?;
        try_push_str(&mut output, &value[..leading])?;
        try_push_str(&mut output, if valid { &redacted } else { "[REDACTED]" })?;
        if trailing > 0 {
            try_push_str(&mut output, &value[value.len() - trailing..])?;
        }
        try_push_str(&mut output, ending)?;
    }
    Ok(output)
}

fn duration(value: &str) -> io::Result<u64> {
    let ms = if let Some(ms) = value.strip_suffix("ms") {
        ms.parse::<u64>().ok()
    } else {
        value
            .strip_suffix('s')
            .unwrap_or(value)
            .parse::<u64>()
            .ok()
            .and_then(|s| s.checked_mul(1000))
    };
    ms.filter(|ms| (1..=900_000).contains(ms))
        .ok_or_else(|| invalid("duration must be between 1ms and 900s"))
}

fn timer_duration(value: &str) -> io::Result<u64> {
    let (number, scale) = [
        ("ms", 1),
        ("min", 60_000),
        ("s", 1_000),
        ("h", 3_600_000),
        ("d", 86_400_000),
    ]
    .into_iter()
    .find_map(|(suffix, scale)| value.strip_suffix(suffix).map(|n| (n, scale)))
    .unwrap_or((value, 1_000));
    number
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(scale))
        .filter(|n| (1..=31_536_000_000).contains(n))
        .ok_or_else(|| invalid("timer duration must be between 1ms and 365d"))
}

pub(crate) fn normalized_path(value: &str) -> io::Result<PathBuf> {
    let path = Path::new(value);
    if !value.starts_with('/')
        || value.len() > 4095
        || value.as_bytes().iter().any(|byte| byte.is_ascii_control())
        || value[1..]
            .split('/')
            .any(|part| part.is_empty() || matches!(part, "." | ".."))
        || path.components().skip(1).take(33).count() > 32
        || !path
            .components()
            .skip(1)
            .all(|component| matches!(component, Component::Normal(_)))
    {
        return Err(invalid(
            "expected an absolute normalized path with 1 to 32 components",
        ));
    }
    Ok(path.into())
}

fn valid_glob_path(value: &str) -> bool {
    let mut in_class = false;
    let mut class_has_member = false;
    let mut escaped = false;
    for byte in value.bytes() {
        if escaped {
            if byte == b'/' {
                return false;
            }
            escaped = false;
            if in_class {
                class_has_member = true;
            }
            continue;
        }
        match byte {
            b'\\' => escaped = true,
            b'[' if !in_class => {
                in_class = true;
                class_has_member = false;
            }
            b']' if in_class => {
                if !class_has_member {
                    return false;
                }
                in_class = false;
            }
            _ if in_class => class_has_member = true,
            _ => {}
        }
    }
    !escaped && !in_class
}

fn boolean(value: &str) -> io::Result<bool> {
    match value {
        "yes" | "true" => Ok(true),
        "no" | "false" => Ok(false),
        _ => Err(invalid("expected yes or no")),
    }
}

impl Unit {
    pub fn automount_spec(&self) -> Option<&AutomountSpec> {
        match &self.activation.as_ref()?.trigger {
            Trigger::Automount(spec) => Some(spec),
            _ => None,
        }
    }

    pub fn parse(name: &str, input: &str, source: PathBuf) -> io::Result<Self> {
        Self::parse_with_accounts(name, input, source, &mut AccountResolver::default())
    }

    fn parse_with_accounts(
        name: &str,
        input: &str,
        source: PathBuf,
        accounts: &mut AccountResolver,
    ) -> io::Result<Self> {
        if !valid_name(name) || input.len() as u64 > MAX_FILE_BYTES || input.contains('\0') {
            return Err(invalid("invalid unit name or content"));
        }
        let (stem, suffix) = name
            .rsplit_once('.')
            .ok_or_else(|| invalid("missing unit type"))?;
        let kind = match suffix {
            "service" => Kind::Simple,
            "target" => Kind::Target,
            "timer" => Kind::Timer,
            "path" => Kind::Path,
            "socket" => Kind::Socket,
            "mount" => Kind::Mount,
            "automount" => Kind::Automount,
            "swap" => Kind::Swap,
            "crypt" => Kind::Crypt,
            _ => return Err(invalid(format!("unsupported unit type {suffix}"))),
        };
        let mut unit = Self {
            name: name.into(),
            description: name.into(),
            kind,
            activation: None,
            mount: None,
            swap: None,
            crypt: None,
            command: Vec::new(),
            start_pre: Vec::new(),
            start_post: Vec::new(),
            stop_command: Vec::new(),
            stop_post: Vec::new(),
            reload_command: Vec::new(),
            directory: None,
            pid_file: None,
            env: BTreeMap::new(),
            environment_files: Vec::new(),
            path_conditions: Vec::new(),
            uid: None,
            gid: None,
            supplementary_groups: SupplementaryGroups::default(),
            cpu_affinity: None,
            no_new_privileges: true,
            seccomp_profile: None,
            mount_namespace: None,
            capabilities: CapabilityPolicy::default(),
            output: ServiceOutput::Capture,
            restart: Restart::Never,
            remain_after_exit: false,
            restart_delay_ms: 100,
            restart_limit_burst: 6,
            restart_reset_ms: 60_000,
            restart_max_delay_ms: 900_000,
            start_ms: 30_000,
            stop_ms: 5_000,
            watchdog_ms: None,
            cost_ms: 10,
            storage_startup: false,
            pids_max: 256,
            cgroup_limits: CgroupLimits::default(),
            delegate: false,
            resource_limits: ResourceLimits::default(),
            requires: Vec::new(),
            wants: Vec::new(),
            after: Vec::new(),
            before: Vec::new(),
            source,
        };
        let mut trigger_target = None;
        let mut timer = TimerSpec::default();
        let mut path = Vec::new();
        let mut listen = None;
        let mut socket_accept = false;
        let mut socket_mode = None;
        let mut backlog = None;
        let (mut what, mut where_, mut filesystem, mut mount_options) = ("", "", "", "");
        let mut idle_secs = 0;
        let mut swap_priority = None;
        let mut zram_bytes = None;
        let mut key_file = "";
        let mut crypt_read_only = false;
        let mut section = "";
        let mut single = BTreeSet::new();
        let mut console = false;
        let mut capture_output = true;
        let mut user_record = None;
        let mut group_is_explicit = false;
        let mut explicit_supplementary_groups = Vec::new();
        let mut private_mounts = false;
        let mut private_tmp = false;
        let mut read_only = Vec::new();
        for (line_no, line) in input.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with(['#', ';']) {
                continue;
            }
            let result = (|| -> io::Result<()> {
                if matches!(
                    line,
                    "[Unit]"
                        | "[Service]"
                        | "[Timer]"
                        | "[Path]"
                        | "[Socket]"
                        | "[Mount]"
                        | "[Automount]"
                        | "[Swap]"
                        | "[Crypt]"
                ) {
                    let allowed = match kind {
                        Kind::Target => "[Unit]",
                        Kind::Timer => "[Timer]",
                        Kind::Path => "[Path]",
                        Kind::Socket => "[Socket]",
                        Kind::Mount => "[Mount]",
                        Kind::Automount => "[Automount]",
                        Kind::Swap => "[Swap]",
                        Kind::Crypt => "[Crypt]",
                        _ => "[Service]",
                    };
                    if !matches!(line, "[Unit]") && line != allowed {
                        return Err(invalid(format!("invalid section {line} for .{suffix}")));
                    }
                    section = line;
                    return Ok(());
                }
                let (key, value) = line
                    .split_once('=')
                    .ok_or_else(|| invalid("expected Key=Value"))?;
                let (key, value) = (key.trim(), value.trim());
                if !matches!(
                    key,
                    "Requires"
                        | "Wants"
                        | "After"
                        | "Before"
                        | "Environment"
                        | "EnvironmentFile"
                        | "ConditionPathExists"
                        | "SupplementaryGroups"
                        | "ExecStartPre"
                        | "ExecStartPost"
                        | "ExecStop"
                        | "ExecStopPost"
                ) && !(section == "[Timer]" && key == "OnCalendar")
                    && !(section == "[Path]"
                        && matches!(
                            key,
                            "PathExists"
                                | "PathExistsGlob"
                                | "PathChanged"
                                | "PathModified"
                                | "DirectoryNotEmpty"
                        ))
                    && !single.insert((section, key))
                {
                    return Err(invalid(format!("duplicate directive {key}")));
                }
                match (section, key) {
                    ("[Unit]", "Description")
                        if value.len() <= 256 && !value.chars().any(char::is_control) =>
                    {
                        unit.description = value.into()
                    }
                    ("[Unit]", "Requires" | "Wants" | "After" | "Before") => {
                        let deps = match key {
                            "Requires" => &mut unit.requires,
                            "Wants" => &mut unit.wants,
                            "After" => &mut unit.after,
                            _ => &mut unit.before,
                        };
                        for dep in value.split_ascii_whitespace() {
                            if !valid_name(dep) || deps.len() >= MAX_EDGES_PER_UNIT {
                                return Err(invalid("invalid or too many dependencies"));
                            }
                            deps.push(dep.into());
                        }
                    }
                    ("[Timer]" | "[Path]", "Unit") | ("[Socket]", "Service")
                        if valid_name(value) && value.ends_with(".service") =>
                    {
                        trigger_target = Some(value.to_owned());
                    }
                    ("[Timer]", "OnBootSec") => timer.boot_ms = Some(timer_duration(value)?),
                    ("[Timer]", "OnActiveSec") => timer.active_ms = Some(timer_duration(value)?),
                    ("[Timer]", "OnUnitActiveSec") => {
                        let ms = timer_duration(value)?;
                        if ms < 25 {
                            return Err(invalid("recurring timer intervals must be at least 25ms"));
                        }
                        timer.interval_ms = Some(ms);
                    }
                    ("[Timer]", "OnCalendar") => {
                        let calendar = Calendar::parse(value).map_err(|error| {
                            invalid(format!("{name}: invalid OnCalendar: {error}"))
                        })?;
                        if !timer.calendar.contains(&calendar) {
                            if timer.calendar.len() >= MAX_CALENDAR_RULES_PER_TIMER {
                                return Err(invalid(format!(
                                    "{name}: too many OnCalendar directives (maximum {MAX_CALENDAR_RULES_PER_TIMER})"
                                )));
                            }
                            timer.calendar.push(calendar);
                        }
                    }
                    ("[Timer]", "Persistent") => timer.persistent = boolean(value)?,
                    (
                        "[Path]",
                        "PathExists" | "PathExistsGlob" | "PathChanged" | "PathModified"
                        | "DirectoryNotEmpty",
                    ) => {
                        let mode = match key {
                            "PathExists" => PathMode::Exists,
                            "PathExistsGlob" => PathMode::ExistsGlob,
                            "PathChanged" => PathMode::Changed,
                            "PathModified" => PathMode::Modified,
                            _ => PathMode::DirectoryNotEmpty,
                        };
                        let parsed_path = normalized_path(value)?;
                        if mode == PathMode::ExistsGlob && !valid_glob_path(value) {
                            return Err(invalid("PathExistsGlob has an invalid glob pattern"));
                        }
                        let condition = PathSpec {
                            path: parsed_path,
                            mode,
                        };
                        if !path.contains(&condition) {
                            if path.len() >= MAX_PATH_CONDITIONS_PER_UNIT {
                                return Err(invalid(format!(
                                    "{name}: too many path conditions (maximum {MAX_PATH_CONDITIONS_PER_UNIT})"
                                )));
                            }
                            path.push(condition);
                        }
                    }
                    ("[Socket]", "ListenStream" | "ListenDatagram") => {
                        if listen.is_some() {
                            return Err(invalid("use one listener per socket unit"));
                        }
                        listen = Some((ListenAddress::parse(value)?, key == "ListenStream"));
                    }
                    ("[Socket]", "Accept") => socket_accept = boolean(value)?,
                    ("[Socket]", "SocketMode") => {
                        socket_mode = Some(
                            u32::from_str_radix(value, 8)
                                .ok()
                                .filter(|mode| mode & !0o666 == 0)
                                .ok_or_else(|| {
                                    invalid("SocketMode expects octal read/write bits")
                                })?,
                        );
                    }
                    ("[Socket]", "Backlog") => {
                        backlog = Some(
                            value
                                .parse::<i32>()
                                .ok()
                                .filter(|n| (1..=4096).contains(n))
                                .ok_or_else(|| invalid("Backlog expects 1 through 4096"))?,
                        );
                    }
                    ("[Mount]" | "[Swap]" | "[Crypt]", "What") => what = value,
                    ("[Crypt]", "KeyFile") => key_file = value,
                    ("[Crypt]", "ReadOnly") => crypt_read_only = boolean(value)?,
                    ("[Swap]", "Priority") => swap_priority = Some(swap_priority_value(value)?),
                    ("[Swap]", "ZramSize") => {
                        let bytes = limit_number(value)?;
                        if !(1_048_576..=64 * 1024u64.pow(3)).contains(&bytes) || bytes % 4096 != 0
                        {
                            return Err(invalid(
                                "ZramSize must be page-aligned and between 1M and 64G",
                            ));
                        }
                        zram_bytes = Some(bytes);
                    }
                    ("[Mount]" | "[Automount]", "Where") => where_ = value,
                    ("[Mount]", "Type") => filesystem = value,
                    ("[Mount]", "Options") => mount_options = value,
                    ("[Mount]" | "[Automount]", "TimeoutSec") => {
                        unit.start_ms = duration(value)?;
                        unit.stop_ms = unit.start_ms;
                    }
                    ("[Automount]", "TimeoutIdleSec") => {
                        if value != "0" {
                            let ms = timer_duration(value)?;
                            if ms % 1_000 != 0 {
                                return Err(invalid("TimeoutIdleSec requires whole seconds"));
                            }
                            idle_secs = ms / 1_000;
                        }
                    }
                    ("[Service]", "Type") => {
                        unit.kind = match value {
                            "simple" => Kind::Simple,
                            "exec" => Kind::Exec,
                            "oneshot" => Kind::Oneshot,
                            "notify" => Kind::Notify,
                            "forking" => Kind::Forking,
                            _ => return Err(invalid(format!("unsupported service type {value}"))),
                        }
                    }
                    ("[Service]", "ExecStart") => unit.command = arguments(value)?,
                    ("[Service]", "ExecStartPre") => {
                        let command = arguments(value)?;
                        if command.is_empty() || !Path::new(&command[0]).is_absolute() {
                            return Err(invalid("ExecStartPre needs an absolute executable"));
                        }
                        if unit.start_pre.len() == MAX_HOOK_COMMANDS {
                            return Err(invalid("at most 16 ExecStartPre commands are allowed"));
                        }
                        unit.start_pre.push(command);
                    }
                    ("[Service]", "ExecStartPost") => {
                        let command = arguments(value)?;
                        if command.is_empty() || !Path::new(&command[0]).is_absolute() {
                            return Err(invalid("ExecStartPost needs an absolute executable"));
                        }
                        if unit.start_post.len() == MAX_HOOK_COMMANDS {
                            return Err(invalid("at most 16 ExecStartPost commands are allowed"));
                        }
                        unit.start_post.push(command);
                    }
                    ("[Service]", "ExecStop") => {
                        let command = arguments(value)?;
                        if command.is_empty() || !Path::new(&command[0]).is_absolute() {
                            return Err(invalid("ExecStop needs an absolute executable"));
                        }
                        if unit.stop_command.len() == MAX_HOOK_COMMANDS {
                            return Err(invalid("at most 16 ExecStop commands are allowed"));
                        }
                        unit.stop_command.push(command);
                    }
                    ("[Service]", "ExecStopPost") => {
                        let command = arguments(value)?;
                        if command.is_empty() || !Path::new(&command[0]).is_absolute() {
                            return Err(invalid("ExecStopPost needs an absolute executable"));
                        }
                        if unit.stop_post.len() == MAX_HOOK_COMMANDS {
                            return Err(invalid("at most 16 ExecStopPost commands are allowed"));
                        }
                        unit.stop_post.push(command);
                    }
                    ("[Service]", "ExecReload") => unit.reload_command = arguments(value)?,
                    ("[Service]", "RemainAfterExit") => unit.remain_after_exit = boolean(value)?,
                    ("[Service]", "PIDFile") => {
                        let path = if let Some(legacy) = value.strip_prefix("/var/run/") {
                            normalized_path(&format!("/run/{legacy}"))?
                        } else if value.starts_with('/') {
                            normalized_path(value)?
                        } else {
                            normalized_path(&format!("/run/{value}"))?
                        };
                        if path == Path::new("/run")
                            || !path.starts_with("/run")
                            || path.starts_with("/run/rynit")
                        {
                            return Err(invalid(
                                "PIDFile must name a file under /run outside /run/rynit",
                            ));
                        }
                        unit.pid_file = Some(path);
                    }
                    ("[Service]", "WorkingDirectory") if Path::new(value).is_absolute() => {
                        unit.directory = Some(value.into())
                    }
                    ("[Service]", "User" | "Group") => {
                        if key == "User" {
                            user_record = accounts.user(value)?;
                            unit.uid = Some(match numeric_id(value) {
                                Ok(id) => id,
                                Err(_) => user_record
                                    .as_ref()
                                    .map(|record| record.uid)
                                    .ok_or_else(|| invalid("user has no local account record"))?,
                            });
                        } else {
                            unit.gid = Some(accounts.group_id(value)?);
                            group_is_explicit = true;
                        }
                    }
                    ("[Service]", "SupplementaryGroups") => {
                        if value.is_empty() {
                            explicit_supplementary_groups.clear();
                        } else {
                            for item in value.split_ascii_whitespace() {
                                let gid = accounts.group_id(item)?;
                                if !explicit_supplementary_groups.contains(&gid) {
                                    if explicit_supplementary_groups.len()
                                        == MAX_SUPPLEMENTARY_GROUPS
                                    {
                                        return Err(invalid(
                                            "at most 32 supplementary groups are allowed",
                                        ));
                                    }
                                    explicit_supplementary_groups.push(gid);
                                }
                            }
                        }
                    }
                    ("[Service]", "CPUAffinity") => unit.cpu_affinity = Some(cpu_affinity(value)?),
                    ("[Service]", "Environment") => {
                        for entry in arguments(value)? {
                            let (key, value) = entry
                                .split_once('=')
                                .filter(|(key, _)| valid_environment_key(key))
                                .ok_or_else(|| invalid("invalid environment assignment"))?;
                            if reserved_environment_key(key) {
                                return Err(invalid("reserved environment variable"));
                            }
                            unit.env.insert(key.into(), value.into());
                        }
                    }
                    ("[Service]", "EnvironmentFile") => {
                        let mut paths = arguments(value)?;
                        if paths.len() != 1 {
                            return Err(invalid("EnvironmentFile requires one absolute path"));
                        }
                        let value = paths.remove(0);
                        let (optional, path) = value
                            .strip_prefix('-')
                            .map_or((false, value.as_str()), |path| (true, path));
                        if path.is_empty() || !Path::new(path).is_absolute() {
                            return Err(invalid("EnvironmentFile requires an absolute path"));
                        }
                        if unit.environment_files.len() == MAX_ENVIRONMENT_FILES {
                            return Err(invalid("at most 16 EnvironmentFile entries are allowed"));
                        }
                        unit.environment_files.push(EnvironmentFile {
                            path: normalized_path(path)?,
                            optional,
                        });
                    }
                    ("[Unit]", "ConditionPathExists") => {
                        if value.is_empty() {
                            unit.path_conditions.clear();
                        } else {
                            for condition in arguments(value)? {
                                if unit.path_conditions.len() == MAX_PATH_CONDITIONS {
                                    return Err(invalid(
                                        "at most 32 ConditionPathExists entries are allowed",
                                    ));
                                }
                                let (negate, path) = condition
                                    .strip_prefix('!')
                                    .map_or((false, condition.as_str()), |path| (true, path));
                                if path.is_empty() {
                                    return Err(invalid("ConditionPathExists requires a path"));
                                }
                                unit.path_conditions.push(PathCondition {
                                    path: normalized_path(path)?,
                                    negate,
                                });
                            }
                        }
                    }
                    ("[Service]", "Console") => console = boolean(value)?,
                    ("[Service]", "CaptureOutput") => capture_output = boolean(value)?,
                    ("[Service]", "NoNewPrivileges") => unit.no_new_privileges = boolean(value)?,
                    ("[Service]", "SeccompProfile") => {
                        unit.seccomp_profile = Some(seccomp::Profile::parse(value)?);
                    }
                    ("[Service]", "PrivateMounts") => private_mounts = boolean(value)?,
                    ("[Service]", "PrivateTmp") => private_tmp = boolean(value)?,
                    ("[Service]", "ReadOnlyPaths") => {
                        let paths = arguments(value)?;
                        if paths.len() > MAX_READ_ONLY_PATHS {
                            return Err(invalid("ReadOnlyPaths accepts at most 16 directories"));
                        }
                        read_only = paths
                            .iter()
                            .map(|path| normalized_path(path))
                            .collect::<io::Result<_>>()?;
                    }
                    ("[Service]", "CapabilityBoundingSet") => {
                        unit.capabilities.bounding = Some(capabilities::parse(value)?);
                    }
                    ("[Service]", "AmbientCapabilities") => {
                        unit.capabilities.ambient = Some(capabilities::parse(value)?);
                    }
                    ("[Service]", "Restart") => {
                        unit.restart = match value {
                            "no" => Restart::Never,
                            "on-failure" => Restart::Failure,
                            "always" => Restart::Always,
                            "on-success" => Restart::Success,
                            "on-abnormal" => Restart::Abnormal,
                            "on-abort" => Restart::Abort,
                            "on-watchdog" => Restart::Watchdog,
                            _ => return Err(invalid("unsupported restart policy")),
                        }
                    }
                    ("[Service]", "RestartSec") => {
                        unit.restart_delay_ms = duration(value)?;
                    }
                    ("[Service]", "RestartLimitBurst") => {
                        unit.restart_limit_burst = value
                            .parse::<u8>()
                            .ok()
                            .filter(|burst| *burst <= 64)
                            .ok_or_else(|| invalid("RestartLimitBurst must be 0 through 64"))?;
                    }
                    ("[Service]", "RestartResetSec") => {
                        unit.restart_reset_ms = duration(value)?;
                    }
                    ("[Service]", "RestartMaxDelaySec") => {
                        unit.restart_max_delay_ms = duration(value)?;
                    }
                    ("[Service]" | "[Crypt]", "TimeoutStartSec") => {
                        unit.start_ms = duration(value)?
                    }
                    ("[Service]" | "[Crypt]", "TimeoutStopSec") => unit.stop_ms = duration(value)?,
                    ("[Service]", "WatchdogSec") => unit.watchdog_ms = Some(duration(value)?),
                    ("[Service]", "StartupEstimate") => unit.cost_ms = duration(value)?,
                    ("[Service]", "StartupClass") if value == "storage" => {
                        unit.storage_startup = true
                    }
                    ("[Service]", "StartupClass") if value == "general" => {
                        unit.storage_startup = false
                    }
                    ("[Service]", "TasksMax") => {
                        unit.pids_max = value
                            .parse::<u32>()
                            .ok()
                            .filter(|&n| n > 0)
                            .ok_or_else(|| invalid("expected positive task limit"))?
                    }
                    ("[Service]", "Delegate") => unit.delegate = boolean(value)?,
                    ("[Service]", "CPUWeight" | "IOWeight") => {
                        let weight = value
                            .parse::<u32>()
                            .ok()
                            .filter(|n| (1..=10_000).contains(n))
                            .ok_or_else(|| invalid("weight must be between 1 and 10000"))?;
                        if key == "CPUWeight" {
                            unit.cgroup_limits.set_cpu_weight(weight);
                        } else {
                            unit.cgroup_limits.set_io_weight(weight);
                        }
                    }
                    ("[Service]", "MemoryMax" | "MemoryHigh" | "MemoryLow" | "MemorySwapMax") => {
                        let amount = limit_number(value)?;
                        match key {
                            "MemoryMax" => unit.cgroup_limits.set_memory_max(amount),
                            "MemoryHigh" => unit.cgroup_limits.set_memory_high(amount),
                            "MemoryLow" => unit.cgroup_limits.set_memory_low(amount),
                            _ => unit.cgroup_limits.set_memory_swap_max(amount),
                        }
                    }
                    ("[Service]", "LimitNOFILE" | "LimitCORE" | "LimitAS" | "LimitNPROC") => {
                        let index = match key {
                            "LimitNOFILE" => 0,
                            "LimitCORE" => 1,
                            "LimitAS" => 2,
                            _ => 3,
                        };
                        unit.resource_limits
                            .set(index, Some(resource_limit(value)?));
                    }
                    _ => {
                        return Err(invalid(format!(
                            "unsupported or invalid directive {section} {key}"
                        )));
                    }
                }
                Ok(())
            })();
            result.map_err(|e| invalid(format!("{name}:{}: {e}", line_no + 1)))?;
        }
        unit.output = match (console, capture_output) {
            (true, false) => {
                return Err(invalid(format!(
                    "{name}: Console=yes conflicts with CaptureOutput=no"
                )));
            }
            (true, true) => ServiceOutput::Console,
            (false, true) => ServiceOutput::Capture,
            (false, false) => ServiceOutput::Discard,
        };
        let mut supplementary_groups = if let Some(user) = &user_record {
            if !group_is_explicit {
                unit.gid = Some(user.gid);
            }
            let primary_gid = unit.gid.unwrap_or(user.gid);
            accounts.default_groups(user, primary_gid)?
        } else {
            Vec::new()
        };
        for gid in explicit_supplementary_groups {
            if !supplementary_groups.contains(&gid) {
                if supplementary_groups.len() == MAX_SUPPLEMENTARY_GROUPS {
                    return Err(invalid(format!(
                        "{name}: at most 32 effective supplementary groups are allowed"
                    )));
                }
                supplementary_groups.push(gid);
            }
        }
        if unit.kind.is_service()
            && !unit
                .command
                .first()
                .is_some_and(|arg| Path::new(arg).is_absolute())
        {
            return Err(invalid(format!(
                "{name}: ExecStart needs an absolute executable"
            )));
        }
        if !unit.kind.is_service() && !unit.start_pre.is_empty() {
            return Err(invalid(format!(
                "{name}: ExecStartPre is available for service units only"
            )));
        }
        if unit.delegate && !unit.kind.is_service() {
            return Err(invalid(format!(
                "{name}: Delegate is available for service units only"
            )));
        }
        if !unit.kind.is_service() && !unit.stop_post.is_empty() {
            return Err(invalid(format!(
                "{name}: ExecStopPost is available for service units only"
            )));
        }
        if !unit.kind.is_service() && !unit.start_post.is_empty() {
            return Err(invalid(format!(
                "{name}: ExecStartPost is available for service units only"
            )));
        }
        if !unit.kind.is_service() && !unit.stop_command.is_empty() {
            return Err(invalid(format!(
                "{name}: ExecStop is available for service units only"
            )));
        }
        if unit.stop_command.len() > MAX_HOOK_COMMANDS
            || unit
                .stop_command
                .iter()
                .any(|command| command.is_empty() || !Path::new(&command[0]).is_absolute())
        {
            return Err(invalid(format!("{name}: invalid ExecStop command list")));
        }
        if unit.remain_after_exit && unit.kind != Kind::Oneshot {
            return Err(invalid(format!(
                "{name}: RemainAfterExit=yes requires Type=oneshot"
            )));
        }
        if unit.environment_files.len() > MAX_ENVIRONMENT_FILES
            || unit.path_conditions.len() > MAX_PATH_CONDITIONS
            || (!unit.environment_files.is_empty() || !unit.path_conditions.is_empty())
                && !unit.kind.is_service()
            || unit
                .environment_files
                .iter()
                .any(|entry| !entry.path.is_absolute())
            || unit
                .path_conditions
                .iter()
                .any(|condition| !condition.path.is_absolute())
        {
            return Err(invalid(format!(
                "{name}: invalid service condition or environment file list"
            )));
        }
        if !unit.reload_command.is_empty()
            && !unit
                .reload_command
                .first()
                .is_some_and(|arg| Path::new(arg).is_absolute())
        {
            return Err(invalid(format!(
                "{name}: ExecReload needs an absolute executable"
            )));
        }
        if unit.storage_startup
            && !matches!(unit.kind, Kind::Oneshot | Kind::Notify | Kind::Forking)
        {
            return Err(invalid(format!(
                "{name}: storage startup requires a completion or readiness signal"
            )));
        }
        if unit.seccomp_profile.is_some() && !unit.no_new_privileges {
            return Err(invalid(format!(
                "{name}: SeccompProfile requires NoNewPrivileges=yes"
            )));
        }
        unit.capabilities
            .validate()
            .map_err(|error| invalid(format!("{name}: {error}")))?;
        if (unit.kind == Kind::Forking) != unit.pid_file.is_some() {
            return Err(invalid(format!(
                "{name}: Type=forking requires PIDFile, and PIDFile requires Type=forking"
            )));
        }
        if unit.uid.is_some() && unit.gid.is_none()
            || (unit.uid.is_some_and(|id| id != 0) && unit.gid == Some(0))
            || (unit.uid.is_some_and(|id| id != 0) && supplementary_groups.contains(&0))
        {
            return Err(invalid(format!(
                "{name}: User without a local primary group is invalid, and non-root users cannot receive root groups"
            )));
        }
        if private_mounts || private_tmp || !read_only.is_empty() {
            if private_tmp
                && read_only
                    .iter()
                    .any(|path| path.starts_with("/tmp") || path.starts_with("/var/tmp"))
            {
                return Err(invalid(format!(
                    "{name}: ReadOnlyPaths overlaps a private temporary directory"
                )));
            }
            if !read_only.is_empty()
                && (!unit.no_new_privileges
                    || unit
                        .capabilities
                        .ambient
                        .is_some_and(|caps| caps.contains(CapabilitySet::SYS_ADMIN))
                    || (unit.uid.unwrap_or(0) == 0
                        && unit
                            .capabilities
                            .bounding
                            .is_none_or(|caps| caps.contains(CapabilitySet::SYS_ADMIN))))
            {
                return Err(invalid(format!(
                    "{name}: ReadOnlyPaths needs NoNewPrivileges=yes and a service without CAP_SYS_ADMIN; root services need CapabilityBoundingSet="
                )));
            }
            read_only.sort_unstable();
            read_only.dedup();
            unit.mount_namespace = Some(Box::new(MountNamespace {
                private_tmp,
                read_only,
            }));
        }
        supplementary_groups.sort_unstable();
        unit.supplementary_groups = supplementary_groups.into();
        if unit.watchdog_ms.is_some() && unit.kind != Kind::Notify {
            return Err(invalid(format!("{name}: WatchdogSec requires Type=notify")));
        }
        if unit.kind == Kind::Oneshot && matches!(unit.restart, Restart::Always | Restart::Success)
        {
            return Err(invalid(format!(
                "{name}: Restart=always and on-success are invalid for oneshots"
            )));
        }
        if kind == Kind::Mount {
            unit.mount = Some(Box::new(
                MountSpec::parse(what, where_, filesystem, mount_options)
                    .map_err(|err| invalid(format!("{name}: {err}")))?,
            ));
        }
        if kind == Kind::Swap {
            let path = normalized_path(what)?;
            if path == Path::new("/") {
                return Err(invalid("swap source must name a file or block device"));
            }
            if zram_bytes.is_some()
                && !(path.parent() == Some(Path::new("/dev"))
                    && path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .and_then(|name| name.strip_prefix("zram"))
                        .is_some_and(|index| index.parse::<u32>().is_ok()))
            {
                return Err(invalid("ZramSize requires What=/dev/zramN"));
            }
            unit.swap = Some(Box::new(SwapSpec {
                path,
                priority: swap_priority,
                zram_bytes,
            }));
        }
        if kind == Kind::Crypt {
            unit.crypt = Some(Box::new(
                CryptSpec::parse(stem, what, key_file, crypt_read_only)
                    .map_err(|err| invalid(format!("{name}: {err}")))?,
            ));
        }
        if !unit.environment_files.is_empty() && !kind.is_service() {
            return Err(invalid(format!(
                "{name}: EnvironmentFile is valid only for service units"
            )));
        }
        if !unit.path_conditions.is_empty() && !kind.is_service() {
            return Err(invalid(format!(
                "{name}: ConditionPathExists is supported only for service units"
            )));
        }
        let trigger = match kind {
            Kind::Timer => {
                let monotonic = timer.boot_ms.is_some()
                    || timer.active_ms.is_some()
                    || timer.interval_ms.is_some();
                if timer.calendar.is_empty() != monotonic {
                    return Err(invalid(format!(
                        "{name}: configure calendar timing or at least one monotonic trigger"
                    )));
                }
                if timer.persistent && timer.calendar.is_empty() {
                    return Err(invalid(format!(
                        "{name}: Persistent=yes requires OnCalendar"
                    )));
                }
                Some(Trigger::Timer(timer))
            }
            Kind::Path => {
                if path.is_empty() {
                    return Err(invalid(format!("{name}: missing path condition")));
                }
                Some(Trigger::Path(path))
            }
            Kind::Socket => {
                let (address, stream) =
                    listen.ok_or_else(|| invalid(format!("{name}: missing listener")))?;
                if (!stream && backlog.is_some())
                    || (socket_mode.is_some() && !matches!(address, ListenAddress::Unix(_)))
                    || (socket_accept && !stream)
                {
                    return Err(invalid(format!(
                        "{name}: Accept requires a stream, Backlog requires a stream, and SocketMode requires a Unix socket"
                    )));
                }
                Some(Trigger::Socket(SocketSpec {
                    address,
                    stream,
                    accept: socket_accept,
                    mode: socket_mode.unwrap_or(0o600),
                    backlog: backlog.unwrap_or(128),
                }))
            }
            Kind::Automount => Some(Trigger::Automount(AutomountSpec {
                path: MountSpec::destination(where_)?,
                idle_secs,
            })),
            _ => None,
        };
        if let Some(trigger) = trigger {
            let target = trigger_target.unwrap_or_else(|| {
                if kind == Kind::Automount {
                    format!("{stem}.mount")
                } else {
                    format!("{stem}.service")
                }
            });
            if !valid_name(&target) {
                return Err(invalid(format!("{name}: invalid activation target")));
            }
            unit.activation = Some(Box::new(Activation {
                unit: target,
                trigger,
            }));
        }
        Ok(unit)
    }
}

fn validate_path(path: &Path, owner: u32, directory: bool) -> io::Result<()> {
    let attr = fs::symlink_metadata(path)?;
    if (directory && !attr.is_dir())
        || (!directory && !attr.is_file())
        || attr.uid() != owner
        || attr.mode() & 0o022 != 0
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("unsafe configuration path {}", path.display()),
        ));
    }
    Ok(())
}

pub fn read_owned(path: &Path, owner: u32) -> io::Result<String> {
    let file: File = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file()
        || meta.uid() != owner
        || meta.mode() & 0o022 != 0
        || meta.len() > MAX_FILE_BYTES
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("unsafe or oversized unit {}", path.display()),
        ));
    }
    let mut result = String::new();
    result
        .try_reserve_exact(meta.len() as usize)
        .map_err(io::Error::other)?;
    file.take(MAX_FILE_BYTES + 1).read_to_string(&mut result)?;
    if result.len() as u64 > MAX_FILE_BYTES {
        return Err(invalid("unit grew beyond limit"));
    }
    Ok(result)
}

/// Load bounded, owner-checked `EnvironmentFile=` inputs for one service.
/// Assignments are line based; quotes group a value and backslash quotes the
/// following character. No shell expansion, command substitution, or variable
/// expansion is performed.
pub fn load_environment_files(
    files: &[EnvironmentFile],
    owner: u32,
) -> io::Result<BTreeMap<String, String>> {
    let mut environment = BTreeMap::new();
    for entry in files {
        let text = match read_environment_file(&entry.path, owner) {
            Ok(text) => text,
            Err(error) if entry.optional && error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        for (line_number, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line.split_once('=').ok_or_else(|| {
                invalid(format!(
                    "invalid environment assignment at line {}",
                    line_number + 1
                ))
            })?;
            let key = key.trim();
            if !valid_environment_key(key) {
                return Err(invalid(format!(
                    "invalid environment variable name at line {}",
                    line_number + 1
                )));
            }
            if reserved_environment_key(key) {
                return Err(invalid(format!(
                    "reserved environment variable at line {}",
                    line_number + 1
                )));
            }
            let value = environment_file_value(value)?;
            environment.insert(key.to_owned(), value);
            if environment.len() > MAX_ENVIRONMENT_VARIABLES {
                return Err(invalid(
                    "too many environment variables across EnvironmentFile entries",
                ));
            }
        }
    }
    Ok(environment)
}

fn read_environment_file(path: &Path, owner: u32) -> io::Result<String> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file()
        || metadata.uid() != owner
        || metadata.mode() & 0o022 != 0
        || metadata.len() > MAX_ENVIRONMENT_FILE_BYTES
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("unsafe or oversized environment file {}", path.display()),
        ));
    }
    let mut text = String::new();
    text.try_reserve_exact(metadata.len() as usize)
        .map_err(io::Error::other)?;
    file.take(MAX_ENVIRONMENT_FILE_BYTES + 1)
        .read_to_string(&mut text)?;
    if text.len() as u64 > MAX_ENVIRONMENT_FILE_BYTES {
        return Err(invalid("environment file grew beyond its size limit"));
    }
    Ok(text)
}

fn environment_file_value(value: &str) -> io::Result<String> {
    let value = value.trim();
    let mut chars = value.chars().peekable();
    let quote = match chars.peek() {
        Some('\'') => Some('\''),
        Some('"') => Some('"'),
        _ => None,
    };
    if quote.is_some() {
        chars.next();
    }
    let mut result = String::new();
    result
        .try_reserve_exact(value.len())
        .map_err(io::Error::other)?;
    let mut closed = quote.is_none();
    while let Some(ch) = chars.next() {
        if Some(ch) == quote {
            closed = true;
            if chars.any(|tail| !tail.is_ascii_whitespace()) {
                return Err(invalid("characters follow a quoted environment value"));
            }
            break;
        }
        if quote.is_none() && matches!(ch, '\'' | '"') {
            return Err(invalid("quotes must wrap the entire environment value"));
        }
        if ch == '\\' && quote != Some('\'') {
            result.push(
                chars
                    .next()
                    .ok_or_else(|| invalid("trailing escape in environment value"))?,
            );
        } else {
            result.push(ch);
        }
    }
    if !closed {
        return Err(invalid("unterminated quoted environment value"));
    }
    Ok(result)
}

fn valid_environment_key(key: &str) -> bool {
    let mut bytes = key.bytes();
    bytes
        .next()
        .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn reserved_environment_key(key: &str) -> bool {
    matches!(
        key,
        "RYNIT_NOTIFY_FD" | "RYNIT_LISTEN_FDS" | "RYNIT_WATCHDOG_USEC" | "RYNIT_CGROUP"
    )
}

impl Graph {
    pub fn load(dirs: &[PathBuf], owner: u32) -> io::Result<Self> {
        Self::load_with_fstab(dirs, owner, None)
    }

    pub fn load_with_fstab(dirs: &[PathBuf], owner: u32, fstab: Option<&Path>) -> io::Result<Self> {
        Self::load_with_storage(
            dirs,
            owner,
            StorageSources {
                fstab,
                crypttab: None,
            },
        )
    }

    pub fn load_with_storage(
        dirs: &[PathBuf],
        owner: u32,
        storage: StorageSources<'_>,
    ) -> io::Result<Self> {
        Self::load_files(unit_files(dirs, owner)?, owner, storage)
    }

    fn load_files(
        files: BTreeMap<String, PathBuf>,
        owner: u32,
        storage: StorageSources<'_>,
    ) -> io::Result<Self> {
        let mut accounts = AccountResolver::default();
        let mut units = try_vec_with_capacity(files.len())?;
        for (name, path) in files {
            let content = read_owned(&path, owner)?;
            units.push(Unit::parse_with_accounts(
                &name,
                &content,
                path,
                &mut accounts,
            )?);
        }
        if let Some(path) = storage.fstab {
            let contents = read_owned(path, owner)?;
            crate::fstab::generate(&mut units, path, &contents)?;
        }
        if let Some(path) = storage.crypttab {
            let contents = read_owned(path, owner)?;
            crate::crypttab::generate(&mut units, path, &contents)?;
        }
        Self::compile(units)
    }

    pub fn compile(mut units: Vec<Unit>) -> io::Result<Self> {
        let crypt_units = units.iter().any(|unit| unit.crypt.is_some());
        if crypt_units {
            const DEVICE_MAPPER: &str = "rynit-device-mapper.service";
            if units.iter().any(|unit| unit.name == DEVICE_MAPPER) {
                return Err(invalid(format!(
                    "{DEVICE_MAPPER} is a reserved generated unit"
                )));
            }
            if units.len() >= MAX_UNITS {
                return Err(invalid("too many units"));
            }
            units.try_reserve(1).map_err(io::Error::other)?;
            units.push(Unit::parse(
                DEVICE_MAPPER,
                "[Unit]\nDescription=Load device-mapper kernel support\n\n\
                 [Service]\nType=oneshot\nExecStart=/usr/bin/modprobe dm_crypt\n",
                PathBuf::new(),
            )?);
            for unit in &mut units {
                if unit.crypt.is_some() {
                    unit.requires.push(DEVICE_MAPPER.into());
                    unit.after.push(DEVICE_MAPPER.into());
                }
            }
        }
        units.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        Self::compile_edges(units)
    }

    pub(crate) fn with_enabled_units(
        mut self,
        target: &str,
        enabled: &[String],
    ) -> io::Result<Self> {
        if enabled.is_empty() {
            return Ok(self);
        }
        let id = self
            .lookup(target)
            .ok_or_else(|| invalid(format!("missing target {target}")))?;
        let enabled_count = enabled.len();
        self.units[id]
            .wants
            .try_reserve(enabled_count)
            .map_err(io::Error::other)?;
        let enabled = enabled.iter().filter(|name| name.as_str() != target);
        if self.units[id].kind != Kind::Target {
            self.units[id].wants.extend(enabled.cloned());
            return Self::compile_edges(self.units);
        }
        let mut new_wants = try_vec_with_capacity(enabled_count)?;
        for name in enabled {
            self.units[id].wants.push(name.clone());
            let Some(dep) = self.lookup(name) else {
                continue;
            };
            let dep = compact_unit_id(dep);
            if self.wants[id].binary_search(&dep).is_err() {
                new_wants.push(dep);
            }
        }

        if new_wants.is_empty() {
            return Ok(self);
        }
        new_wants.sort_unstable();
        new_wants.dedup();

        // Gather and merge the target's new edges once. Repeated Vec::insert
        // shifted the same target adjacency list for every enabled unit.
        let mut new_order = try_vec_with_capacity(new_wants.len())?;
        for &dep in &new_wants {
            if self.prerequisites[id].binary_search(&dep).is_err() {
                new_order.push(dep);
            }
        }

        self.wants.merge_row(id, &new_wants)?;

        if !new_order.is_empty() {
            let mut dependent_updates = try_vec_with_capacity(new_order.len())?;
            dependent_updates.extend(new_order.iter().map(|&dep| {
                let row = usize::from(dep);
                (row, compact_unit_id(id), self.has_deferred_edge(row))
            }));
            self.dependents.insert_sorted_pairs(&dependent_updates)?;
            self.prerequisites.merge_row(id, &new_order)?;
            self.build_order()?;
        }
        Ok(self)
    }

    fn has_deferred_edge(&self, watcher: usize) -> bool {
        // The compiler appends implicit trigger edges after the sorted ordinary edges.
        let Some(target) = self.trigger_target_id(watcher) else {
            return false;
        };
        let watch = &self.units[watcher];
        let unit = &self.units[usize::from(target)];
        matches!(watch.kind, Kind::Socket | Kind::Automount)
            && self.dependents[watcher].last() == Some(&target)
            && self.requires[usize::from(target)]
                .binary_search(&compact_unit_id(watcher))
                .is_err()
            && self.wants[usize::from(target)]
                .binary_search(&compact_unit_id(watcher))
                .is_err()
            && !unit.after.contains(&watch.name)
            && !watch.before.contains(&unit.name)
    }

    fn compile_edges(units: Vec<Unit>) -> io::Result<Self> {
        if units.len() > MAX_UNITS {
            return Err(invalid("too many units"));
        }
        if units.windows(2).any(|pair| pair[0].name == pair[1].name) {
            return Err(invalid("duplicate unit name"));
        }
        let n = units.len();
        let trigger_capacity = units
            .iter()
            .filter(|unit| unit.activation.is_some())
            .count();
        let mut rank = try_vec_with_capacity(n)?;
        rank.resize(n, 0);
        let mut graph = Self {
            units,
            requires: Adjacency::with_row_capacity(n)?,
            wants: Adjacency::with_row_capacity(n)?,
            prerequisites: Adjacency::with_row_capacity(n)?,
            dependents: Adjacency::default(),
            required_by: Adjacency::default(),
            triggers: try_vec_with_capacity(trigger_capacity)?,
            triggered_by: try_vec_with_capacity(trigger_capacity)?,
            topo: try_vec_with_capacity(n)?,
            rank,
        };
        let resolve = |units: &[Unit],
                       names: &[String],
                       required: bool,
                       ids: &mut Vec<u16>|
         -> io::Result<()> {
            ids.clear();
            ids.try_reserve(names.len().saturating_sub(ids.len()))
                .map_err(io::Error::other)?;
            for name in names {
                match units.binary_search_by(|unit| unit.name.as_str().cmp(name)) {
                    Ok(id) => ids.push(compact_unit_id(id)),
                    Err(_) if required => {
                        return Err(invalid(format!("unknown required unit {name}")));
                    }
                    Err(_) => {}
                }
            }
            ids.sort_unstable();
            ids.dedup();
            Ok(())
        };
        let mut requires_row = try_vec_with_capacity(MAX_EDGES_PER_UNIT + 4)?;
        let mut wants_row = try_vec_with_capacity(MAX_EDGES_PER_UNIT)?;
        let mut order_row = try_vec_with_capacity(MAX_EDGES_PER_UNIT * 3 + 3)?;
        let mut listeners = try_vec_with_capacity(n)?;
        // A target's socket count and Accept mode are queried by graph ID.
        // Keep both in a compact dense table instead of two allocating trees.
        // 0 means no socket has set the Accept mode, 1 means false, and 2 true.
        let mut socket_targets = try_vec_with_capacity::<(u8, u8)>(n)?;
        let mut mount_count = 0;
        let mut crypt_count = 0;
        let mut pid_file_count = 0;
        let mut swap_count = 0;
        for unit in &graph.units {
            mount_count += usize::from(unit.mount.is_some());
            crypt_count += usize::from(unit.crypt.is_some());
            pid_file_count += usize::from(unit.pid_file.is_some());
            swap_count += usize::from(unit.swap.is_some());
        }
        let mut mounts = try_vec_with_capacity::<(&Path, usize)>(mount_count)?;
        let mut crypts = try_vec_with_capacity::<(&str, usize)>(crypt_count)?;
        let mut pid_files = try_vec_with_capacity::<(&Path, usize)>(pid_file_count)?;
        let mut swap_paths = try_vec_with_capacity::<(&Path, usize)>(swap_count)?;
        for (id, unit) in graph.units.iter().enumerate() {
            if let Some(pid_file) = &unit.pid_file {
                pid_files.push((pid_file.as_path(), id));
            }
            if let Some(spec) = &unit.swap {
                swap_paths.push((spec.path.as_path(), id));
            }
            if let Some(spec) = &unit.mount {
                mounts.push((spec.where_.as_path(), id));
            }
            if let Some(spec) = &unit.crypt {
                crypts.push((spec.name.as_str(), id));
            }
        }
        sort_unit_index(&mut pid_files);
        sort_unit_index(&mut swap_paths);
        sort_unit_index(&mut mounts);
        sort_unit_index(&mut crypts);
        let duplicate = [
            first_duplicate_unit(&pid_files).map(|id| (id, 0, "duplicate PIDFile path")),
            first_duplicate_unit(&swap_paths).map(|id| (id, 1, "duplicate swap source")),
            first_duplicate_unit(&mounts).map(|id| (id, 2, "duplicate mount point")),
            first_duplicate_unit(&crypts).map(|id| (id, 3, "duplicate LUKS mapping")),
        ]
        .into_iter()
        .flatten()
        .min_by_key(|&(id, priority, _)| (id, priority));
        if let Some((id, _, reason)) = duplicate {
            return Err(invalid(format!("{}: {reason}", graph.units[id].name)));
        }
        let mapped_by = |source: &Path| {
            let name = source.strip_prefix("/dev/mapper").ok()?.to_str()?;
            let index = crypts
                .binary_search_by_key(&name, |(candidate, _)| *candidate)
                .ok()?;
            Some(crypts[index].1)
        };
        // The Artix host package provides this device-readiness boundary.
        // Keep it active until the last managed mapping has been closed.
        let devices_ready = if crypts.is_empty() {
            None
        } else {
            graph.lookup("udev-coldplug.service")
        };
        // `A Before=B` is the same ordering edge as `B After=A`; it does
        // not pull either unit into the transaction by itself.
        let before_pair_capacity = graph.units.iter().try_fold(0usize, |count, unit| {
            count
                .checked_add(unit.before.len())
                .ok_or_else(|| invalid("compiled graph ordering edge count overflows"))
        })?;
        let mut before_pairs = try_vec_with_capacity(before_pair_capacity)?;
        for (id, unit) in graph.units.iter().enumerate() {
            for name in &unit.before {
                let Ok(target) = graph
                    .units
                    .binary_search_by(|candidate| candidate.name.as_str().cmp(name))
                else {
                    continue;
                };
                before_pairs.push((compact_unit_id(target), compact_unit_id(id)));
            }
        }
        before_pairs.sort_unstable();
        before_pairs.dedup();
        let before_predecessors = if before_pairs.is_empty() {
            None
        } else {
            Some(Adjacency::from_sorted_pairs(n, &before_pairs)?)
        };
        for (id, unit) in graph.units.iter().enumerate() {
            if let Some(activation) = &unit.activation {
                let target = graph
                    .lookup(&activation.unit)
                    .filter(|&target| match &activation.trigger {
                        Trigger::Automount(spec) => graph.units[target]
                            .mount
                            .as_ref()
                            .is_some_and(|mount| mount.where_ == spec.path),
                        _ => graph.units[target].kind.is_service(),
                    })
                    .ok_or_else(|| {
                        invalid(format!(
                            "{}: unknown or invalid trigger target {}",
                            unit.name, activation.unit
                        ))
                    })?;
                if let Trigger::Socket(socket) = &activation.trigger {
                    if !matches!(
                        graph.units[target].kind,
                        Kind::Simple | Kind::Exec | Kind::Notify | Kind::Forking
                    ) {
                        return Err(invalid(format!(
                            "{}: a socket requires a foreground service",
                            unit.name
                        )));
                    }
                    if socket.accept
                        && !matches!(graph.units[target].kind, Kind::Simple | Kind::Exec)
                    {
                        return Err(invalid(format!(
                            "{}: Accept=yes requires a simple or exec service",
                            unit.name
                        )));
                    }
                    if socket.accept
                        && (graph.units[target].output == ServiceOutput::Console
                            || graph.units[target].restart != Restart::Never)
                    {
                        return Err(invalid(format!(
                            "{}: Accept=yes services cannot use Console=yes or Restart=",
                            unit.name
                        )));
                    }
                    if socket_targets.is_empty() {
                        socket_targets.resize(n, (0, 0));
                    }
                    let (count, accept_mode) = &mut socket_targets[target];
                    let requested_mode = u8::from(socket.accept) + 1;
                    if *accept_mode != 0 && *accept_mode != requested_mode {
                        return Err(invalid(format!(
                            "{}: all sockets for a service must use the same Accept setting",
                            activation.unit
                        )));
                    }
                    *accept_mode = requested_mode;
                    let stream = socket.stream && matches!(socket.address, ListenAddress::Inet(_));
                    listeners.push((&socket.address, stream, compact_unit_id(id)));
                    if usize::from(*count) >= MAX_SERVICE_SOCKETS {
                        return Err(invalid(format!("{}: too many listeners", activation.unit)));
                    }
                    *count += 1;
                }
                graph
                    .triggers
                    .push((compact_unit_id(id), compact_unit_id(target)));
                graph
                    .triggered_by
                    .push((compact_unit_id(target), compact_unit_id(id)));
            }
            resolve(&graph.units, &unit.requires, true, &mut requires_row)
                .map_err(|e| invalid(format!("{}: {e}", unit.name)))?;
            requires_row.try_reserve(4).map_err(io::Error::other)?;
            let containing = |path: &Path| {
                path.ancestors().find_map(|parent| {
                    let index = mounts
                        .binary_search_by_key(&parent, |(candidate, _)| *candidate)
                        .ok()?;
                    Some(mounts[index].1)
                })
            };
            if let Some(spec) = &unit.mount {
                requires_row.extend(
                    spec.where_
                        .parent()
                        .and_then(containing)
                        .map(compact_unit_id),
                );
                requires_row.extend(
                    spec.optional_source_path()
                        .and_then(containing)
                        .map(compact_unit_id),
                );
                requires_row.extend(mapped_by(Path::new(&spec.what)).map(compact_unit_id));
                if spec.is_network() {
                    let network = graph
                        .lookup("network-online.target")
                        .filter(|&target| graph.units[target].kind == Kind::Target)
                        .ok_or_else(|| {
                            invalid(format!(
                                "{}: network mount needs network-online.target",
                                unit.name
                            ))
                        })?;
                    requires_row.push(compact_unit_id(network));
                }
            } else if let Some(spec) = &unit.swap {
                requires_row.extend(containing(&spec.path).map(compact_unit_id));
                requires_row.extend(mapped_by(&spec.path).map(compact_unit_id));
            } else if let Some(spec) = &unit.crypt {
                requires_row.extend(mapped_by(Path::new(&spec.device)).map(compact_unit_id));
                requires_row.extend(containing(&spec.key).map(compact_unit_id));
                requires_row.extend(devices_ready.map(compact_unit_id));
            } else if let Some(Activation {
                trigger: Trigger::Automount(spec),
                ..
            }) = unit.activation.as_deref()
            {
                requires_row.extend(spec.path.parent().and_then(containing).map(compact_unit_id));
            }
            if unit.kind.is_storage_job() {
                requires_row.sort_unstable();
                requires_row.dedup();
            }
            graph.requires.push_row(&requires_row)?;
            resolve(&graph.units, &unit.wants, false, &mut wants_row)?;
            graph.wants.push_row(&wants_row)?;
            // Rynit gives both dependency types an implicit start order. A soft
            // dependency may fail while still releasing that ordering edge.
            resolve(&graph.units, &unit.after, false, &mut order_row)?;
            let before = before_predecessors
                .as_ref()
                .map_or(&[][..], |predecessors| &predecessors[id]);
            let additional = requires_row.len() + wants_row.len() + before.len();
            order_row
                .try_reserve(additional)
                .map_err(io::Error::other)?;
            order_row.extend(&requires_row);
            order_row.extend(&wants_row);
            order_row.extend(before);
            order_row.sort_unstable();
            order_row.dedup();
            graph.prerequisites.push_row(&order_row)?;
        }

        // Sort one contiguous scratch list and check neighbors instead of
        // allocating a tree node for each configured listener.
        listeners.sort_unstable_by(|left, right| {
            left.0
                .cmp(right.0)
                .then_with(|| left.1.cmp(&right.1))
                .then_with(|| left.2.cmp(&right.2))
        });
        if let Some(duplicate) = listeners
            .windows(2)
            .find(|pair| pair[0].0 == pair[1].0 && pair[0].1 == pair[1].1)
        {
            let id = usize::from(duplicate[1].2);
            return Err(invalid(format!(
                "{}: duplicate listening address",
                graph.units[id].name
            )));
        }

        graph.triggered_by.sort_unstable();
        graph.required_by = Adjacency::reverse(n, &graph.requires)?;
        graph.dependents = Adjacency::reverse(n, &graph.prerequisites)?;
        let mut trigger_prerequisite_updates = try_vec_with_capacity(graph.triggers.len())?;
        let mut trigger_dependent_appends = try_vec_with_capacity(graph.triggers.len())?;
        for &(compact_watch, compact_target) in &graph.triggers {
            let watch = usize::from(compact_watch);
            let target = usize::from(compact_target);
            if matches!(graph.units[watch].kind, Kind::Socket | Kind::Automount)
                && graph.prerequisites[target]
                    .binary_search(&compact_unit_id(watch))
                    .is_err()
            {
                trigger_prerequisite_updates.push((target, compact_unit_id(watch), false));
                trigger_dependent_appends.push((watch, compact_unit_id(target)));
            }
        }
        trigger_prerequisite_updates.sort_unstable_by_key(|&(row, value, _)| (row, value));
        trigger_dependent_appends.sort_unstable_by_key(|&(row, value)| (row, value));
        graph
            .prerequisites
            .insert_sorted_pairs(&trigger_prerequisite_updates)?;
        graph.dependents.append_pairs(&trigger_dependent_appends)?;
        graph.build_order()?;
        Ok(graph)
    }

    fn build_order(&mut self) -> io::Result<()> {
        let n = self.units.len();
        self.topo.clear();
        let mut remaining = try_vec_with_capacity(n)?;
        let mut ready = try_vec_with_capacity(n)?;
        for (id, prerequisites) in self.prerequisites.iter().enumerate() {
            let count = prerequisites.len() as u16;
            remaining.push(count);
            if count == 0 {
                ready.push(compact_unit_id(id));
            }
        }
        while let Some(compact_id) = ready.pop() {
            let id = usize::from(compact_id);
            self.topo.push(compact_id);
            for &next in &self.dependents[id] {
                let next = usize::from(next);
                remaining[next] -= 1;
                if remaining[next] == 0 {
                    ready.push(compact_unit_id(next));
                }
            }
        }
        if self.topo.len() != n {
            let examples = (0..n)
                .filter(|&id| remaining[id] > 0)
                .take(8)
                .map(|id| &*self.units[id].name)
                .collect::<Vec<_>>();
            return Err(invalid(format!(
                "dependency cycle prevents ordering: {}",
                examples.join(", ")
            )));
        }
        self.update_ranks()
    }

    fn update_ranks(&mut self) -> io::Result<()> {
        for &compact_id in self.topo.iter().rev() {
            let id = usize::from(compact_id);
            let downstream = self.dependents[id]
                .iter()
                .map(|&next| self.rank[usize::from(next)])
                .max()
                .unwrap_or(0);
            self.rank[id] = self.units[id]
                .cost_ms
                .checked_add(downstream)
                .ok_or_else(|| invalid("critical path overflows"))?;
        }
        Ok(())
    }

    pub fn trigger_target(&self, watcher: usize) -> Option<usize> {
        self.trigger_target_id(watcher).map(usize::from)
    }

    fn trigger_target_id(&self, watcher: usize) -> Option<u16> {
        let watcher = u16::try_from(watcher).ok()?;
        let position = self
            .triggers
            .binary_search_by_key(&watcher, |&(source, _)| source)
            .ok()?;
        Some(self.triggers[position].1)
    }

    pub fn triggered_by(&self, service: usize) -> impl ExactSizeIterator<Item = usize> + '_ {
        let (start, end) = self.triggered_by_bounds(service);
        let entries = &self.triggered_by[start..end];
        entries.iter().map(|&(_, watcher)| usize::from(watcher))
    }

    pub(crate) fn triggered_by_bounds(&self, service: usize) -> (usize, usize) {
        let Ok(service) = u16::try_from(service) else {
            return (0, 0);
        };
        let start = self
            .triggered_by
            .partition_point(|&(target, _)| target < service);
        let end =
            self.triggered_by[start..].partition_point(|&(target, _)| target == service) + start;
        (start, end)
    }

    pub(crate) fn triggered_by_at(&self, index: usize) -> usize {
        usize::from(self.triggered_by[index].1)
    }

    pub fn automount_for(&self, mount: usize) -> Option<usize> {
        self.triggered_by(mount)
            .find(|&id| self.units[id].kind == Kind::Automount)
    }

    pub fn lookup(&self, name: &str) -> Option<usize> {
        self.units
            .binary_search_by(|unit| unit.name.as_str().cmp(name))
            .ok()
    }
}

fn unit_files(dirs: &[PathBuf], owner: u32) -> io::Result<BTreeMap<String, PathBuf>> {
    let mut files = BTreeMap::new();
    for dir in dirs {
        match validate_path(dir, owner, true) {
            Ok(()) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
            Err(err) => return Err(err),
        }
        // Check the immediate parent so an unprivileged user cannot replace the unit directory.
        if let Some(parent) = dir.parent().filter(|path| !path.as_os_str().is_empty()) {
            validate_path(parent, owner, true)?;
        }
        for (index, entry) in fs::read_dir(dir)?.enumerate() {
            if index >= MAX_UNITS * 2 {
                return Err(invalid("too many directory entries"));
            }
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if valid_name(&name) {
                files.insert(name, entry.path());
                if files.len() > MAX_UNITS {
                    return Err(invalid("too many units"));
                }
            }
        }
    }
    Ok(files)
}

pub fn system_dirs() -> Vec<PathBuf> {
    [
        "/usr/lib/rynit/system",
        "/etc/rynit/migrated",
        "/etc/rynit/system",
    ]
    .into_iter()
    .map(PathBuf::from)
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_file_buffer_reservation_returns_capacity_errors() {
        assert!(reserve_account_buffer(8).unwrap().capacity() >= 8);
        assert!(reserve_account_buffer(u64::MAX).is_err());
    }

    #[test]
    fn inline_environment_redaction_handles_quoted_and_malformed_values() {
        let source = concat!(
            "# Environment=COMMENTED=unchanged\n",
            "[Service]\n",
            "Environment=API_TOKEN=secret \"SESSION_KEY=secret with spaces\" NORMAL=visible\n",
            "Environment = escaped=secret\\ value\r\n",
            "Environment=unterminated\"quote\n",
            "EnvironmentFile=/run/worker.env\n",
            "ExecStart=/usr/bin/worker --token=review-me\n",
            "Environment=\n",
        );

        let redacted = try_redact_inline_environment(source).unwrap();
        assert_eq!(redact_inline_environment(source), redacted);
        assert_eq!(
            redacted,
            concat!(
                "# Environment=COMMENTED=unchanged\n",
                "[Service]\n",
                "Environment=API_TOKEN=[REDACTED] SESSION_KEY=[REDACTED] NORMAL=[REDACTED]\n",
                "Environment = escaped=[REDACTED]\r\n",
                "Environment=[REDACTED]\n",
                "EnvironmentFile=/run/worker.env\n",
                "ExecStart=/usr/bin/worker --token=review-me\n",
                "Environment=\n",
            )
        );
        for secret in ["secret", "visible"] {
            assert!(!redacted.contains(secret));
        }
    }

    fn compact_test_id(id: usize) -> u16 {
        u16::try_from(id).unwrap()
    }

    fn compact_test_ids<const N: usize>(ids: [usize; N]) -> [u16; N] {
        ids.map(compact_test_id)
    }

    #[test]
    fn supplementary_group_clones_share_storage_and_empty_policy_allocates_nothing() {
        let empty = SupplementaryGroups::default();
        assert!(empty.0.is_none());
        assert_eq!(
            std::mem::size_of::<SupplementaryGroups>(),
            2 * std::mem::size_of::<usize>()
        );

        let groups: SupplementaryGroups = vec![1234, 2345].into();
        let cloned = groups.clone();
        assert!(Arc::ptr_eq(
            groups.0.as_ref().unwrap(),
            cloned.0.as_ref().unwrap()
        ));
        assert_eq!(cloned.as_slice(), &[1234, 2345]);
    }

    #[test]
    fn adjacency_rows_merge_in_order_and_preserve_deferred_edges() {
        let mut edges = Adjacency::from_rows(vec![vec![2, 9], vec![1, 7], vec![3, 5]]).unwrap();
        edges.merge_row(1, &[2, 7]).unwrap();
        edges
            .insert_sorted_pairs(&[(0, 5, false), (1, 3, false), (2, 4, true)])
            .unwrap();

        assert_eq!(edges[0], [2, 5, 9]);
        assert_eq!(edges[1], [1, 2, 3, 7]);
        assert_eq!(edges[2], [3, 4, 5]);
        assert_eq!(edges.edge_count(), 10);
    }

    #[test]
    fn adjacency_sorted_batch_merges_multiple_edges_per_row() {
        let mut edges = Adjacency::from_rows(vec![vec![1, 4, 9], vec![2, 8]]).unwrap();
        edges
            .insert_sorted_pairs(&[
                (0, 0, false),
                (0, 4, false),
                (0, 7, false),
                (1, 5, true),
                (1, 6, true),
            ])
            .unwrap();

        assert_eq!(edges[0], [0, 1, 4, 7, 9]);
        assert_eq!(edges[1], [2, 5, 6, 8]);
    }

    #[test]
    fn imported_units_load_below_native_admin_overrides() {
        use std::time::{SystemTime, UNIX_EPOCH};

        let root = std::env::temp_dir().join(format!(
            "rynit-unit-priority-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let vendor = root.join("vendor");
        let migrated = root.join("migrated");
        let native = root.join("native");
        for (directory, command) in [
            (&vendor, "/usr/bin/vendor"),
            (&migrated, "/usr/bin/migrated"),
            (&native, "/usr/bin/native"),
        ] {
            fs::create_dir(directory).unwrap();
            fs::write(
                directory.join("example.service"),
                format!("[Service]\nType=exec\nExecStart={command}\n"),
            )
            .unwrap();
        }
        let directories = vec![vendor, migrated, native.clone()];
        let files = unit_files(&directories, rustix::process::geteuid().as_raw()).unwrap();
        assert_eq!(files["example.service"], native.join("example.service"));
        assert_eq!(
            system_dirs(),
            [
                PathBuf::from("/usr/lib/rynit/system"),
                PathBuf::from("/etc/rynit/migrated"),
                PathBuf::from("/etc/rynit/system"),
            ]
        );
        fs::remove_dir_all(root).unwrap();
    }

    fn fixture_accounts() -> AccountResolver {
        AccountResolver {
            users: Some(
                parse_passwd("worker:x:1234:1234:Worker:/var/lib/worker:/usr/bin/nologin\n")
                    .unwrap(),
            ),
            groups: Some(parse_group("workers:x:1234:worker\nlogs:x:2345:worker\n").unwrap()),
        }
    }

    #[test]
    fn default_group_ids_checks_the_limit_before_copying_and_keeps_order() {
        let groups = (100..131).collect::<BTreeSet<_>>();
        let gids = default_group_ids(Some(&groups), 99).unwrap();
        assert_eq!(gids.len(), MAX_SUPPLEMENTARY_GROUPS);
        assert!(gids.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(gids[0], 99);

        let groups = (100..132).collect::<BTreeSet<_>>();
        assert_eq!(default_group_ids(Some(&groups), 100).unwrap().len(), 32);
        assert!(default_group_ids(Some(&groups), 99).is_err());
        assert_eq!(default_group_ids(None, 42).unwrap(), [42]);
    }

    #[test]
    fn named_service_credentials_resolve_from_local_account_records() {
        let mut accounts = fixture_accounts();
        let unit = Unit::parse_with_accounts(
            "worker.service",
            "[Service]\nExecStart=/usr/bin/true\nUser=worker\nGroup=workers\nSupplementaryGroups=logs workers\n",
            PathBuf::new(),
            &mut accounts,
        )
        .unwrap();
        assert_eq!(unit.uid, Some(1234));
        assert_eq!(unit.gid, Some(1234));
        assert_eq!(unit.supplementary_groups.as_slice(), &[1234, 2345]);

        let mut accounts = fixture_accounts();
        let defaults = Unit::parse_with_accounts(
            "worker.service",
            "[Service]\nExecStart=/usr/bin/true\nSupplementaryGroups=logs\nUser=worker\n",
            PathBuf::new(),
            &mut accounts,
        )
        .unwrap();
        assert_eq!(defaults.gid, Some(1234));
        assert_eq!(defaults.supplementary_groups.as_slice(), &[1234, 2345]);

        let mut accounts = fixture_accounts();
        let root_group = Unit::parse_with_accounts(
            "worker.service",
            "[Service]\nExecStart=/usr/bin/true\nGroup=workers\n",
            PathBuf::new(),
            &mut accounts,
        )
        .unwrap();
        assert_eq!(root_group.uid, None);
        assert_eq!(root_group.gid, Some(1234));

        let mut accounts = fixture_accounts();
        let reset = Unit::parse_with_accounts(
            "worker.service",
            "[Service]\nExecStart=/usr/bin/true\nUser=worker\nSupplementaryGroups=logs\nSupplementaryGroups=\n",
            PathBuf::new(),
            &mut accounts,
        )
        .unwrap();
        assert_eq!(reset.supplementary_groups.as_slice(), &[1234, 2345]);

        for invalid_record in [
            "worker:x:not-a-number:1234:Worker:/var/lib/worker:/usr/bin/nologin\n",
            "duplicate:x:10:10:a:/a:/bin/false\nduplicate:x:11:11:b:/b:/bin/false\n",
        ] {
            if invalid_record.starts_with("duplicate") {
                assert!(parse_passwd(invalid_record).is_err());
            } else {
                assert!(parse_passwd(invalid_record).unwrap().by_name.is_empty());
            }
        }
        let mut accounts = fixture_accounts();
        assert!(
            Unit::parse_with_accounts(
                "worker.service",
                "[Service]\nExecStart=/usr/bin/true\nUser=missing\nGroup=workers\n",
                PathBuf::new(),
                &mut accounts,
            )
            .is_err()
        );
    }

    #[test]
    fn environment_files_are_bounded_owned_and_optional_only_when_missing() {
        use std::os::unix::fs::PermissionsExt;

        let root = std::env::temp_dir().join(format!(
            "rynit-env-file-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let file = root.join("worker.env");
        std::fs::write(
            &file,
            "# comment\nPLAIN=two words\nDOUBLE=\"double value\"\nSINGLE='single value'\nESCAPED=space\\ value\nPLAIN=last\n",
        )
        .unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
        let owner = rustix::process::geteuid().as_raw();
        let loaded = load_environment_files(
            &[
                EnvironmentFile {
                    path: file.clone(),
                    optional: false,
                },
                EnvironmentFile {
                    path: root.join("optional.env"),
                    optional: true,
                },
            ],
            owner,
        )
        .unwrap();
        assert_eq!(loaded["PLAIN"], "last");
        assert_eq!(loaded["DOUBLE"], "double value");
        assert_eq!(loaded["SINGLE"], "single value");
        assert_eq!(loaded["ESCAPED"], "space value");
        assert!(
            load_environment_files(
                &[EnvironmentFile {
                    path: file.clone(),
                    optional: false,
                }],
                owner ^ 1,
            )
            .is_err()
        );
        assert!(
            load_environment_files(
                &[EnvironmentFile {
                    path: root.join("required.env"),
                    optional: false,
                }],
                owner,
            )
            .is_err()
        );

        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o666)).unwrap();
        assert!(
            load_environment_files(
                &[EnvironmentFile {
                    path: file.clone(),
                    optional: false,
                }],
                owner,
            )
            .is_err()
        );
        assert!(
            load_environment_files(
                &[EnvironmentFile {
                    path: file.clone(),
                    optional: true,
                }],
                owner,
            )
            .is_err()
        );
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
        let link = root.join("worker-link.env");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(
            load_environment_files(
                &[EnvironmentFile {
                    path: link,
                    optional: false,
                }],
                owner,
            )
            .is_err()
        );
        std::fs::write(&file, "RYNIT_NOTIFY_FD=9\n").unwrap();
        assert!(
            load_environment_files(
                &[EnvironmentFile {
                    path: file,
                    optional: false,
                }],
                owner,
            )
            .is_err()
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn environment_file_directives_validate_paths_and_reserved_names() {
        let unit = parse(
            "worker.service",
            "[Service]\nExecStart=/usr/bin/true\nEnvironmentFile=/etc/default/worker\nEnvironmentFile=-\"/run/optional env\"\n",
        );
        assert_eq!(unit.environment_files.len(), 2);
        assert!(!unit.environment_files[0].optional);
        assert!(unit.environment_files[1].optional);
        assert_eq!(
            unit.environment_files[1].path,
            PathBuf::from("/run/optional env")
        );
        for (name, contents) in [
            (
                "relative.service",
                "[Service]\nExecStart=/usr/bin/true\nEnvironmentFile=relative.env\n",
            ),
            (
                "reserved.service",
                "[Service]\nExecStart=/usr/bin/true\nEnvironment=RYNIT_NOTIFY_FD=9\n",
            ),
            (
                "target.target",
                "[Unit]\nEnvironmentFile=/etc/default/target\n",
            ),
        ] {
            assert!(Unit::parse(name, contents, PathBuf::new()).is_err());
        }
        assert!(environment_file_value("\"unterminated").is_err());
        assert!(environment_file_value("\"value\" trailing").is_err());
        assert!(environment_file_value("plain\"quoted\"").is_err());
        assert!(valid_environment_key("A_1"));
        assert!(!valid_environment_key("1A"));
        assert!(reserved_environment_key("RYNIT_LISTEN_FDS"));
        assert!(reserved_environment_key("RYNIT_CGROUP"));
    }

    #[test]
    fn path_conditions_support_negation_reset_and_absolute_paths() {
        let unit = parse(
            "condition.service",
            "[Unit]\nConditionPathExists=/etc/first\nConditionPathExists=!\"/run/optional path\"\n[Service]\nExecStart=/usr/bin/true\n",
        );
        assert_eq!(unit.path_conditions.len(), 2);
        assert_eq!(unit.path_conditions[0].path, PathBuf::from("/etc/first"));
        assert!(!unit.path_conditions[0].negate);
        assert_eq!(
            unit.path_conditions[1].path,
            PathBuf::from("/run/optional path")
        );
        assert!(unit.path_conditions[1].negate);
        let reset = parse(
            "condition.service",
            "[Unit]\nConditionPathExists=/etc/first\nConditionPathExists=\n[Service]\nExecStart=/usr/bin/true\n",
        );
        assert!(reset.path_conditions.is_empty());
        assert!(
            Unit::parse(
                "condition.service",
                "[Unit]\nConditionPathExists=relative\n[Service]\nExecStart=/usr/bin/true\n",
                PathBuf::new(),
            )
            .is_err()
        );
        assert!(
            Unit::parse(
                "condition.target",
                "[Unit]\nConditionPathExists=/etc/ready\n",
                PathBuf::new(),
            )
            .is_err()
        );
    }

    #[test]
    fn validates_mount_namespace_paths_and_read_only_privileges() {
        let parse = |settings: &str| {
            Unit::parse(
                "isolated.service",
                &format!("[Service]\nExecStart=/bin/true\n{settings}"),
                PathBuf::new(),
            )
        };
        assert!(
            parse("PrivateMounts=no\nPrivateTmp=no\nReadOnlyPaths=")
                .unwrap()
                .mount_namespace
                .is_none()
        );
        let mount = parse("PrivateMounts=yes").unwrap().mount_namespace.unwrap();
        assert!(!mount.private_tmp && mount.read_only.is_empty());
        let mount = parse("User=123\nGroup=123\nPrivateTmp=yes\nReadOnlyPaths=\"/var/data with spaces\" /usr /usr")
            .unwrap().mount_namespace.unwrap();
        assert!(mount.private_tmp);
        assert_eq!(
            mount.read_only,
            [
                PathBuf::from("/usr"),
                PathBuf::from("/var/data with spaces")
            ]
        );
        assert!(parse("CapabilityBoundingSet=\nReadOnlyPaths=/usr").is_ok());
        for invalid in [
            "ReadOnlyPaths=/usr",
            "CapabilityBoundingSet=CAP_SYS_ADMIN\nReadOnlyPaths=/usr",
            "User=123\nGroup=123\nCapabilityBoundingSet=CAP_SYS_ADMIN\nAmbientCapabilities=CAP_SYS_ADMIN\nReadOnlyPaths=/usr",
            "User=123\nGroup=123\nNoNewPrivileges=no\nReadOnlyPaths=/usr",
            "CapabilityBoundingSet=\nReadOnlyPaths=/",
            "CapabilityBoundingSet=\nReadOnlyPaths=/var/../usr",
            "CapabilityBoundingSet=\nReadOnlyPaths=relative",
            "CapabilityBoundingSet=\nPrivateTmp=yes\nReadOnlyPaths=/var/tmp/reports",
        ] {
            assert!(parse(invalid).is_err(), "accepted {invalid}");
        }
    }

    #[test]
    fn zram_size_requires_an_aligned_capacity_and_zram_device() {
        let unit = Unit::parse(
            "test.swap",
            "[Swap]\nWhat=/dev/zram0\nZramSize=256M",
            PathBuf::new(),
        )
        .unwrap();
        assert_eq!(unit.swap.unwrap().zram_bytes, Some(268_435_456));
        for (path, size) in [
            ("/dev/vdb", "32M"),
            ("/dev/zram0", "1048577"),
            ("/dev/zram0", "infinity"),
        ] {
            let body = format!("[Swap]\nWhat={path}\nZramSize={size}");
            assert!(Unit::parse("test.swap", &body, PathBuf::new()).is_err());
        }
    }

    fn parse(name: &str, body: &str) -> Unit {
        Unit::parse(name, body, PathBuf::new()).unwrap()
    }

    #[test]
    fn enabled_units_match_full_compilation_with_explicit_and_implicit_socket_ordering() {
        for after in ["", "After=a.socket\n"] {
            for target_name in ["b.target", "zz.target"] {
                let socket = parse(
                    "a.socket",
                    "[Socket]\nListenStream=unix:listener\nService=listen.service",
                );
                let service = parse(
                    "listen.service",
                    &format!("[Unit]\n{after}[Service]\nExecStart=/usr/bin/true"),
                );
                let existing = parse("ordered.target", "[Unit]\nAfter=a.socket");
                let mut target = parse(
                    target_name,
                    "[Unit]\nWants=ordered.target\nAfter=listen.service",
                );
                let enabled = [
                    "missing.service",
                    "a.socket",
                    "listen.service",
                    "ordered.target",
                    target_name,
                ]
                .map(str::to_owned);
                let incremental = Graph::compile(vec![
                    target.clone(),
                    existing.clone(),
                    service.clone(),
                    socket.clone(),
                ])
                .unwrap()
                .with_enabled_units(target_name, &enabled)
                .unwrap();

                target
                    .wants
                    .extend(enabled.into_iter().filter(|name| name != target_name));
                let compiled = Graph::compile(vec![target, existing, service, socket]).unwrap();
                assert_eq!(incremental, compiled);
            }
        }
    }

    #[test]
    fn bulk_enabled_unit_merge_matches_full_compilation_for_unsorted_duplicates() {
        let target = parse("default.target", "[Unit]\nDescription=Default");
        let mut units = Vec::with_capacity(514);
        units.push(target.clone());
        units.extend((0..512).map(|index| {
            parse(
                &format!("service-{index:04}.service"),
                "[Service]\nExecStart=/usr/bin/true",
            )
        }));
        let mut enabled = (0..512)
            .rev()
            .map(|index| format!("service-{index:04}.service"))
            .collect::<Vec<_>>();
        enabled.extend([
            "service-0511.service".into(),
            "missing.service".into(),
            "service-0127.service".into(),
        ]);

        let incremental = Graph::compile(units.clone())
            .unwrap()
            .with_enabled_units("default.target", &enabled)
            .unwrap();
        let mut full_units = units;
        full_units[0].wants.extend(
            enabled
                .iter()
                .filter(|name| name.as_str() != "default.target")
                .cloned(),
        );
        let compiled = Graph::compile(full_units).unwrap();
        assert_eq!(incremental, compiled);
    }

    #[test]
    fn enabled_units_preserve_generated_storage_dependencies_and_check_cycles() {
        let graph = || {
            Graph::compile(vec![
                parse("default.target", "[Unit]\nDescription=Default"),
                parse(
                    "data.crypt",
                    "[Crypt]\nWhat=/dev/vdb\nKeyFile=/etc/keys/data",
                ),
                parse("cycle.target", "[Unit]\nAfter=default.target"),
            ])
            .unwrap()
        };
        let configured = graph()
            .with_enabled_units("default.target", &["data.crypt".into()])
            .unwrap();
        let target = configured.lookup("default.target").unwrap();
        let crypt = configured.lookup("data.crypt").unwrap();
        let helper = configured.lookup("rynit-device-mapper.service").unwrap();
        assert_eq!(configured.wants[target], [compact_test_id(crypt)]);
        assert_eq!(configured.requires[crypt], [compact_test_id(helper)]);

        let error = graph()
            .with_enabled_units("default.target", &["cycle.target".into()])
            .unwrap_err();
        assert!(error.to_string().contains("dependency cycle"));
    }

    #[test]
    fn simple_and_exec_service_types_keep_distinct_readiness_identity() {
        let simple = parse(
            "simple.service",
            "[Service]\nType=simple\nExecStart=/usr/bin/true",
        );
        let exec = parse(
            "exec.service",
            "[Service]\nType=exec\nExecStart=/usr/bin/true",
        );
        let default = parse("default.service", "[Service]\nExecStart=/usr/bin/true");

        assert_eq!(simple.kind, Kind::Simple);
        assert_eq!(simple.kind.service_type(), Some("simple"));
        assert_eq!(exec.kind, Kind::Exec);
        assert_eq!(exec.kind.service_type(), Some("exec"));
        assert_eq!(default.kind, Kind::Simple);
    }

    #[test]
    fn unsupported_unit_suffixes_and_service_types_are_rejected() {
        for name in ["worker.unknown", "worker.slice", "worker.scope"] {
            assert!(
                Unit::parse(name, "[Service]\nExecStart=/usr/bin/true", PathBuf::new()).is_err()
            );
        }

        assert!(
            Unit::parse(
                "worker.service",
                "[Service]\nType=dbus\nExecStart=/usr/bin/true",
                PathBuf::new(),
            )
            .is_err()
        );
    }

    #[test]
    fn command_arguments_do_not_run_a_shell() {
        assert_eq!(
            arguments(r#"/bin/echo 'hello world' "" \$HOME"#).unwrap(),
            ["/bin/echo", "hello world", "", "$HOME"]
        );
        assert!(arguments("/bin/echo '").is_err());
    }

    #[test]
    fn restart_conditions_parse_and_reject_oneshot_success_restarts() {
        for (policy, expected) in [
            ("no", Restart::Never),
            ("on-failure", Restart::Failure),
            ("always", Restart::Always),
            ("on-success", Restart::Success),
            ("on-abnormal", Restart::Abnormal),
            ("on-abort", Restart::Abort),
            ("on-watchdog", Restart::Watchdog),
        ] {
            let body = format!("[Service]\nExecStart=/usr/bin/true\nRestart={policy}\n");
            assert_eq!(
                Unit::parse("restart.service", &body, PathBuf::new())
                    .unwrap()
                    .restart,
                expected,
                "policy {policy}"
            );
        }
        for policy in ["always", "on-success"] {
            let body =
                format!("[Service]\nType=oneshot\nExecStart=/usr/bin/true\nRestart={policy}\n");
            assert!(
                Unit::parse("restart.service", &body, PathBuf::new()).is_err(),
                "oneshot accepted Restart={policy}"
            );
        }
    }

    #[test]
    fn restart_delay_is_bounded_and_defaults_to_existing_backoff() {
        let default = parse(
            "restart-delay.service",
            "[Service]\nExecStart=/usr/bin/true\n",
        );
        assert_eq!(default.restart_delay_ms, 100);

        for (value, expected) in [("25ms", 25), ("2s", 2_000), ("900", 900_000)] {
            let body = format!("[Service]\nExecStart=/usr/bin/true\nRestartSec={value}\n");
            assert_eq!(
                parse("restart-delay.service", &body).restart_delay_ms,
                expected,
                "RestartSec={value}"
            );
        }
        for value in ["0", "901s", "invalid"] {
            let body = format!("[Service]\nExecStart=/usr/bin/true\nRestartSec={value}\n");
            assert!(
                Unit::parse("restart-delay.service", &body, PathBuf::new()).is_err(),
                "accepted RestartSec={value}"
            );
        }
    }

    #[test]
    fn restart_budget_defaults_are_configurable_and_bounded() {
        let default = parse(
            "restart-budget.service",
            "[Service]\nExecStart=/usr/bin/true\n",
        );
        assert_eq!(default.restart_limit_burst, 6);
        assert_eq!(default.restart_reset_ms, 60_000);
        assert_eq!(default.restart_max_delay_ms, 900_000);

        let configured = parse(
            "restart-budget.service",
            concat!(
                "[Service]\nExecStart=/usr/bin/true\n",
                "RestartLimitBurst=12\nRestartResetSec=45s\nRestartMaxDelaySec=3s\n",
            ),
        );
        assert_eq!(configured.restart_limit_burst, 12);
        assert_eq!(configured.restart_reset_ms, 45_000);
        assert_eq!(configured.restart_max_delay_ms, 3_000);

        for (key, value) in [
            ("RestartLimitBurst", "65"),
            ("RestartLimitBurst", "not-a-number"),
            ("RestartResetSec", "0"),
            ("RestartResetSec", "901s"),
            ("RestartMaxDelaySec", "0"),
            ("RestartMaxDelaySec", "901s"),
        ] {
            let body = format!("[Service]\nExecStart=/usr/bin/true\n{key}={value}\n");
            assert!(
                Unit::parse("restart-budget.service", &body, PathBuf::new()).is_err(),
                "accepted {key}={value}"
            );
        }
        let disabled = parse(
            "restart-budget.service",
            "[Service]\nExecStart=/usr/bin/true\nRestartLimitBurst=0\n",
        );
        assert_eq!(disabled.restart_limit_burst, 0);
    }

    #[test]
    fn exec_reload_is_a_direct_absolute_command() {
        let unit = parse(
            "a.service",
            "[Service]\nExecStart=/usr/bin/sleep 30\nExecReload=/usr/bin/echo reload\n",
        );
        assert_eq!(unit.reload_command, ["/usr/bin/echo", "reload"]);
        assert!(
            Unit::parse(
                "a.service",
                "[Service]\nExecStart=/usr/bin/true\nExecReload=echo reload\n",
                PathBuf::new(),
            )
            .is_err()
        );
    }

    #[test]
    fn exec_start_pre_is_ordered_bounded_and_uses_direct_commands() {
        let unit = parse(
            "a.service",
            "[Service]\nExecStart=/usr/bin/true\nExecStartPre=/usr/bin/echo prepare\nExecStartPre=/usr/bin/test -e /run/ready\n",
        );
        assert_eq!(
            unit.start_pre,
            [
                vec!["/usr/bin/echo", "prepare"],
                vec!["/usr/bin/test", "-e", "/run/ready"]
            ]
        );
        assert!(
            Unit::parse(
                "a.service",
                "[Service]\nExecStart=/usr/bin/true\nExecStartPre=echo prepare\n",
                PathBuf::new(),
            )
            .is_err()
        );
        assert!(
            Unit::parse(
                "a.target",
                "[Unit]\nExecStartPre=/usr/bin/true\n",
                PathBuf::new(),
            )
            .is_err()
        );
    }

    #[test]
    fn exec_start_post_is_ordered_bounded_and_uses_direct_commands() {
        let unit = parse(
            "a.service",
            "[Service]\nExecStart=/usr/bin/true\nExecStartPost=/usr/bin/echo ready\nExecStartPost=/usr/bin/test -e /run/ready\n",
        );
        assert_eq!(
            unit.start_post,
            [
                vec!["/usr/bin/echo", "ready"],
                vec!["/usr/bin/test", "-e", "/run/ready"]
            ]
        );
        assert!(
            Unit::parse(
                "a.service",
                "[Service]\nExecStart=/usr/bin/true\nExecStartPost=echo ready\n",
                PathBuf::new(),
            )
            .is_err()
        );
        assert!(
            Unit::parse(
                "a.target",
                "[Unit]\nExecStartPost=/usr/bin/true\n",
                PathBuf::new(),
            )
            .is_err()
        );
    }

    #[test]
    fn exec_stop_is_ordered_bounded_and_remain_after_exit_is_oneshot_only() {
        let unit = parse(
            "cleanup.service",
            "[Service]\nType=oneshot\nExecStart=/usr/bin/true\nExecStop=/usr/bin/echo first\nExecStop=/usr/bin/test -e /run/ready\nRemainAfterExit=yes\n",
        );
        assert_eq!(
            unit.stop_command,
            [
                vec!["/usr/bin/echo", "first"],
                vec!["/usr/bin/test", "-e", "/run/ready"]
            ]
        );
        assert!(unit.remain_after_exit);
        assert!(!parse("ordinary.service", "[Service]\nExecStart=/usr/bin/true").remain_after_exit);

        for body in [
            "[Service]\nType=oneshot\nExecStart=/usr/bin/true\nExecStop=relative-command\n",
            "[Service]\nType=simple\nExecStart=/usr/bin/true\nRemainAfterExit=yes\n",
            "[Service]\nType=oneshot\nExecStart=/usr/bin/true\nRemainAfterExit=maybe\n",
        ] {
            assert!(Unit::parse("invalid.service", body, PathBuf::new()).is_err());
        }
        let commands = (0..17)
            .map(|_| "ExecStop=/usr/bin/true\n")
            .collect::<String>();
        assert!(
            Unit::parse(
                "too-many.service",
                &format!("[Service]\nType=oneshot\nExecStart=/usr/bin/true\n{commands}"),
                PathBuf::new(),
            )
            .is_err()
        );
    }

    #[test]
    fn resource_limits_are_sparse_and_preserve_legacy_hashes() {
        use std::hash::{DefaultHasher, Hash, Hasher};
        #[derive(Hash)]
        struct LegacyLimits {
            values: [u64; 8],
            present: u8,
        }
        let digest = |value: &dyn Fn(&mut DefaultHasher)| {
            let mut hasher = DefaultHasher::new();
            value(&mut hasher);
            hasher.finish()
        };
        let mut limits = ResourceLimits::default();
        assert!(limits.inner.is_none());
        assert_eq!(limits.as_array(), [None; 4]);
        let mut legacy = LegacyLimits {
            values: [0; 8],
            present: 0,
        };
        assert_eq!(digest(&|h| limits.hash(h)), digest(&|h| legacy.hash(h)));
        limits.set(1, Some((0, 0)));
        limits.set(3, Some((8, u64::MAX)));
        legacy.values[6] = 8;
        legacy.values[7] = u64::MAX;
        legacy.present = 0b1010;
        assert_eq!(limits.get(1), Some((0, 0)));
        assert_eq!(limits.get(3), Some((8, u64::MAX)));
        assert_eq!(digest(&|h| limits.hash(h)), digest(&|h| legacy.hash(h)));
        limits.set(1, None);
        limits.set(3, None);
        assert!(limits.inner.is_none());
        assert_eq!(limits, ResourceLimits::default());
        assert_eq!(limits.get(4), None);
    }

    #[test]
    fn resource_limits_validate_pairs_and_overflow() {
        let unit = parse(
            "a.service",
            "[Service]\nExecStart=/bin/true\nLimitNOFILE=32:48\nLimitCORE=0\nLimitAS=256M\nLimitNPROC=10:infinity",
        );
        assert_eq!(
            unit.resource_limits.as_array(),
            [
                Some((32, 48)),
                Some((0, 0)),
                Some((268_435_456, 268_435_456)),
                Some((10, u64::MAX))
            ]
        );
        for value in [
            "",
            "1:",
            ":1",
            "2:1",
            "infinity:2",
            "1:2:3",
            "18446744073709551615",
            "18446744073709551615T",
            "-1",
        ] {
            assert!(resource_limit(value).is_err(), "accepted {value:?}");
        }
    }

    #[test]
    fn supplementary_groups_append_defaults_and_enforce_bounds() {
        let base = "[Service]\nExecStart=/bin/true\nUser=65534\nGroup=65534\n";
        let parse_fixture = |contents: &str| {
            let mut accounts = AccountResolver {
                users: Some(
                    parse_passwd("nobody:x:65534:65534:Nobody:/:/usr/bin/nologin\n").unwrap(),
                ),
                groups: Some(parse_group("nobody:x:65534:\n").unwrap()),
            };
            Unit::parse_with_accounts("a.service", contents, PathBuf::new(), &mut accounts)
        };
        let unit = parse_fixture(&format!(
            "{base}SupplementaryGroups=23456 12345 23456\nSupplementaryGroups=45678"
        ))
        .unwrap();
        assert_eq!(
            unit.supplementary_groups.as_slice(),
            &[12345, 23456, 45678, 65534]
        );
        let reset = parse_fixture(&format!(
            "{base}SupplementaryGroups=12345\nSupplementaryGroups=\n"
        ))
        .unwrap();
        assert_eq!(reset.supplementary_groups.as_slice(), &[65534]);
        let root_unit =
            parse_fixture("[Service]\nExecStart=/bin/true\nSupplementaryGroups=12345\n").unwrap();
        assert_eq!(root_unit.supplementary_groups.as_slice(), &[12345]);
        for contents in [
            format!("{base}SupplementaryGroups=0"),
            format!("{base}SupplementaryGroups=4294967295"),
            format!("{base}SupplementaryGroups=word"),
            format!(
                "{base}SupplementaryGroups={}",
                (1..=33)
                    .map(|v| v.to_string())
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
        ] {
            assert!(parse_fixture(&contents).is_err());
        }
    }

    #[test]
    fn cgroup_controls_validate_weights_and_memory_values() {
        let unit = parse(
            "a.service",
            "[Service]\nExecStart=/bin/true\nCPUWeight=250\nIOWeight=9999\nMemoryMax=64M\nMemoryHigh=48M\nMemoryLow=4M\nMemorySwapMax=0",
        );
        assert_eq!(
            (
                unit.cgroup_limits.cpu_weight(),
                unit.cgroup_limits.io_weight(),
                unit.cgroup_limits.memory_max(),
                unit.cgroup_limits.memory_high(),
                unit.cgroup_limits.memory_low(),
                unit.cgroup_limits.memory_swap_max(),
            ),
            (
                Some(250),
                Some(9999),
                Some(64 * 1024 * 1024),
                Some(48 * 1024 * 1024),
                Some(4 * 1024 * 1024),
                Some(0),
            )
        );
        for definition in [
            "CPUWeight=0",
            "CPUWeight=10001",
            "IOWeight=0",
            "IOWeight=infinity",
            "MemoryMax=18446744073709551615T",
            "MemoryLow=-1",
        ] {
            let contents = format!("[Service]\nExecStart=/bin/true\n{definition}");
            assert!(Unit::parse("bad.service", &contents, PathBuf::new()).is_err());
        }
    }

    #[test]
    fn delegate_is_opt_in_and_service_only() {
        let delegated = Unit::parse(
            "a.service",
            "[Service]\nExecStart=/bin/true\nDelegate=yes",
            PathBuf::new(),
        )
        .unwrap();
        assert!(delegated.delegate);

        let default = Unit::parse(
            "a.service",
            "[Service]\nExecStart=/bin/true\nDelegate=no",
            PathBuf::new(),
        )
        .unwrap();
        assert!(!default.delegate);
        assert!(
            Unit::parse(
                "bad.service",
                "[Service]\nExecStart=/bin/true\nDelegate=auto",
                PathBuf::new(),
            )
            .is_err()
        );
        assert!(Unit::parse("bad.target", "[Service]\nDelegate=yes", PathBuf::new(),).is_err());
    }

    #[test]
    fn affinity_accepts_ranges_and_rejects_invalid_or_empty_masks() {
        let unit = parse(
            "a.service",
            "[Service]\nExecStart=/bin/true\nCPUAffinity=0,2-4 63-65 1023",
        );
        let bits = unit.cpu_affinity.unwrap();
        assert_eq!(
            bits[0],
            (1 << 0) | (1 << 2) | (1 << 3) | (1 << 4) | (1 << 63)
        );
        assert_eq!(bits[1], 3);
        assert_eq!(bits[15], 1 << 63);
        for value in ["", "-1", "2-1", "1024", "0-1024", "a", "1-2-3"] {
            assert!(cpu_affinity(value).is_err(), "accepted {value:?}");
        }
    }

    #[test]
    fn forking_pid_files_are_normalized_confined_and_unique() {
        let definition =
            |path| format!("[Service]\nType=forking\nExecStart=/bin/true\nPIDFile={path}");
        let a = parse("a.service", &definition("/var/run/example.pid"));
        let b = parse("b.service", &definition("example.pid"));
        assert_eq!(a.pid_file.as_deref(), Some(Path::new("/run/example.pid")));
        assert_eq!(
            Graph::compile(vec![a, b]).unwrap_err().to_string(),
            "b.service: duplicate PIDFile path"
        );
        for contents in [
            definition("../outside"),
            definition("/tmp/example.pid"),
            definition("/run/rynit/control"),
            definition("/run"),
            "[Service]\nType=forking\nExecStart=/bin/true".into(),
            "[Service]\nType=exec\nExecStart=/bin/true\nPIDFile=/run/foo".into(),
        ] {
            assert!(Unit::parse("bad.service", &contents, PathBuf::new()).is_err());
        }
    }

    #[test]
    fn graph_indexes_reject_duplicate_mountpoints_and_swap_sources() {
        let mount = |name, path| {
            parse(
                name,
                &format!("[Mount]\nWhat=tmpfs\nWhere={path}\nType=tmpfs"),
            )
        };
        assert_eq!(
            Graph::compile(vec![
                mount("a.mount", "/mnt/shared"),
                mount("b.mount", "/mnt/shared"),
            ])
            .unwrap_err()
            .to_string(),
            "b.mount: duplicate mount point"
        );
        assert_eq!(
            Graph::compile(vec![
                mount("a.mount", "/mnt/z"),
                mount("b.mount", "/mnt/a"),
                mount("c.mount", "/mnt/a"),
                mount("d.mount", "/mnt/z"),
            ])
            .unwrap_err()
            .to_string(),
            "c.mount: duplicate mount point"
        );

        let swap = |name| parse(name, "[Swap]\nWhat=/dev/shared-swap");
        assert_eq!(
            Graph::compile(vec![swap("a.swap"), swap("b.swap")])
                .unwrap_err()
                .to_string(),
            "b.swap: duplicate swap source"
        );
    }

    #[test]
    fn automount_pairs_match_paths_and_order_without_eager_mounting() {
        let auto = parse(
            "cache.automount",
            "[Automount]\nWhere=/mnt/base/cache\nTimeoutIdleSec=3s",
        );
        let data = parse(
            "cache.mount",
            "[Mount]\nWhere=/mnt/base/cache\nWhat=tmpfs\nType=tmpfs",
        );
        let parent = parse(
            "base.mount",
            "[Mount]\nWhere=/mnt/base\nWhat=tmpfs\nType=tmpfs",
        );
        let mismatched = parse(
            "cache.mount",
            "[Mount]\nWhere=/mnt/wrong\nWhat=tmpfs\nType=tmpfs",
        );
        assert!(Graph::compile(vec![auto.clone(), mismatched]).is_err());
        assert!(Graph::compile(vec![auto.clone()]).is_err());
        let graph = Graph::compile(vec![auto, data, parent]).unwrap();
        let auto = graph.lookup("cache.automount").unwrap();
        let backing = graph.lookup("cache.mount").unwrap();
        let parent = graph.lookup("base.mount").unwrap();
        assert_eq!(graph.trigger_target(auto), Some(backing));
        assert_eq!(graph.automount_for(backing), Some(auto));
        assert_eq!(graph.requires[auto], [compact_test_id(parent)]);
        assert!(graph.prerequisites[backing].contains(&compact_test_id(auto)));
        assert!(!graph.requires[backing].contains(&compact_test_id(auto)));
        assert_eq!(graph.topo, compact_test_ids([parent, auto, backing]));
        assert_eq!(graph.units[auto].automount_spec().unwrap().idle_secs, 3);
        assert!(
            Unit::parse(
                "cache.automount",
                "[Automount]\nWhere=/mnt/cache\nTimeoutIdleSec=2ms",
                PathBuf::new()
            )
            .is_err()
        );
    }

    #[test]
    fn mount_units_pull_in_the_filesystems_containing_the_source_and_target() {
        let parent = parse(
            "a.mount",
            "[Mount]\nWhat=tmpfs\nWhere=/mnt/data\nType=tmpfs",
        );
        let nested = parse(
            "b.mount",
            "[Mount]\nWhat=tmpfs\nWhere=/mnt/data/sub\nType=tmpfs",
        );
        let bind = parse(
            "c.mount",
            "[Mount]\nWhat=/mnt/data/sub/dir\nWhere=/run/example\nOptions=bind,ro",
        );
        let graph = Graph::compile(vec![parent.clone(), nested.clone(), bind]).unwrap();
        let (a, b, c) = (
            graph.lookup("a.mount").unwrap(),
            graph.lookup("b.mount").unwrap(),
            graph.lookup("c.mount").unwrap(),
        );
        assert_eq!(graph.requires[b], [compact_test_id(a)]);
        assert_eq!(graph.requires[c], [compact_test_id(b)]);
        assert_eq!(graph.topo, compact_test_ids([a, b, c]));

        let duplicate = parse(
            "d.mount",
            "[Mount]\nWhat=tmpfs\nWhere=/mnt/data/sub\nType=tmpfs",
        );
        assert!(Graph::compile(vec![nested.clone(), duplicate]).is_err());
        let reverse = parse(
            "a.mount",
            "[Unit]\nRequires=b.mount\n[Mount]\nWhat=tmpfs\nWhere=/mnt/data\nType=tmpfs",
        );
        assert!(Graph::compile(vec![reverse, nested]).is_err());
        for body in [
            "[Mount]\nWhat=tmpfs\nWhere=/\nType=tmpfs",
            "[Mount]\nWhat=tmpfs\nWhere=/run/rynit/sockets\nType=tmpfs",
            "[Mount]\nWhat=tmpfs\nWhere=/unsafe/../path\nType=tmpfs",
            "[Mount]\nWhat=tmpfs\nWhere=/mnt/data\nType=tmpfs\nOptions=source=/dev/sda",
            "[Mount]\nWhat=/mnt/a\nWhere=/mnt/a/b\nOptions=bind",
            "[Mount]\nWhat=/mnt/a\nWhere=/mnt/b\nOptions=bind,rw",
            "[Mount]\nWhat=LABEL=../elsewhere\nWhere=/mnt/data\nType=ext4",
            "[Mount]\nWhat=//server/../share\nWhere=/mnt/data\nType=cifs",
        ] {
            assert!(
                Unit::parse("unsafe.mount", body, PathBuf::new()).is_err(),
                "{body}"
            );
        }
        let named = parse(
            "boot.mount",
            "[Mount]\nWhat=UUID=A-1\nWhere=/boot\nType=ext4",
        );
        assert_eq!(
            named.mount.unwrap().source_path().unwrap(),
            "/dev/disk/by-uuid/A-1"
        );

        let remote = parse(
            "remote.mount",
            "[Mount]\nWhat=server:/export\nWhere=/mnt/remote\nType=nfs4\nOptions=ro",
        );
        assert!(Graph::compile(vec![remote.clone()]).is_err());
        let network = parse("network-online.target", "[Unit]\nDescription=Online");
        let graph = Graph::compile(vec![remote, network]).unwrap();
        let remote = graph.lookup("remote.mount").unwrap();
        let online = graph.lookup("network-online.target").unwrap();
        assert_eq!(graph.requires[remote], [compact_test_id(online)]);
        assert!(graph.prerequisites[remote].contains(&compact_test_id(online)));

        let cifs = parse(
            "share.mount",
            "[Mount]\nWhat=//server/share\nWhere=/mnt/share\nType=cifs",
        );
        assert_eq!(cifs.mount.unwrap().what, "//server/share");
    }

    #[test]
    fn socket_configuration_requires_a_unique_safe_address_and_valid_target() {
        let a = parse("a.socket", "[Socket]\nListenStream=unix:example");
        let b = parse(
            "b.socket",
            "[Socket]\nListenStream=unix:second\nService=a.service",
        );
        let example = parse("a.service", "[Service]\nExecStart=/bin/true");
        let graph = Graph::compile(vec![a.clone(), b.clone(), example.clone()]).unwrap();
        let service = graph.lookup("a.service").unwrap();
        let socket = graph.lookup("a.socket").unwrap();
        let second_socket = graph.lookup("b.socket").unwrap();
        assert_eq!(graph.trigger_target(socket), Some(service));
        assert_eq!(graph.trigger_target(second_socket), Some(service));
        assert_eq!(
            graph.prerequisites[service],
            [compact_test_id(socket), compact_test_id(second_socket)]
        );
        assert_eq!(
            graph.dependents[socket].last(),
            Some(&compact_test_id(service))
        );
        assert_eq!(
            graph.dependents[second_socket].last(),
            Some(&compact_test_id(service))
        );
        assert_eq!(
            graph.triggered_by(service).collect::<Vec<_>>(),
            [socket, second_socket]
        );
        assert!(graph.requires[service].is_empty());
        let accepted = parse(
            "accepted.socket",
            "[Socket]\nListenStream=unix:accepted\nAccept=yes",
        );
        let accepted_service = parse(
            "accepted.service",
            "[Service]\nType=exec\nExecStart=/bin/cat",
        );
        let accepted_graph =
            Graph::compile(vec![accepted.clone(), accepted_service.clone()]).unwrap();
        let accepted_socket = accepted_graph.lookup("accepted.socket").unwrap();
        assert!(matches!(
            &accepted_graph.units[accepted_socket].activation.as_ref().unwrap().trigger,
            Trigger::Socket(spec) if spec.accept && spec.stream
        ));
        let accept_mismatch = Graph::compile(vec![
            parse(
                "accepted.socket",
                "[Socket]\nListenStream=unix:accepted-one\nAccept=yes",
            ),
            parse(
                "ordinary.socket",
                "[Socket]\nListenStream=unix:accepted-two\nService=accepted.service",
            ),
            parse("accepted.service", "[Service]\nExecStart=/bin/true"),
        ])
        .unwrap_err();
        assert!(
            accept_mismatch
                .to_string()
                .contains("all sockets for a service must use the same Accept setting")
        );
        let notify = parse(
            "accepted.service",
            "[Service]\nType=notify\nExecStart=/bin/cat",
        );
        assert!(Graph::compile(vec![accepted.clone(), notify]).is_err());
        assert!(
            Unit::parse(
                "accepted.socket",
                "[Socket]\nListenDatagram=127.0.0.1:1234\nAccept=yes",
                PathBuf::new()
            )
            .is_err()
        );
        let b = parse(
            "b.socket",
            "[Socket]\nService=a.service\nListenDatagram=/run/rynit/sockets/example",
        );
        assert!(Graph::compile(vec![a.clone(), b, example.clone()]).is_err());
        let cycle = parse(
            "a.socket",
            "[Unit]\nRequires=a.service\n[Socket]\nListenStream=unix:example",
        );
        assert!(Graph::compile(vec![cycle, example]).is_err());
        let one = parse("a.service", "[Service]\nType=oneshot\nExecStart=/bin/true");
        assert!(Graph::compile(vec![a, one]).is_err());

        let service = parse("shared.service", "[Service]\nExecStart=/bin/true");
        let socket_units = |count: usize| {
            (0..count)
                .map(|index| {
                    parse(
                        &format!("shared-{index:02}.socket"),
                        &format!(
                            "[Socket]\nListenStream=unix:shared-{index:02}\nService=shared.service"
                        ),
                    )
                })
                .collect::<Vec<_>>()
        };
        let mut allowed = socket_units(MAX_SERVICE_SOCKETS);
        allowed.push(service.clone());
        assert!(Graph::compile(allowed).is_ok());
        let mut excessive = socket_units(MAX_SERVICE_SOCKETS + 1);
        excessive.push(service);
        assert!(
            Graph::compile(excessive)
                .unwrap_err()
                .to_string()
                .contains("too many listeners")
        );

        for bad in [
            "ListenStream=unix:../elsewhere",
            "ListenStream=/tmp/external",
            "ListenStream=127.0.0.1:0",
            "ListenStream=unix:valid\nListenDatagram=127.0.0.1:80",
            "ListenDatagram=127.0.0.1:80\nBacklog=1",
            "ListenStream=unix:valid\nSocketMode=0777",
        ] {
            assert!(
                Unit::parse("a.socket", &format!("[Socket]\n{bad}"), PathBuf::new()).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn cycle_and_missing_hard_dependency_are_rejected() {
        let a = parse("a.target", "[Unit]\nRequires=b.target");
        let b = parse("b.target", "[Unit]\nWants=a.target");
        assert!(Graph::compile(vec![a.clone(), b]).is_err());
        assert!(Graph::compile(vec![a]).is_err());
    }

    #[test]
    fn before_creates_only_the_reverse_ordering_edge_and_detects_cycles() {
        let early = parse(
            "early.target",
            "[Unit]\nBefore=late.target missing.target\nBefore=last.target",
        );
        let late = parse("late.target", "[Unit]\nDescription=late");
        let last = parse("last.target", "[Unit]\nAfter=early.target");
        assert_eq!(
            early.before,
            ["late.target", "missing.target", "last.target"]
        );

        let graph = Graph::compile(vec![late.clone(), last, early.clone()]).unwrap();
        let (early_id, late_id, last_id) = (
            graph.lookup("early.target").unwrap(),
            graph.lookup("late.target").unwrap(),
            graph.lookup("last.target").unwrap(),
        );
        assert_eq!(graph.prerequisites[late_id], [compact_test_id(early_id)]);
        assert_eq!(graph.prerequisites[last_id], [compact_test_id(early_id)]);
        assert_eq!(
            graph.dependents[early_id],
            compact_test_ids([last_id, late_id])
        );
        assert!(graph.requires[late_id].is_empty());
        assert_eq!(graph.topo[0], compact_test_id(early_id));

        let cycle = parse("early.target", "[Unit]\nBefore=late.target");
        let reverse = parse("late.target", "[Unit]\nBefore=early.target");
        assert!(Graph::compile(vec![cycle, reverse]).is_err());
    }

    #[test]
    fn critical_path_counts_downstream_weight() {
        let a = parse(
            "a.service",
            "[Service]\nExecStart=/bin/true\nStartupEstimate=100ms",
        );
        let b = parse(
            "b.service",
            "[Unit]\nRequires=a.service\n[Service]\nExecStart=/bin/true\nStartupEstimate=500ms",
        );
        let g = Graph::compile(vec![b, a]).unwrap();
        assert_eq!(g.topo, [0, 1]);
        assert_eq!(g.rank, [600, 500]);
    }

    #[test]
    fn validates_activation_units_without_eager_requirements() {
        let service = Unit::parse(
            "job.service",
            "[Service]\nType=oneshot\nExecStart=/usr/bin/true",
            PathBuf::new(),
        )
        .unwrap();
        let timer = Unit::parse(
            "job.timer",
            "[Timer]\nOnActiveSec=300ms\nOnUnitActiveSec=1h",
            PathBuf::new(),
        )
        .unwrap();
        assert!(Graph::compile(vec![timer.clone()]).is_err());
        let graph = Graph::compile(vec![service, timer]).unwrap();
        let timer = graph.lookup("job.timer").unwrap();
        assert!(graph.requires[timer].is_empty());
        assert_eq!(graph.trigger_target(timer), graph.lookup("job.service"));
        let persistent = Unit::parse(
            "persisted-job.timer",
            "[Timer]\nOnCalendar=daily\nPersistent=yes",
            PathBuf::new(),
        )
        .unwrap();
        let Some(Trigger::Timer(spec)) = persistent.activation.map(|a| a.trigger) else {
            panic!("persistent calendar trigger was not parsed");
        };
        assert!(spec.persistent);
        assert_eq!(spec.calendar.len(), 1);
        let combined = Unit::parse(
            "combined.timer",
            "[Timer]\nOnCalendar=hourly\nOnCalendar=daily\nOnCalendar=hourly\n",
            PathBuf::new(),
        )
        .unwrap();
        let Some(Trigger::Timer(spec)) = combined.activation.map(|a| a.trigger) else {
            panic!("combined calendar trigger was not parsed");
        };
        assert_eq!(spec.calendar.len(), 2, "duplicate recurrence is coalesced");
        let many = (0..=MAX_CALENDAR_RULES_PER_TIMER)
            .map(|index| format!("OnCalendar={}-01-01\n", 1970 + index))
            .collect::<String>();
        assert!(
            Unit::parse(
                "too-many.timer",
                &format!("[Timer]\n{many}"),
                PathBuf::new(),
            )
            .is_err(),
            "too many unique calendar rules are rejected"
        );
        assert!(
            Unit::parse(
                "invalid-persistent.timer",
                "[Timer]\nOnBootSec=1s\nPersistent=yes",
                PathBuf::new(),
            )
            .is_err()
        );
        assert!(
            Unit::parse(
                "job.timer",
                "[Timer]\nOnCalendar=daily\nOnBootSec=1s",
                PathBuf::new()
            )
            .is_err()
        );
        assert!(Unit::parse("job.path", "[Path]\nPathExists=/run/../etc", PathBuf::new()).is_err());
        assert!(
            Unit::parse(
                "job.path",
                "[Path]\nPathExistsGlob=/run/jobs/[pending",
                PathBuf::new()
            )
            .is_err()
        );
        let combined = Unit::parse(
            "job.path",
            "[Path]\nPathExists=/run/job\nPathChanged=/run/other\nPathModified=/run/live\nPathExistsGlob=/run/jobs/*.ready\nPathExists=/run/job\n",
            PathBuf::new(),
        )
        .unwrap();
        let Some(Trigger::Path(conditions)) = combined.activation.map(|a| a.trigger) else {
            panic!("combined path conditions were not parsed");
        };
        assert_eq!(conditions.len(), 4, "identical conditions are coalesced");
        let many = (0..=MAX_PATH_CONDITIONS_PER_UNIT)
            .map(|index| format!("PathExists=/run/file-{index}\n"))
            .collect::<String>();
        assert!(Unit::parse("many.path", &format!("[Path]\n{many}"), PathBuf::new(),).is_err());
        assert!(
            Unit::parse(
                "job.path",
                "[Service]\nExecStart=/usr/bin/true",
                PathBuf::new()
            )
            .is_err()
        );
    }

    #[test]
    fn deterministic_large_graph_has_valid_order() {
        let units = (0u32..4096)
            .map(|i| {
                let deps = if i == 0 {
                    String::new()
                } else {
                    format!(
                        "[Unit]\nRequires=u{}.target",
                        (i.wrapping_mul(2654435761)) % i
                    )
                };
                parse(&format!("u{i}.target"), &deps)
            })
            .collect();
        let graph = Graph::compile(units).unwrap();
        let mut seen = vec![false; 4096];
        for compact_id in graph.topo {
            let id = usize::from(compact_id);
            assert!(
                graph.prerequisites[id]
                    .iter()
                    .all(|&dep| seen[usize::from(dep)])
            );
            seen[id] = true;
        }
    }

    #[test]
    fn generated_dag_properties_hold_across_seeds() {
        use std::fmt::Write as _;

        for case in 0..64u64 {
            let mut random = case + 1;
            let mut next = || {
                random ^= random << 13;
                random ^= random >> 7;
                random ^= random << 17;
                random
            };
            let count = 8 + (next() as usize % 25);
            let mut units = Vec::with_capacity(count);
            for node in 0..count {
                let mut body = String::from("[Unit]\n");
                for dependency in 0..node {
                    match next() % 16 {
                        0..=2 => writeln!(body, "Requires=u{dependency}.target").unwrap(),
                        3..=5 => writeln!(body, "Wants=u{dependency}.target").unwrap(),
                        6..=7 => writeln!(body, "After=u{dependency}.target").unwrap(),
                        _ => (),
                    }
                }
                let mut unit = parse(&format!("u{node}.target"), &body);
                unit.cost_ms = next() % 1000;
                units.push(unit);
            }

            let graph = Graph::compile(units).unwrap();
            assert_eq!(graph.topo.len(), count, "case {case}");
            let mut positions = vec![usize::MAX; count];
            for (position, &compact_id) in graph.topo.iter().enumerate() {
                let id = usize::from(compact_id);
                assert!(id < count, "case {case}: invalid topological unit index");
                assert_eq!(positions[id], usize::MAX, "case {case}: repeated unit");
                positions[id] = position;
            }
            for id in 0..count {
                assert_ne!(positions[id], usize::MAX, "case {case}: omitted unit");
                for &compact_dependency in &graph.prerequisites[id] {
                    let dependency = usize::from(compact_dependency);
                    assert!(
                        positions[dependency] < positions[id],
                        "case {case}: prerequisite appears after dependent"
                    );
                    assert!(graph.dependents[dependency].contains(&compact_test_id(id)));
                }
                for &compact_dependency in &graph.requires[id] {
                    let dependency = usize::from(compact_dependency);
                    assert!(graph.required_by[dependency].contains(&compact_test_id(id)));
                }
            }
            for &compact_id in graph.topo.iter().rev() {
                let id = usize::from(compact_id);
                let downstream = graph.dependents[id]
                    .iter()
                    .map(|&next| graph.rank[usize::from(next)])
                    .max()
                    .unwrap_or(0);
                assert_eq!(graph.rank[id], graph.units[id].cost_ms + downstream);
            }
        }
    }
}
