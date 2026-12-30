//! Runtime checks for storage resources that outlive the PID 1 image.

use std::collections::hash_map::DefaultHasher;
use std::fs::{self, File};
use std::hash::{Hash, Hasher};
use std::io::{self, Read};
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};

const MAX_PROC_SWAPS_BYTES: u64 = 1024 * 1024;
const MAX_PROC_SWAP_ENTRIES: usize = 4096;

/// Keep the swap worker and the PID 1 handoff validator on the same identity
/// function. The descriptor is opened before activation, so these values refer
/// to the pinned source object rather than a later pathname lookup.
pub fn swap_identity(dev: u64, ino: u64, rdev: u64) -> u64 {
    let mut hasher = DefaultHasher::new();
    (dev, ino, rdev).hash(&mut hasher);
    hasher.finish().max(1)
}

/// Verify that an active swap record still names the configured source and,
/// for ZRAM, that the configured capacity remains initialized in sysfs.
pub fn validate_active_swap(
    path: &Path,
    expected_identity: u128,
    zram_bytes: Option<u64>,
) -> io::Result<()> {
    let metadata = fs::metadata(path)?;
    let kind = metadata.file_type();
    let is_block = kind.is_block_device();
    if metadata.uid() != 0 || !(is_block || (kind.is_file() && metadata.mode() & 0o077 == 0)) {
        return Err(invalid(
            "swap source is no longer a protected root resource",
        ));
    }
    let actual_identity = swap_identity(metadata.dev(), metadata.ino(), metadata.rdev());
    if u128::from(actual_identity) != expected_identity {
        return Err(invalid("swap source identity changed during PID 1 handoff"));
    }

    let mut proc_swaps = String::new();
    File::open("/proc/swaps")?
        .take(MAX_PROC_SWAPS_BYTES + 1)
        .read_to_string(&mut proc_swaps)?;
    if proc_swaps.len() as u64 > MAX_PROC_SWAPS_BYTES {
        return Err(invalid("/proc/swaps exceeds the handoff validation limit"));
    }
    if !proc_swaps_contains(&proc_swaps, &metadata, is_block)? {
        return Err(invalid(
            "configured swap source is not active in the kernel",
        ));
    }

    if let Some(bytes) = zram_bytes {
        let sys = zram_sysfs_path(path, metadata.rdev())?;
        let size = read_bounded(&sys.join("disksize"), 64)?;
        if size.trim().parse::<u64>().ok() != Some(bytes) {
            return Err(invalid("active ZRAM capacity differs from its unit"));
        }
    }
    Ok(())
}

fn proc_swaps_contains(contents: &str, source: &fs::Metadata, is_block: bool) -> io::Result<bool> {
    let mut entries = 0usize;
    for (line_number, line) in contents.lines().enumerate() {
        if line_number == 0 {
            continue;
        }
        if line.trim().is_empty() {
            continue;
        }
        entries += 1;
        if entries > MAX_PROC_SWAP_ENTRIES {
            return Err(invalid("/proc/swaps has too many entries"));
        }
        let Some(encoded_path) = line.split_ascii_whitespace().next() else {
            return Err(invalid("malformed /proc/swaps entry"));
        };
        let decoded = decode_proc_path(encoded_path)?;
        let candidate = match fs::metadata(decoded) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        if is_block {
            if candidate.file_type().is_block_device() && candidate.rdev() == source.rdev() {
                return Ok(true);
            }
        } else if candidate.is_file()
            && candidate.dev() == source.dev()
            && candidate.ino() == source.ino()
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn decode_proc_path(encoded: &str) -> io::Result<PathBuf> {
    let bytes = encoded.as_bytes();
    let mut decoded = Vec::new();
    decoded
        .try_reserve_exact(bytes.len())
        .map_err(io::Error::other)?;
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'\\' {
            decoded.push(bytes[index]);
            index += 1;
            continue;
        }
        if index + 3 >= bytes.len()
            || !bytes[index + 1..index + 4]
                .iter()
                .all(|byte| (b'0'..=b'7').contains(byte))
        {
            return Err(invalid("malformed escaped path in /proc/swaps"));
        }
        let value = u16::from(bytes[index + 1] - b'0') * 64
            + u16::from(bytes[index + 2] - b'0') * 8
            + u16::from(bytes[index + 3] - b'0');
        let value =
            u8::try_from(value).map_err(|_| invalid("octal path escape exceeds one byte"))?;
        if value == 0 {
            return Err(invalid("NUL in escaped /proc/swaps path"));
        }
        decoded.push(value);
        index += 4;
    }
    Ok(PathBuf::from(std::ffi::OsString::from_vec(decoded)))
}

fn zram_sysfs_path(path: &Path, rdev: u64) -> io::Result<PathBuf> {
    if !path.is_absolute() {
        return Err(invalid("ZRAM source path is not absolute"));
    }
    let device = path.file_name();
    let sys = fs::canonicalize(format!(
        "/sys/dev/block/{}:{}",
        rustix::fs::major(rdev),
        rustix::fs::minor(rdev)
    ))?;
    if sys.parent() != Some(Path::new("/sys/devices/virtual/block"))
        || sys.file_name() != device
        || !device
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_prefix("zram"))
            .is_some_and(|id| id.parse::<u32>().is_ok())
    {
        return Err(invalid("swap unit no longer identifies its ZRAM device"));
    }
    Ok(sys)
}

fn read_bounded(path: &Path, limit: u64) -> io::Result<String> {
    let mut value = String::new();
    File::open(path)?
        .take(limit + 1)
        .read_to_string(&mut value)?;
    if value.len() as u64 > limit {
        return Err(invalid("oversized sysfs value during swap validation"));
    }
    Ok(value)
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::{decode_proc_path, proc_swaps_contains};
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::path::Path;

    #[test]
    fn proc_swap_path_decodes_kernel_octal_escapes() {
        assert_eq!(
            decode_proc_path(r"/swap\040area\134backup").unwrap(),
            Path::new("/swap area\\backup")
        );
        assert_eq!(
            decode_proc_path(r"/swap\011tab\012line").unwrap(),
            Path::new("/swap\ttab\nline")
        );
    }

    #[test]
    fn proc_swap_path_rejects_malformed_and_nul_escapes() {
        assert!(decode_proc_path(r"/swap\0bad").is_err());
        assert!(decode_proc_path(r"/swap\777").is_err());
        assert!(decode_proc_path(r"/swap\040x").is_ok());
    }

    #[test]
    fn proc_swaps_matches_an_escaped_swapfile_by_inode() {
        let path =
            std::env::temp_dir().join(format!("rynit swap\\identity {}", std::process::id()));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        file.write_all(b"test").unwrap();
        drop(file);
        let metadata = fs::metadata(&path).unwrap();
        let encoded = path
            .to_string_lossy()
            .replace('\\', r"\134")
            .replace(' ', r"\040");
        let rows = format!("Filename Type Size Used Priority\n{encoded} file 1 0 -2\n");
        assert!(proc_swaps_contains(&rows, &metadata, false).unwrap());
        assert!(
            !proc_swaps_contains(
                "Filename Type Size Used Priority\n/tmp/another-swap file 1 0 -2\n",
                &metadata,
                false
            )
            .unwrap()
        );
        fs::remove_file(path).unwrap();
    }
}
