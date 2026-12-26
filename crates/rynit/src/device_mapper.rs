//! Bounded validation of live device-mapper crypt mappings.

use crate::crypttab::valid_mapping;
use rustix::fs::makedev;
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::Path;

const MAX_BLOCK_DEVICES: usize = 4096;
const MAX_MAPPING_SLAVES: usize = 4096;

#[derive(Debug)]
pub struct Mapping {
    pub uuid: String,
    pub dev: u64,
    pub slaves: Vec<u64>,
}

impl Mapping {
    pub fn identity(&self, name: &str) -> Option<u128> {
        let header = self
            .uuid
            .strip_prefix("CRYPT-LUKS2-")
            .or_else(|| self.uuid.strip_prefix("CRYPT-LUKS1-"))?;
        let (uuid, mapped_name) = header.split_once('-')?;
        if mapped_name != name || uuid.len() != 32 || !uuid.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u128::from_str_radix(uuid, 16)
            .ok()
            .filter(|identity| *identity != 0)
    }
}

pub fn find_mapping(name: &str) -> io::Result<Option<Mapping>> {
    if !valid_mapping(name) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid device-mapper mapping name",
        ));
    }
    for (index, result) in fs::read_dir("/sys/block")?.enumerate() {
        if index >= MAX_BLOCK_DEVICES {
            return Err(invalid("too many block devices during mapper lookup"));
        }
        let entry = result?;
        if !entry.file_name().to_string_lossy().starts_with("dm-") {
            continue;
        }
        let device = entry.path();
        match read_bounded(&device.join("dm/name"), 512) {
            Ok(mapped_name) if mapped_name.trim_end() == name => {
                let uuid = read_bounded(&device.join("dm/uuid"), 512)?
                    .trim()
                    .to_owned();
                let dev = parse_device_number(&read_bounded(&device.join("dev"), 64)?)?;
                let slaves_dir = device.join("slaves");
                let mut slaves = Vec::new();
                for (slave_index, result) in fs::read_dir(slaves_dir)?.enumerate() {
                    if slave_index >= MAX_MAPPING_SLAVES {
                        return Err(invalid("too many device-mapper slaves"));
                    }
                    let slave = result?;
                    let value = read_bounded(&slave.path().join("dev"), 64)?;
                    slaves.push(parse_device_number(&value)?);
                }
                if slaves.is_empty() {
                    return Err(invalid("active device-mapper mapping has no slave devices"));
                }
                return Ok(Some(Mapping { uuid, dev, slaves }));
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(None)
}

/// Require the configured source, kernel mapping identity, mapper alias and
/// immediate backing device to agree before carrying a live mapping across
/// exec. This deliberately refuses stacked or otherwise unrepresented state.
pub fn validate_mapping(name: &str, expected_identity: u128, source: &Path) -> io::Result<()> {
    if expected_identity == 0 {
        return Err(invalid("zero LUKS mapping identity"));
    }
    let source_metadata = fs::metadata(source)?;
    if !source_metadata.file_type().is_block_device() || source_metadata.uid() != 0 {
        return Err(invalid(
            "configured LUKS source is not a root-owned block device",
        ));
    }
    let mapping = find_mapping(name)?
        .ok_or_else(|| invalid("active LUKS mapping is absent from device-mapper"))?;
    if mapping.identity(name) != Some(expected_identity) {
        return Err(invalid("active LUKS mapping UUID or name changed"));
    }
    if !mapping.slaves.contains(&source_metadata.rdev()) {
        return Err(invalid(
            "active LUKS mapping is backed by a different block device",
        ));
    }
    let alias = fs::metadata(Path::new("/dev/mapper").join(name))?;
    if !alias.file_type().is_block_device() || alias.rdev() != mapping.dev {
        return Err(invalid("active LUKS mapper alias changed device identity"));
    }
    Ok(())
}

fn parse_device_number(value: &str) -> io::Result<u64> {
    let (major, minor) = value
        .trim()
        .split_once(':')
        .ok_or_else(|| invalid("invalid device number in sysfs"))?;
    let major = major
        .parse::<u32>()
        .map_err(|_| invalid("invalid major number in sysfs"))?;
    let minor = minor
        .parse::<u32>()
        .map_err(|_| invalid("invalid minor number in sysfs"))?;
    Ok(makedev(major, minor))
}

fn read_bounded(path: &Path, limit: u64) -> io::Result<String> {
    let mut text = String::new();
    File::open(path)?
        .take(limit + 1)
        .read_to_string(&mut text)?;
    if text.len() as u64 > limit {
        return Err(invalid("oversized device-mapper sysfs attribute"));
    }
    Ok(text)
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::Mapping;

    #[test]
    fn mapping_identity_requires_luks_uuid_and_exact_mapping_name() {
        let mapping = Mapping {
            uuid: "CRYPT-LUKS2-00112233445566778899aabbccddeeff-data".into(),
            dev: 1,
            slaves: vec![2],
        };
        assert_eq!(
            mapping.identity("data"),
            Some(0x00112233445566778899aabbccddeeff)
        );
        assert_eq!(mapping.identity("other"), None);
        assert_eq!(
            Mapping {
                uuid: "CRYPT-LUKS2-invalid-data".into(),
                dev: 1,
                slaves: vec![2],
            }
            .identity("data"),
            None
        );
    }
}
