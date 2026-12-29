//! Disk access belongs to rynlog and rynlogd. The supervisor only serves its ring.
use crate::log_protocol::{Batch, Cursor, Entry, MAX_RECORD_BYTES};
use rustix::fs::{self as linux_fs, FlockOperation};
use rustix::process::geteuid;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Seek, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub const DEFAULT_SEGMENT: u64 = 2 * 1024 * 1024;
pub const DEFAULT_MAX: u64 = 64 * 1024 * 1024;
const MAX_SEGMENT: u64 = 16 * 1024 * 1024;
const MAX_FILES: usize = 128;
const HEADER: &str = "RYNIT-LOG-1";

pub fn path(user: bool) -> io::Result<PathBuf> {
    if user {
        let state = std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".local/state")))
            .ok_or_else(|| io::Error::other("XDG_STATE_HOME or HOME is required"))?;
        Ok(state.join("rynit/log"))
    } else {
        Ok("/var/lib/rynit/log".into())
    }
}

pub fn boot_id() -> io::Result<String> {
    let mut value = fs::read_to_string("/proc/sys/kernel/random/boot_id")?;
    value.truncate(value.trim_end().len());
    if !valid_boot(&value) {
        return Err(io::Error::other("invalid kernel boot ID"));
    }
    Ok(value)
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

pub fn size(value: &str) -> io::Result<u64> {
    let (number, multiplier) = match value.as_bytes().last() {
        Some(b'K' | b'k') => (&value[..value.len() - 1], 1024),
        Some(b'M' | b'm') => (&value[..value.len() - 1], 1024 * 1024),
        Some(b'G' | b'g') => (&value[..value.len() - 1], 1024 * 1024 * 1024),
        _ => (value, 1),
    };
    number
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(multiplier))
        .filter(|&n| n > 0)
        .ok_or_else(|| {
            io::Error::other("expected a positive byte size with optional K, M or G suffix")
        })
}

pub fn duration(value: &str) -> io::Result<Duration> {
    let (number, multiplier) = match value.as_bytes().last() {
        Some(b's' | b'S') => (&value[..value.len() - 1], 1),
        Some(b'm' | b'M') => (&value[..value.len() - 1], 60),
        Some(b'h' | b'H') => (&value[..value.len() - 1], 60 * 60),
        Some(b'd' | b'D') => (&value[..value.len() - 1], 24 * 60 * 60),
        Some(b'w' | b'W') => (&value[..value.len() - 1], 7 * 24 * 60 * 60),
        _ => ("", 0),
    };
    number
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(multiplier))
        .filter(|&seconds| seconds > 0)
        .map(Duration::from_secs)
        .ok_or_else(|| io::Error::other("expected a positive age such as 30s, 15m, 24h, 7d or 1w"))
}

fn private_dir(path: &Path) -> io::Result<()> {
    let attr = fs::symlink_metadata(path)?;
    if !attr.is_dir() || attr.uid() != geteuid().as_raw() || attr.mode() & 0o077 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("unsafe log directory {}", path.display()),
        ));
    }
    Ok(())
}

fn trusted_parent_dir(path: &Path) -> io::Result<()> {
    let attr = fs::symlink_metadata(path)?;
    if !attr.is_dir() || attr.uid() != geteuid().as_raw() || attr.mode() & 0o022 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("unsafe log parent directory {}", path.display()),
        ));
    }
    Ok(())
}

fn create_dir(path: &Path) -> io::Result<()> {
    match DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
        Err(err) => return Err(err),
    }
    private_dir(path)
}

fn create_parent_dir(path: &Path) -> io::Result<()> {
    match DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
        Err(err) => return Err(err),
    }
    trusted_parent_dir(path)
}

fn open_file(path: &Path, write: bool, create_new: bool) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(write)
        .create_new(create_new)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let attr = file.metadata()?;
    if !attr.is_file()
        || attr.nlink() != 1
        || attr.uid() != geteuid().as_raw()
        || attr.mode() & 0o077 != 0
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("unsafe log file {}", path.display()),
        ));
    }
    Ok(file)
}

fn lock(dir: &Path, name: &str, operation: FlockOperation) -> io::Result<File> {
    let path = dir.join(name);
    let file = match open_file(&path, true, true) {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
            open_file(&path, operation != FlockOperation::LockShared, false)?
        }
        Err(err) => return Err(err),
    };
    linux_fs::flock(&file, operation)?;
    Ok(file)
}

struct Segment {
    id: u64,
    active: bool,
    path: PathBuf,
    bytes: u64,
    modified: SystemTime,
}

fn segments(dir: &Path) -> io::Result<Vec<Segment>> {
    let mut segments = Vec::new();
    for (index, entry) in fs::read_dir(dir)?.enumerate() {
        if index >= MAX_FILES * 4 {
            return Err(io::Error::other("too many log directory entries"));
        }
        let path = entry?.path();
        let Some((id, kind)) = path
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.split_once('.'))
        else {
            continue;
        };
        let active = match kind {
            "open" => true,
            "rlog" => false,
            _ => continue,
        };
        if id.len() != 20 || !id.bytes().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let id = id.parse().map_err(io::Error::other)?;
        let attr = fs::symlink_metadata(&path)?;
        if !attr.is_file()
            || attr.nlink() != 1
            || attr.uid() != geteuid().as_raw()
            || attr.mode() & 0o077 != 0
        {
            return Err(io::Error::other(format!(
                "unsafe log segment {}",
                path.display()
            )));
        }
        segments.try_reserve(1).map_err(io::Error::other)?;
        segments.push(Segment {
            id,
            active,
            path,
            bytes: attr.len(),
            modified: attr.modified()?,
        });
    }
    segments.sort_unstable_by_key(|file| file.id);
    if segments.windows(2).any(|pair| pair[0].id == pair[1].id) {
        return Err(io::Error::other("duplicate archive segment number"));
    }
    Ok(segments)
}

fn total_bytes(files: &[Segment]) -> io::Result<u64> {
    files.iter().try_fold(0u64, |total, file| {
        total
            .checked_add(file.bytes)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "log archive size overflow"))
    })
}

fn rooted(dir: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(dir) {
        Ok(_) => {}
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(err),
    }
    let Some(parent) = dir.parent() else {
        return Err(io::Error::other("missing log parent directory"));
    };
    trusted_parent_dir(parent)?;
    private_dir(dir)?;
    Ok(true)
}

pub struct Reader {
    pub boot: String,
    pub epoch: u64,
    input: BufReader<File>,
    left: u64,
    last: u64,
    path: PathBuf,
}

impl Reader {
    fn open(segment: &Segment) -> io::Result<Self> {
        let file = open_file(&segment.path, false, false)?;
        if segment.bytes > MAX_SEGMENT {
            return Err(io::Error::other("log segment exceeds size limit"));
        }
        let mut input = BufReader::new(file);
        let mut header = String::new();
        let len = (&mut input)
            .take(segment.bytes.min(128))
            .read_line(&mut header)? as u64;
        if len < segment.bytes.min(128) && !header.ends_with('\n') {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "log segment shortened during header read",
            ));
        }
        let header = header
            .strip_suffix('\n')
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "incomplete log header"))?;
        let mut fields = header.split('\t');
        let (Some(HEADER), Some(boot), Some(epoch), None) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid log segment header",
            ));
        };
        let epoch = epoch
            .parse::<u64>()
            .ok()
            .filter(|&epoch| epoch > 0)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid log epoch"))?;
        if !valid_boot(boot) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid archive boot ID",
            ));
        }
        Ok(Self {
            boot: boot.into(),
            epoch,
            input,
            left: segment.bytes.saturating_sub(len),
            last: 0,
            path: segment.path.clone(),
        })
    }

    pub fn next<'a>(&mut self, line: &'a mut String) -> io::Result<Option<Entry<'a>>> {
        if self.left == 0 {
            return Ok(None);
        }
        line.clear();
        let len = (&mut self.input)
            .take(self.left.min(MAX_RECORD_BYTES as u64))
            .read_line(line)? as u64;
        if len < self.left.min(MAX_RECORD_BYTES as u64) && !line.ends_with('\n') {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "log segment shortened during read",
            ));
        }
        self.left -= len;
        let record = line.strip_suffix('\n').ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("incomplete log record in {}", self.path.display()),
            )
        })?;
        let entry = Entry::parse(record)?;
        if entry.seq <= self.last {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "archive records are out of order",
            ));
        }
        self.last = entry.seq;
        Ok(Some(entry))
    }
}

pub fn snapshot(dir: &Path) -> io::Result<Vec<Reader>> {
    if !rooted(dir)? {
        return Ok(Vec::new());
    }
    let _lock = lock(dir, "archive.lock", FlockOperation::LockShared)?;
    let files = segments(dir)?;
    let mut readers = Vec::new();
    readers
        .try_reserve_exact(files.len())
        .map_err(io::Error::other)?;
    for segment in files {
        match Reader::open(&segment) {
            Ok(reader) => readers.push(reader),
            Err(err) => eprintln!("rynlog: skipping {}: {err}", segment.path.display()),
        }
    }
    Ok(readers)
}

pub fn disk_usage(dir: &Path) -> io::Result<u64> {
    if !rooted(dir)? {
        return Ok(0);
    }
    let _lock = lock(dir, "archive.lock", FlockOperation::LockShared)?;
    total_bytes(&segments(dir)?)
}

pub fn vacuum(dir: &Path, limit: u64) -> io::Result<(u64, u64)> {
    if !rooted(dir)? {
        return Ok((0, 0));
    }
    let _lock = lock(dir, "archive.lock", FlockOperation::LockExclusive)?;
    prune(dir, limit)
}

pub fn vacuum_age(dir: &Path, max_age: Duration) -> io::Result<(u64, u64)> {
    if max_age.is_zero() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "log retention age must be greater than zero",
        ));
    }
    if !rooted(dir)? {
        return Ok((0, 0));
    }
    let _lock = lock(dir, "archive.lock", FlockOperation::LockExclusive)?;
    let files = segments(dir)?;
    let before = total_bytes(&files)?;
    let now = SystemTime::now();
    let mut remaining = before;
    for file in files.iter().filter(|file| !file.active) {
        if now
            .duration_since(file.modified)
            .is_ok_and(|age| age >= max_age)
        {
            fs::remove_file(&file.path)?;
            remaining -= file.bytes;
        }
    }
    if remaining != before {
        File::open(dir)?.sync_all()?;
    }
    Ok((before - remaining, remaining))
}

pub fn next_expiration(dir: &Path, max_age: Duration) -> io::Result<Option<SystemTime>> {
    if max_age.is_zero() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "log retention age must be greater than zero",
        ));
    }
    if !rooted(dir)? {
        return Ok(None);
    }
    let _lock = lock(dir, "archive.lock", FlockOperation::LockShared)?;
    Ok(segments(dir)?
        .into_iter()
        .filter(|file| !file.active)
        .filter_map(|file| file.modified.checked_add(max_age))
        .min())
}

fn prune(dir: &Path, limit: u64) -> io::Result<(u64, u64)> {
    let files = segments(dir)?;
    let mut count = files.len();
    let mut total = total_bytes(&files)?;
    let before = total;
    for file in files.iter().filter(|file| !file.active) {
        if total <= limit && count <= MAX_FILES {
            break;
        }
        fs::remove_file(&file.path)?;
        total -= file.bytes;
        count -= 1;
    }
    if count != files.len() {
        File::open(dir)?.sync_all()?;
    }
    Ok((before - total, total))
}

struct OpenSegment {
    id: u64,
    bytes: u64,
    file: BufWriter<File>,
}

pub struct Writer {
    dir: PathBuf,
    boot: String,
    pub cursor: Cursor,
    segment_limit: u64,
    archive_limit: u64,
    sync: bool,
    next_segment: u64,
    active: Option<OpenSegment>,
    _writer_lock: File,
}

impl Writer {
    pub fn open(
        dir: PathBuf,
        boot: String,
        segment_limit: u64,
        archive_limit: u64,
        sync: bool,
    ) -> io::Result<Self> {
        if !(4096..=MAX_SEGMENT).contains(&segment_limit)
            || archive_limit < segment_limit
            || !valid_boot(&boot)
        {
            return Err(io::Error::other(
                "segment size must be 4K to 16M, with archive size at least one segment",
            ));
        }
        let parent = dir
            .parent()
            .and_then(Path::parent)
            .ok_or_else(|| io::Error::other("missing archive directory"))?;
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)?;
        create_parent_dir(
            dir.parent()
                .ok_or_else(|| io::Error::other("missing log parent"))?,
        )?;
        create_dir(&dir)?;
        let writer_lock = lock(
            &dir,
            "writer.lock",
            FlockOperation::NonBlockingLockExclusive,
        )?;
        let _lock = lock(&dir, "archive.lock", FlockOperation::LockExclusive)?;
        let files = segments(&dir)?;
        let last_id = files.last().map_or(0, |segment| segment.id);
        let mut cursor = Cursor::default();
        for file in files.iter().rev() {
            // Normal recovery scans the last segment only. Older segments are
            // inspected only if the newest has no usable sequence.
            if !file.active && cursor.epoch != 0 {
                continue;
            }
            let repaired = recover(&dir, file, &boot)?;
            if let Some((id, resume)) = repaired
                && id == boot
                && cursor.epoch == 0
            {
                cursor = resume;
            }
        }
        prune(&dir, archive_limit)?;
        let next_segment = last_id
            .checked_add(1)
            .ok_or_else(|| io::Error::other("archive sequence exhausted"))?;
        Ok(Self {
            dir,
            boot,
            cursor,
            segment_limit,
            archive_limit,
            sync,
            next_segment,
            active: None,
            _writer_lock: writer_lock,
        })
    }

    pub fn active_segment_id(&self) -> Option<u64> {
        self.active.as_ref().map(|segment| segment.id)
    }

    pub fn append(&mut self, batch: Batch<'_>) -> io::Result<()> {
        if batch.records.is_empty() && self.active.is_none() {
            self.cursor = Cursor {
                epoch: batch.epoch,
                seq: batch.available,
            };
            return Ok(());
        }
        let _lock = lock(&self.dir, "archive.lock", FlockOperation::LockExclusive)?;
        let mut rotated = false;
        if self.cursor.epoch != batch.epoch {
            self.seal()?;
            self.cursor = Cursor {
                epoch: batch.epoch,
                seq: 0,
            };
            rotated = true;
        }
        if batch.records.is_empty() {
            return Ok(());
        }
        for line in batch.records.split_inclusive('\n') {
            if self
                .active
                .as_ref()
                .is_some_and(|file| file.bytes + line.len() as u64 > self.segment_limit)
            {
                self.seal()?;
                rotated = true;
            }
            if self.active.is_none() {
                rotated = true;
                let id = self.next_segment;
                self.next_segment = id
                    .checked_add(1)
                    .ok_or_else(|| io::Error::other("archive sequence exhausted"))?;
                let mut file =
                    BufWriter::new(open_file(&segment_path(&self.dir, id, true), true, true)?);
                let header = format!("{HEADER}\t{}\t{}\n", self.boot, batch.epoch);
                file.write_all(header.as_bytes())?;
                self.active = Some(OpenSegment {
                    id,
                    bytes: header.len() as u64,
                    file,
                });
            }
            let file = self
                .active
                .as_mut()
                .ok_or_else(|| io::Error::other("missing active log segment"))?;
            file.file.write_all(line.as_bytes())?;
            file.bytes += line.len() as u64;
            self.cursor.seq = Entry::parse(line.trim_end_matches('\n'))?.seq;
        }
        if let Some(active) = &mut self.active {
            active.file.flush()?;
            if self.sync {
                active.file.get_ref().sync_data()?;
                if rotated {
                    File::open(&self.dir)?.sync_all()?;
                }
            }
        }
        // Account for the whole possible active segment. This keeps the byte
        // cap true without scanning the archive on every received batch.
        if rotated {
            prune(
                &self.dir,
                self.archive_limit
                    .saturating_sub(self.segment_limit)
                    .saturating_add(self.active.as_ref().map_or(0, |file| file.bytes)),
            )?;
        }
        Ok(())
    }

    pub fn finish(mut self) -> io::Result<()> {
        let _lock = lock(&self.dir, "archive.lock", FlockOperation::LockExclusive)?;
        self.seal()
    }

    fn seal(&mut self) -> io::Result<()> {
        if let Some(mut active) = self.active.take() {
            active.file.flush()?;
            active.file.get_ref().sync_data()?;
            fs::rename(
                segment_path(&self.dir, active.id, true),
                segment_path(&self.dir, active.id, false),
            )?;
            File::open(&self.dir)?.sync_all()?;
        }
        Ok(())
    }
}

fn segment_path(dir: &Path, id: u64, active: bool) -> PathBuf {
    dir.join(format!("{id:020}.{}", if active { "open" } else { "rlog" }))
}

fn recover(
    dir: &Path,
    segment: &Segment,
    wanted_boot: &str,
) -> io::Result<Option<(String, Cursor)>> {
    let mut reader = match Reader::open(segment) {
        Ok(reader) => reader,
        Err(err) if err.kind() != io::ErrorKind::InvalidData => return Err(err),
        Err(err) => {
            eprintln!(
                "rynlogd: could not recover {}: {err}",
                segment.path.display()
            );
            if segment.active {
                fs::rename(&segment.path, segment_path(dir, segment.id, false))?;
                File::open(dir)?.sync_all()?;
            }
            return Ok(None);
        }
    };
    if !segment.active && reader.boot != wanted_boot {
        return Ok(None);
    }
    let mut good = reader.input.stream_position()?;
    let mut line = String::new();
    loop {
        match reader.next(&mut line) {
            Ok(Some(_)) => good += line.len() as u64,
            Ok(None) => break,
            Err(err) if err.kind() != io::ErrorKind::InvalidData => return Err(err),
            Err(err) => {
                eprintln!(
                    "rynlogd: recovered valid prefix of {}: {err}",
                    segment.path.display()
                );
                break;
            }
        }
    }
    if segment.active {
        if reader.last == 0 {
            fs::remove_file(&segment.path)?;
        } else {
            let file = open_file(&segment.path, true, false)?;
            file.set_len(good)?;
            file.sync_data()?;
            fs::rename(&segment.path, segment_path(dir, segment.id, false))?;
        }
        File::open(dir)?.sync_all()?;
    }
    Ok((reader.last > 0).then_some((
        reader.boot,
        Cursor {
            epoch: reader.epoch,
            seq: reader.last,
        },
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::FileTimes;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::{AtomicU64, Ordering};

    const BOOT_A: &str = "00000000-0000-0000-0000-000000000001";
    const BOOT_B: &str = "00000000-0000-0000-0000-000000000002";
    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!(
                "rynit-archive-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            DirBuilder::new().mode(0o700).create(&root).unwrap();
            Self(root)
        }
        fn archive(&self) -> PathBuf {
            self.0.join("rynit/log")
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn append(writer: &mut Writer, epoch: u64, first: u64, count: u64, message: &str) {
        let mut records = String::new();
        for seq in first..first + count {
            use std::fmt::Write;
            writeln!(
                records,
                "{seq}\t{seq}\t1000\tinfo\tfixture.service\t{message}"
            )
            .unwrap();
        }
        let available = first + count - 1;
        let encoded = format!("{epoch}\t{available}\t0\n{records}");
        let batch = Batch::parse(&encoded, writer.cursor).unwrap();
        writer.append(batch).unwrap();
    }

    #[test]
    fn archive_directories_locks_and_segments_are_owner_only() {
        let temporary = Temp::new();
        let dir = temporary.archive();
        let mut writer = Writer::open(dir.clone(), BOOT_A.into(), 4096, 16384, true).unwrap();

        for path in [dir.parent().unwrap(), dir.as_path()] {
            assert_eq!(fs::metadata(path).unwrap().mode() & 0o777, 0o700);
        }
        for name in ["writer.lock", "archive.lock"] {
            assert_eq!(fs::metadata(dir.join(name)).unwrap().mode() & 0o777, 0o600);
        }

        append(&mut writer, 17, 1, 1, "private record");
        let active = segment_path(&dir, 1, true);
        assert_eq!(fs::metadata(&active).unwrap().mode() & 0o777, 0o600);
        writer.finish().unwrap();
        assert_eq!(
            fs::metadata(segment_path(&dir, 1, false)).unwrap().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn archive_refuses_group_or_other_accessible_directories() {
        let temporary = Temp::new();
        let dir = temporary.archive();
        DirBuilder::new()
            .mode(0o700)
            .create(dir.parent().unwrap())
            .unwrap();
        DirBuilder::new().mode(0o755).create(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();

        assert_eq!(
            disk_usage(&dir).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
        let error = Writer::open(dir, BOOT_A.into(), 4096, 16384, true)
            .err()
            .expect("writer must refuse a readable archive directory");
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn aggregate_log_archive_size_rejects_u64_overflow() {
        let segment = |bytes| Segment {
            id: 1,
            active: false,
            path: PathBuf::new(),
            bytes,
            modified: SystemTime::UNIX_EPOCH,
        };

        assert_eq!(total_bytes(&[segment(10), segment(20)]).unwrap(), 30);
        assert_eq!(
            total_bytes(&[segment(u64::MAX), segment(1)])
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn missing_archive_does_not_block_live_logs_when_state_parent_is_public() {
        let temporary = Temp::new();
        let dir = temporary.archive();
        DirBuilder::new()
            .mode(0o755)
            .create(dir.parent().unwrap())
            .unwrap();
        fs::set_permissions(dir.parent().unwrap(), fs::Permissions::from_mode(0o755)).unwrap();

        assert!(!dir.exists());
        assert!(snapshot(&dir).unwrap().is_empty());
        assert_eq!(disk_usage(&dir).unwrap(), 0);
        assert_eq!(vacuum(&dir, 4096).unwrap(), (0, 0));
        assert_eq!(vacuum_age(&dir, Duration::from_secs(60)).unwrap(), (0, 0));
        assert_eq!(
            next_expiration(&dir, Duration::from_secs(60)).unwrap(),
            None
        );
    }

    #[test]
    fn existing_archive_keeps_private_data_under_a_readable_trusted_parent() {
        let temporary = Temp::new();
        let dir = temporary.archive();
        DirBuilder::new()
            .mode(0o755)
            .create(dir.parent().unwrap())
            .unwrap();
        fs::set_permissions(dir.parent().unwrap(), fs::Permissions::from_mode(0o755)).unwrap();
        DirBuilder::new().mode(0o700).create(&dir).unwrap();

        let mut writer = Writer::open(dir.clone(), BOOT_A.into(), 4096, 16384, true).unwrap();
        append(&mut writer, 23, 1, 1, "private record");
        writer.finish().unwrap();

        assert_eq!(
            fs::metadata(dir.parent().unwrap()).unwrap().mode() & 0o777,
            0o755
        );
        assert_eq!(fs::metadata(&dir).unwrap().mode() & 0o777, 0o700);
        assert_eq!(snapshot(&dir).unwrap().len(), 1);
    }

    #[test]
    fn existing_archive_rejects_a_writable_parent() {
        let temporary = Temp::new();
        let dir = temporary.archive();
        DirBuilder::new()
            .mode(0o777)
            .create(dir.parent().unwrap())
            .unwrap();
        fs::set_permissions(dir.parent().unwrap(), fs::Permissions::from_mode(0o777)).unwrap();
        DirBuilder::new().mode(0o700).create(&dir).unwrap();

        assert_eq!(
            snapshot(&dir)
                .err()
                .expect("reader must reject a writable parent")
                .kind(),
            io::ErrorKind::PermissionDenied
        );
        let error = Writer::open(dir, BOOT_A.into(), 4096, 16384, true)
            .err()
            .expect("writer must reject a writable parent");
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn retention_age_parser_accepts_supported_units_and_rejects_invalid_values() {
        assert_eq!(duration("30s").unwrap(), Duration::from_secs(30));
        assert_eq!(duration("15m").unwrap(), Duration::from_secs(900));
        assert_eq!(duration("24h").unwrap(), Duration::from_secs(86_400));
        assert_eq!(duration("7d").unwrap(), Duration::from_secs(604_800));
        assert_eq!(duration("1w").unwrap(), Duration::from_secs(604_800));
        assert!(duration("0s").is_err());
        assert!(duration("4x").is_err());
        assert!(duration("18446744073709551615w").is_err());
    }

    #[test]
    fn age_vacuum_removes_expired_sealed_segments_and_preserves_new_and_active() {
        let temporary = Temp::new();
        let dir = temporary.archive();

        let mut writer = Writer::open(dir.clone(), BOOT_A.into(), 4096, 16384, true).unwrap();
        append(&mut writer, 17, 1, 1, "old segment");
        writer.finish().unwrap();
        let old_path = segment_path(&dir, 1, false);
        let old_time = SystemTime::UNIX_EPOCH + Duration::from_secs(1);
        OpenOptions::new()
            .write(true)
            .open(&old_path)
            .unwrap()
            .set_times(FileTimes::new().set_modified(old_time))
            .unwrap();
        let old_bytes = fs::metadata(&old_path).unwrap().len();

        let mut writer = Writer::open(dir.clone(), BOOT_A.into(), 4096, 16384, true).unwrap();
        append(&mut writer, 17, 2, 1, "new sealed segment");
        writer.finish().unwrap();
        let new_path = segment_path(&dir, 2, false);
        let new_time = fs::metadata(&new_path).unwrap().modified().unwrap();
        let new_bytes = fs::metadata(&new_path).unwrap().len();

        let mut writer = Writer::open(dir.clone(), BOOT_A.into(), 4096, 16384, true).unwrap();
        append(&mut writer, 17, 3, 1, "active segment");
        let active_path = segment_path(&dir, 3, true);
        let active_bytes = fs::metadata(&active_path).unwrap().len();
        OpenOptions::new()
            .write(true)
            .open(&active_path)
            .unwrap()
            .set_times(FileTimes::new().set_modified(old_time))
            .unwrap();
        let age = Duration::from_secs(60);
        assert_eq!(next_expiration(&dir, age).unwrap(), Some(old_time + age));

        let (removed, remaining) = vacuum_age(&dir, age).unwrap();
        assert_eq!(removed, old_bytes);
        assert_eq!(remaining, new_bytes + active_bytes);
        assert!(!old_path.exists());
        assert!(new_path.exists());
        assert!(active_path.exists());
        assert_eq!(next_expiration(&dir, age).unwrap(), Some(new_time + age));
        assert_eq!(writer.active_segment_id(), Some(3));
    }

    #[test]
    fn short_read_during_recovery_leaves_active_file_intact() {
        let temporary = Temp::new();
        let dir = temporary.archive();
        let mut writer = Writer::open(dir.clone(), BOOT_A.into(), 4096, 16384, true).unwrap();
        append(&mut writer, 17, 1, 3, "valid");
        drop(writer);
        let mut segment = segments(&dir).unwrap().pop().unwrap();
        let original = fs::read(&segment.path).unwrap();
        segment.bytes += 1;
        assert_eq!(
            recover(&dir, &segment, BOOT_A).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
        assert_eq!(fs::read(&segment.path).unwrap(), original);
        assert!(!segment_path(&dir, segment.id, false).exists());
        fs::remove_file(&segment.path).unwrap();
        assert_eq!(
            recover(&dir, &segment, BOOT_A).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
    }

    #[test]
    fn recovery_refuses_hardlinked_archive_files() {
        let temporary = Temp::new();
        let dir = temporary.archive();
        let mut writer = Writer::open(dir.clone(), BOOT_A.into(), 4096, 16384, true).unwrap();
        append(&mut writer, 17, 1, 1, "keep");
        drop(writer);
        let path = segment_path(&dir, 1, true);
        let alias = dir.join("alias");
        fs::hard_link(&path, &alias).unwrap();
        assert!(Writer::open(dir.clone(), BOOT_A.into(), 4096, 16384, true).is_err());
        assert_eq!(fs::read(path).unwrap(), fs::read(alias).unwrap());
    }

    #[test]
    fn recovers_torn_tail_and_resumes_without_replaying_records() {
        let temporary = Temp::new();
        let dir = temporary.archive();
        let mut writer = Writer::open(dir.clone(), BOOT_A.into(), 4096, 16384, true).unwrap();
        assert!(Writer::open(dir.clone(), BOOT_A.into(), 4096, 16384, true).is_err());
        append(&mut writer, 17, 1, 3, "one line\twith text");
        drop(writer);
        let path = segment_path(&dir, 1, true);
        OpenOptions::new()
            .append(true)
            .open(path)
            .unwrap()
            .write_all(b"4\t40\ttorn")
            .unwrap();
        let mut writer = Writer::open(dir.clone(), BOOT_A.into(), 4096, 16384, true).unwrap();
        assert_eq!(writer.cursor, Cursor { epoch: 17, seq: 3 });
        append(&mut writer, 17, 4, 2, "after restart");
        let mut seqs = Vec::new();
        for mut reader in snapshot(&dir).unwrap() {
            assert_eq!(reader.epoch, 17);
            let mut line = String::new();
            while let Some(entry) = reader.next(&mut line).unwrap() {
                seqs.push(entry.seq);
            }
        }
        assert_eq!(seqs, [1, 2, 3, 4, 5]);
    }

    #[test]
    fn rotation_bounds_archive_and_vacuum_preserves_active_segment() {
        let temporary = Temp::new();
        let dir = temporary.archive();
        let mut writer = Writer::open(dir.clone(), BOOT_A.into(), 4096, 8192, false).unwrap();
        let message = "x".repeat(700);
        for first in (1..85).step_by(4) {
            append(&mut writer, 21, first, 4, &message);
            assert!(disk_usage(&dir).unwrap() <= 8192);
        }
        let (removed, remaining) = vacuum(&dir, 1).unwrap();
        assert!(removed > 0);
        assert!(remaining > 0);
        assert_eq!(segments(&dir).unwrap().len(), 1);
        assert!(segments(&dir).unwrap()[0].active);
    }

    #[test]
    fn previous_boot_is_readable_but_does_not_supply_current_cursor() {
        let temporary = Temp::new();
        let dir = temporary.archive();
        let mut writer = Writer::open(dir.clone(), BOOT_A.into(), 4096, 16384, false).unwrap();
        append(&mut writer, 11, 1, 1, "old boot");
        drop(writer);
        let mut writer = Writer::open(dir.clone(), BOOT_B.into(), 4096, 16384, false).unwrap();
        assert_eq!(writer.cursor, Cursor::default());
        append(&mut writer, 11, 1, 1, "new boot, same epoch value");
        let readers = snapshot(&dir).unwrap();
        assert_eq!(
            readers
                .iter()
                .map(|reader| reader.boot.as_str())
                .collect::<Vec<_>>(),
            [BOOT_A, BOOT_B]
        );
    }
}
