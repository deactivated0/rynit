use crate::config::{Graph, Kind, Unit, valid_name};
use rustix::fs::{self as linux_fs, FlockOperation};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

pub(crate) mod pressure;
mod topology;

const VERSION: &str = "RYNIT-SCHEDULE-1";
const MAX_FILE: u64 = 1 << 20;
const MAX_RECORDS: usize = 4096;
pub const MAX_START_US: u64 = 3_600_000_000;
pub const PAGE: usize = 128;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum JobLimit {
    #[default]
    Logical,
    Fixed(usize),
    Cores,
}

impl JobLimit {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "logical" => Some(Self::Logical),
            "cores" => Some(Self::Cores),
            _ => value
                .parse()
                .ok()
                .filter(|n| (1..=64).contains(n))
                .map(Self::Fixed),
        }
    }

    pub(crate) fn resolve(self, logical: usize) -> (usize, &'static str) {
        let (limit, source) = match self {
            Self::Logical => (logical, "logical"),
            Self::Fixed(limit) => (limit, "fixed"),
            Self::Cores => match topology::cores() {
                Ok(cores) => (logical.min(cores), "cores"),
                Err(err) => {
                    eprintln!("rynit: CPU topology unavailable ({err})");
                    (logical, "cores-fallback")
                }
            },
        };
        (limit.clamp(1, 64), source)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Policy {
    #[default]
    Static,
    Adaptive,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Concurrency {
    #[default]
    Static,
    Adaptive,
}

impl Concurrency {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "static" => Some(Self::Static),
            "adaptive" => Some(Self::Adaptive),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::Adaptive => "adaptive",
        }
    }
}

#[cfg(test)]
mod concurrency_tests {
    use super::Concurrency;

    #[test]
    fn parses_named_startup_concurrency_policies() {
        assert_eq!(Concurrency::parse("static"), Some(Concurrency::Static));
        assert_eq!(Concurrency::parse("adaptive"), Some(Concurrency::Adaptive));
        assert_eq!(Concurrency::parse("auto"), None);
        assert_eq!(Concurrency::Adaptive.name(), "adaptive");
    }
}

impl Policy {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "static" => Some(Self::Static),
            "adaptive" => Some(Self::Adaptive),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::Adaptive => "adaptive",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Context {
    pub target: String,
    pub cpus: usize,
    pub jobs: usize,
    pub storage_jobs: Option<usize>,
}

impl Context {
    pub fn validate(&self) -> io::Result<()> {
        if !valid_name(&self.target)
            || !self.target.ends_with(".target")
            || !(1..=65536).contains(&self.cpus)
            || !(1..=64).contains(&self.jobs)
            || self
                .storage_jobs
                .is_some_and(|limit| !(1..=self.jobs).contains(&limit))
        {
            return Err(invalid("invalid scheduling context"));
        }
        Ok(())
    }

    fn filename(&self) -> String {
        let mut name = format!("{}.{}c.{}j", self.target, self.cpus, self.jobs);
        if let Some(cap) = self.storage_jobs {
            let _ = write!(name, ".{cap}s");
        }
        name.push_str(".profile");
        name
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    pub fingerprint: u64,
    pub duration_us: u64,
}

impl Sample {
    pub fn parse(fingerprint: &str, duration: &str) -> io::Result<Self> {
        let fingerprint = u64::from_str_radix(fingerprint, 16).map_err(io::Error::other)?;
        let duration_us = duration.parse::<u64>().map_err(io::Error::other)?;
        if !(1..=MAX_START_US).contains(&duration_us) {
            return Err(invalid("invalid startup duration"));
        }
        Ok(Self {
            fingerprint,
            duration_us,
        })
    }
}

#[derive(Clone, Copy)]
struct Estimate {
    sample: Sample,
    observations: u16,
}

#[derive(Default)]
struct Profile {
    last: Option<(String, u64)>,
    estimates: BTreeMap<String, Estimate>,
}

pub fn fingerprint(unit: &Unit) -> u64 {
    let mut state = DefaultHasher::new();
    // Persisted fingerprints are advisory. A toolchain that changes its hash
    // implementation will discard older samples by producing a new key.
    unit.hash(&mut state);
    state.finish()
}

/// Return the boot closure for a validated compiled graph.
///
/// Use [`try_boot_units`] from critical paths that must report allocation or
/// graph-validation failures instead of panicking.
pub fn boot_units(graph: &Graph, target: usize) -> Vec<bool> {
    try_boot_units(graph, target).expect("boot closure requires a valid compiled graph")
}

pub fn try_boot_units(graph: &Graph, target: usize) -> io::Result<Vec<bool>> {
    let unit_count = graph.units.len();
    if target >= unit_count || graph.requires.len() != unit_count || graph.wants.len() != unit_count
    {
        return Err(invalid("invalid boot dependency graph"));
    }
    let mut selected = Vec::new();
    selected
        .try_reserve_exact(unit_count)
        .map_err(io::Error::other)?;
    selected.resize(unit_count, false);
    // Each unit is queued at most once; reserve the validated graph bound so
    // large closures do not grow and copy the work list during startup.
    let mut queue = Vec::new();
    queue
        .try_reserve_exact(unit_count)
        .map_err(io::Error::other)?;
    queue.push(target);
    selected[target] = true;
    while let Some(id) = queue.pop() {
        for &dep in graph.requires[id].iter().chain(&graph.wants[id]) {
            let dep = usize::from(dep);
            if dep >= unit_count {
                return Err(invalid("boot dependency index is out of bounds"));
            }
            if !selected[dep] {
                selected[dep] = true;
                queue.push(dep);
            }
        }
    }
    Ok(selected)
}

pub struct Priorities {
    pub ranks: Vec<u64>,
    pub trained: usize,
}

pub fn priorities(
    graph: &Graph,
    target: usize,
    context: &Context,
    user: bool,
) -> io::Result<Option<Priorities>> {
    let profile = load_priority_profile(context, user)?;
    if profile.estimates.is_empty() {
        return Ok(None);
    }
    let selected = try_boot_units(graph, target)?;
    rank(graph, &selected, &profile)
}

pub(crate) fn priorities_for_selection(
    graph: &Graph,
    selected: &[bool],
    context: &Context,
    user: bool,
) -> io::Result<Option<Priorities>> {
    rank(graph, selected, &load_priority_profile(context, user)?)
}

fn load_priority_profile(context: &Context, user: bool) -> io::Result<Profile> {
    context.validate()?;
    read_profile(&state_dir(user)?, context)
}

fn rank(graph: &Graph, selected: &[bool], profile: &Profile) -> io::Result<Option<Priorities>> {
    if profile.estimates.is_empty() {
        return Ok(None);
    }
    let unit_count = graph.units.len();
    if selected.len() != unit_count
        || graph.rank.len() != unit_count
        || graph.topo.len() != unit_count
        || graph.dependents.len() != unit_count
    {
        return Err(invalid("invalid critical-path graph"));
    }
    let mut ranks = Vec::new();
    ranks
        .try_reserve_exact(unit_count)
        .map_err(io::Error::other)?;
    ranks.extend(graph.rank.iter().map(|value| value * 1_000));
    let mut trained = 0;
    for &compact_id in graph.topo.iter().rev() {
        let id = usize::from(compact_id);
        if id >= unit_count {
            return Err(invalid("critical-path unit index is out of bounds"));
        }
        if !selected[id] {
            continue;
        }
        let unit = &graph.units[id];
        let estimate = profile.estimates.get(&unit.name).filter(|value| {
            value.observations >= 2
                && unit.kind != Kind::Target
                && value.sample.fingerprint == fingerprint(unit)
        });
        let cost = if let Some(estimate) = estimate {
            trained += 1;
            estimate.sample.duration_us
        } else if unit.kind == Kind::Target {
            0
        } else {
            unit.cost_ms * 1_000
        };
        let mut downstream = 0;
        for &next in &graph.dependents[id] {
            let next = usize::from(next);
            if next >= unit_count {
                return Err(invalid("critical-path dependency index is out of bounds"));
            }
            if selected[next] {
                downstream = downstream.max(ranks[next]);
            }
        }
        ranks[id] = cost.saturating_add(downstream);
    }
    Ok((trained > 0).then_some(Priorities { ranks, trained }))
}

pub fn kernel_boot_id() -> io::Result<String> {
    let id = fs::read_to_string("/proc/sys/kernel/random/boot_id")?;
    let id = id.trim();
    if !valid_boot(id) {
        return Err(invalid("invalid kernel boot ID"));
    }
    Ok(id.into())
}

fn valid_boot(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

/// The trainer runs outside PID 1. A second invocation for the same manager
/// instance is idempotent, and a changed unit starts a fresh estimate.
pub fn learn(
    user: bool,
    context: &Context,
    boot: &str,
    epoch: u64,
    samples: BTreeMap<String, Sample>,
) -> io::Result<usize> {
    context.validate()?;
    if epoch == 0
        || !valid_boot(boot)
        || samples.is_empty()
        || samples.len() > MAX_RECORDS
        || samples.iter().any(|(name, sample)| {
            !valid_name(name) || !(1..=MAX_START_US).contains(&sample.duration_us)
        })
    {
        return Err(invalid("invalid boot observations"));
    }
    let dir = state_dir(user)?;
    create_state(&dir)?;
    let lock = private_open(&dir.join("lock"), true, true)?;
    linux_fs::flock(&lock, FlockOperation::LockExclusive)?;
    let profile = match read_profile(&dir, context) {
        Ok(profile) => profile,
        Err(err) if err.kind() == io::ErrorKind::InvalidData => {
            eprintln!("rynalyze: rebuilding invalid scheduling profile ({err})");
            Profile::default()
        }
        Err(err) => return Err(err),
    };
    let Some(updated) = merge(profile, boot, epoch, samples) else {
        return Ok(0);
    };
    let count = updated.estimates.len();
    write_profile(&dir, context, &updated)?;
    Ok(count)
}

fn merge(
    profile: Profile,
    boot: &str,
    epoch: u64,
    samples: BTreeMap<String, Sample>,
) -> Option<Profile> {
    // Reject a duplicate or an out-of-order save from an older manager on
    // the same boot. Distinct kernel boots have independent clock origins.
    if profile
        .last
        .as_ref()
        .is_some_and(|(last_boot, last_epoch)| last_boot == boot && *last_epoch >= epoch)
    {
        return None;
    }
    let estimates = samples
        .into_iter()
        .map(|(name, sample)| {
            let estimate = if let Some(previous) = profile
                .estimates
                .get(&name)
                .filter(|old| old.sample.fingerprint == sample.fingerprint)
            {
                let old = previous.sample.duration_us;
                let observed = sample
                    .duration_us
                    .clamp((old / 4).max(1), old.saturating_mul(4));
                Estimate {
                    sample: Sample {
                        duration_us: (old * 3 + observed + 2) / 4,
                        ..sample
                    },
                    observations: previous.observations.saturating_add(1),
                }
            } else {
                Estimate {
                    sample,
                    observations: 1,
                }
            };
            (name, estimate)
        })
        .collect();
    Some(Profile {
        last: Some((boot.into(), epoch)),
        estimates,
    })
}

fn state_dir(user: bool) -> io::Result<PathBuf> {
    if !user {
        return Ok("/var/lib/rynit/scheduler".into());
    }
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".local/state")))
        .ok_or_else(|| invalid("XDG_STATE_HOME or HOME is required"))?;
    Ok(state.join("rynit/scheduler"))
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn read_profile(dir: &Path, context: &Context) -> io::Result<Profile> {
    let parent = dir
        .parent()
        .ok_or_else(|| invalid("missing scheduler state parent"))?;
    let open = private_dir(parent)
        .and_then(|()| private_dir(dir))
        .and_then(|()| private_open(&dir.join(context.filename()), false, false));
    let file = match open {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Profile::default()),
        Err(err) => return Err(err),
    };
    let metadata = file.metadata()?;
    if metadata.len() > MAX_FILE {
        return Err(invalid("scheduling profile exceeds size limit"));
    }
    let mut data = String::new();
    data.try_reserve_exact(metadata.len() as usize)
        .map_err(io::Error::other)?;
    file.take(MAX_FILE + 1).read_to_string(&mut data)?;
    if data.len() as u64 > MAX_FILE {
        return Err(invalid("scheduling profile exceeds size limit"));
    }
    decode(&data, context)
}

fn decode(data: &str, context: &Context) -> io::Result<Profile> {
    let mut lines = data.lines();
    let header = lines
        .next()
        .ok_or_else(|| invalid("missing scheduling profile header"))?;
    let mut fields = header.split('\t');
    if fields.next() != Some(VERSION) {
        return Err(invalid("invalid scheduling profile header"));
    }
    let target = fields
        .next()
        .ok_or_else(|| invalid("invalid scheduling profile header"))?;
    let cpus = fields
        .next()
        .ok_or_else(|| invalid("invalid scheduling profile header"))?;
    let jobs = fields
        .next()
        .ok_or_else(|| invalid("invalid scheduling profile header"))?;
    let boot = fields
        .next()
        .ok_or_else(|| invalid("invalid scheduling profile header"))?;
    let epoch = fields
        .next()
        .ok_or_else(|| invalid("invalid scheduling profile header"))?;
    let cap = match fields.next() {
        Some(value) => Some(
            value
                .parse::<usize>()
                .map_err(|_| invalid("invalid profile storage job limit"))?,
        ),
        None => None,
    };
    if fields.next().is_some() {
        return Err(invalid("invalid scheduling profile header"));
    }
    let epoch = epoch
        .parse::<u64>()
        .ok()
        .filter(|&n| n > 0)
        .ok_or_else(|| invalid("invalid profile epoch"))?;
    if target != context.target
        || cpus.parse() != Ok(context.cpus)
        || jobs.parse() != Ok(context.jobs)
        || cap != context.storage_jobs
        || !valid_boot(boot)
    {
        return Err(invalid("scheduling profile context mismatch"));
    }
    let mut estimates = BTreeMap::new();
    for (index, line) in lines.enumerate() {
        if index >= MAX_RECORDS {
            return Err(invalid("too many scheduling estimates"));
        }
        let mut fields = line.split('\t');
        let (Some(name), Some(fingerprint), Some(duration), Some(observations)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            return Err(invalid("invalid scheduling estimate"));
        };
        if fields.next().is_some() {
            return Err(invalid("invalid scheduling estimate"));
        }
        let observations = observations
            .parse::<u16>()
            .ok()
            .filter(|&n| n > 0)
            .ok_or_else(|| invalid("invalid observation count"))?;
        let sample =
            Sample::parse(fingerprint, duration).map_err(|err| invalid(err.to_string()))?;
        if !valid_name(name)
            || estimates
                .insert(
                    name.into(),
                    Estimate {
                        sample,
                        observations,
                    },
                )
                .is_some()
        {
            return Err(invalid("invalid or duplicate unit in profile"));
        }
    }
    Ok(Profile {
        last: Some(((*boot).into(), epoch)),
        estimates,
    })
}

fn write_profile(dir: &Path, context: &Context, profile: &Profile) -> io::Result<()> {
    let (boot, epoch) = profile
        .last
        .as_ref()
        .ok_or_else(|| invalid("missing boot observation"))?;
    let mut data = format!(
        "{VERSION}\t{}\t{}\t{}\t{boot}\t{epoch}",
        context.target, context.cpus, context.jobs
    );
    if let Some(cap) = context.storage_jobs {
        let _ = write!(data, "\t{cap}");
    }
    data.push('\n');
    for (name, value) in &profile.estimates {
        let _ = writeln!(
            data,
            "{name}\t{:016x}\t{}\t{}",
            value.sample.fingerprint, value.sample.duration_us, value.observations
        );
    }
    if data.len() as u64 > MAX_FILE {
        return Err(invalid("scheduling profile exceeds size limit"));
    }
    let target = dir.join(context.filename());
    let pending = dir.join(format!("{}.next", context.filename()));
    match fs::remove_file(&pending) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(err),
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&pending)?;
    file.write_all(data.as_bytes())?;
    file.sync_all()?;
    fs::rename(pending, target)?;
    File::open(dir)?.sync_all()
}

fn private_dir(path: &Path) -> io::Result<()> {
    let attr = fs::symlink_metadata(path)?;
    if !attr.is_dir()
        || attr.uid() != rustix::process::geteuid().as_raw()
        || attr.mode() & 0o022 != 0
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "unsafe scheduling state directory",
        ));
    }
    Ok(())
}

fn create_state(dir: &Path) -> io::Result<()> {
    let parent = dir
        .parent()
        .ok_or_else(|| invalid("missing scheduler state parent"))?;
    let ancestor = parent
        .parent()
        .ok_or_else(|| invalid("missing state root"))?;
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(ancestor)?;
    for path in [parent, dir] {
        match DirBuilder::new().mode(0o700).create(path) {
            Ok(()) => {}
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
            Err(err) => return Err(err),
        }
        private_dir(path)?;
    }
    Ok(())
}

fn private_open(path: &Path, write: bool, create: bool) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(write)
        .create(create)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let attr = file.metadata()?;
    if !attr.is_file()
        || attr.uid() != rustix::process::geteuid().as_raw()
        || attr.mode() & 0o077 != 0
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "unsafe scheduling profile",
        ));
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOOT: &str = "00000000-0000-0000-0000-000000000001";

    fn unit(name: &str, content: &str) -> Unit {
        Unit::parse(name, content, PathBuf::new()).unwrap()
    }

    #[test]
    fn learned_critical_path_excludes_units_outside_the_boot_closure() {
        let first = unit(
            "a.service",
            "[Service]\nType=oneshot\nExecStart=/usr/bin/true\n",
        );
        let second = unit(
            "z.service",
            "[Service]\nType=oneshot\nExecStart=/usr/bin/false\n",
        );
        let target = unit("boot.target", "[Unit]\nRequires=a.service z.service\n");
        let unused = unit(
            "unused.service",
            "[Unit]\nRequires=a.service\n[Service]\nExecStart=/usr/bin/true\nStartupEstimate=5s\n",
        );
        let graph = Graph::compile(vec![first.clone(), second.clone(), target, unused]).unwrap();
        let a = graph.lookup("a.service").unwrap();
        let z = graph.lookup("z.service").unwrap();
        let boot = graph.lookup("boot.target").unwrap();
        assert!(graph.rank[a] > graph.rank[z]);
        let samples = BTreeMap::from([
            (
                first.name.clone(),
                Sample {
                    fingerprint: fingerprint(&first),
                    duration_us: 15_000,
                },
            ),
            (
                second.name.clone(),
                Sample {
                    fingerprint: fingerprint(&second),
                    duration_us: 90_000,
                },
            ),
        ]);
        let first = merge(Profile::default(), BOOT, 1, samples.clone()).unwrap();
        let selected = try_boot_units(&graph, boot).unwrap();
        assert!(rank(&graph, &selected, &first).unwrap().is_none());
        let learned = rank(&graph, &selected, &merge(first, BOOT, 2, samples).unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(learned.trained, 2);
        assert!(learned.ranks[z] > learned.ranks[a]);
    }

    #[test]
    fn boot_closure_rejects_out_of_range_targets_and_edges() {
        let service = unit(
            "a.service",
            "[Service]\nType=oneshot\nExecStart=/usr/bin/true\n",
        );
        let target = unit("boot.target", "[Unit]\nRequires=a.service\n");
        let mut malformed = Graph::compile(vec![service, target]).unwrap();
        assert_eq!(
            boot_units(&malformed, 0),
            try_boot_units(&malformed, 0).unwrap()
        );
        assert!(try_boot_units(&malformed, malformed.units.len()).is_err());

        malformed.requires =
            crate::config::Adjacency::from_parts(vec![0, 1, 1], vec![u16::MAX]).unwrap();
        assert!(try_boot_units(&malformed, 0).is_err());

        malformed.units.pop();
        assert!(try_boot_units(&malformed, 0).is_err());
    }

    #[test]
    fn observations_are_idempotent_clamped_and_scoped_to_the_unit_definition() {
        let sample = |fingerprint, duration_us| {
            BTreeMap::from([(
                "a.service".to_owned(),
                Sample {
                    fingerprint,
                    duration_us,
                },
            )])
        };
        let initial = merge(Profile::default(), BOOT, 10, sample(12, 100)).unwrap();
        let repeated = Profile {
            last: initial.last.clone(),
            estimates: initial.estimates.clone(),
        };
        assert!(merge(repeated, BOOT, 10, sample(12, 100)).is_none());
        let updated = merge(initial, BOOT, 12, sample(12, 10_000_000)).unwrap();
        assert_eq!(updated.estimates["a.service"].sample.duration_us, 175);
        let changed = merge(updated, BOOT, 13, sample(33, 500)).unwrap();
        assert_eq!(changed.estimates["a.service"].observations, 1);
        assert_eq!(changed.estimates["a.service"].sample.duration_us, 500);
    }

    #[test]
    fn profiles_reject_corruption_and_a_different_concurrency_context() {
        let context = Context {
            target: "boot.target".into(),
            cpus: 4,
            jobs: 2,
            storage_jobs: None,
        };
        let header = format!("{VERSION}\tboot.target\t4\t2\t{BOOT}\t7\n");
        let row = "a.service\t1010\t15000\t2\n";
        assert!(decode(&format!("{header}{row}"), &context).is_ok());
        assert!(
            decode(
                &format!("{header}a.service\t1010\t15000\t2\textra\n"),
                &context
            )
            .is_err()
        );
        assert!(decode(&format!("{}\textra\n{row}", header.trim_end()), &context).is_err());
        assert!(
            decode(
                &format!("{header}{row}a.service\t1010\t15000\t2\n"),
                &context
            )
            .is_err()
        );
        assert!(decode(&format!("{header}a.service\t1010\t15000"), &context).is_err());
        let capped = Context {
            storage_jobs: Some(1),
            ..context.clone()
        };
        let capped_header = format!("{}\t1\n", header.trim_end());
        assert_ne!(capped.filename(), context.filename());
        assert!(decode(&format!("{header}{row}"), &capped).is_err());
        assert!(decode(&format!("{capped_header}{row}"), &capped).is_ok());
        assert!(decode(&format!("{capped_header}{row}"), &context).is_err());
        let changed = Context { jobs: 3, ..context };
        assert!(decode(&format!("{header}{row}"), &changed).is_err());
    }
}
