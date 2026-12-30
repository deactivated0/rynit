//! Key-file LUKS configuration and crypttab dependencies.

use crate::config::{Kind, Unit, normalized_path};
use std::fmt::Write;
use std::io;
use std::path::{Path, PathBuf};

pub const PATH: &str = "/etc/crypttab";
const TARGET: &str = "cryptsetup.target";
const MAX_ENTRIES: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CryptSpec {
    pub name: String,
    pub device: String,
    pub key: PathBuf,
    pub read_only: bool,
}

impl CryptSpec {
    pub fn parse(name: &str, what: &str, key: &str, read_only: bool) -> io::Result<Self> {
        if !valid_mapping(name) {
            return Err(invalid("invalid LUKS mapping name"));
        }
        let device = if let Some(uuid) = what.strip_prefix("UUID=") {
            luks_uuid(uuid).ok_or_else(|| invalid("invalid LUKS UUID"))?;
            format!("/dev/disk/by-uuid/{}", uuid.to_ascii_lowercase())
        } else {
            let path = normalized_path(what)?;
            if !path.starts_with("/dev") || path == Path::new("/dev") {
                return Err(invalid(
                    "LUKS sources must use UUID= or a device path under /dev",
                ));
            }
            what.into()
        };
        Ok(Self {
            name: name.into(),
            device,
            key: normalized_path(key)?,
            read_only,
        })
    }
}

#[doc(hidden)]
pub fn valid_mapping(name: &str) -> bool {
    name.len() <= 80
        && name
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte))
        && !name.contains("..")
        && name != "control"
}

#[doc(hidden)]
pub fn luks_uuid(uuid: &str) -> Option<u128> {
    let parts = uuid.split('-');
    if parts.clone().map(str::len).ne([8, 4, 4, 4, 12])
        || !parts
            .clone()
            .all(|part| part.bytes().all(|byte| byte.is_ascii_hexdigit()))
    {
        return None;
    }
    let mut value = 0u128;
    for part in parts {
        value = (value << (part.len() * 4)) | u128::from_str_radix(part, 16).ok()?;
    }
    (value != 0).then_some(value)
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

pub(crate) fn generate(units: &mut Vec<Unit>, source: &Path, contents: &str) -> io::Result<()> {
    let local_fs = units
        .iter()
        .position(|unit| unit.name == "local-fs.service" && unit.kind == Kind::Target)
        .ok_or_else(|| invalid("native crypttab requires native fstab"))?;
    let mut group = Unit::parse(
        TARGET,
        "[Unit]\nDescription=Unlock configured LUKS volumes\n",
        source.into(),
    )?;
    let mut generated = Vec::new();
    for (index, record) in contents.lines().enumerate() {
        let record = record
            .split_once('#')
            .map_or(record, |(value, _)| value)
            .trim();
        if record.is_empty() {
            continue;
        }
        if generated.len() == MAX_ENTRIES {
            return Err(invalid("too many crypttab records"));
        }
        let (unit, auto, fail) = parse_record(source, record)
            .map_err(|err| invalid(format!("{}:{}: {err}", source.display(), index + 1)))?;
        if auto {
            if fail {
                group.requires.push(unit.name.clone());
            } else {
                group.wants.push(unit.name.clone());
            }
        }
        generated.push(unit);
    }
    if !generated.is_empty() {
        units[local_fs].requires.push(group.name.clone());
        units.push(group);
        units.extend(generated);
    }
    Ok(())
}

fn parse_record(source: &Path, record: &str) -> io::Result<(Unit, bool, bool)> {
    let mut fields = record.split_ascii_whitespace();
    let (Some(name), Some(device), Some(key)) = (fields.next(), fields.next(), fields.next())
    else {
        return Err(invalid("expected LUKS name, device and key file"));
    };
    let option = fields.next();
    if fields.next().is_some() || !valid_mapping(name) {
        return Err(invalid("invalid crypttab fields or mapping name"));
    }
    let (mut auto, mut fail, mut read_only) = (true, true, false);
    for flag in option.unwrap_or("luks").split(',') {
        match flag {
            "luks" => {}
            "noauto" => auto = false,
            "nofail" => fail = false,
            "readonly" => read_only = true,
            _ => return Err(invalid(format!("unsupported crypttab option {flag:?}"))),
        }
    }
    let device = crate::fstab::unescape(device)?;
    let key = crate::fstab::unescape(key)?;
    let unit = Unit::parse(
        &format!("{name}.crypt"),
        &format!(
            "[Crypt]\nWhat={device}\nKeyFile={key}\nReadOnly={}\n",
            if read_only { "yes" } else { "no" }
        ),
        source.into(),
    )?;
    Ok((unit, auto, fail))
}

pub(crate) fn describe(unit: &Unit) -> String {
    let mut out = String::from("# Generated from /etc/crypttab\n[Unit]\n");
    for (name, deps) in [("Requires", &unit.requires), ("Wants", &unit.wants)] {
        if !deps.is_empty() {
            let _ = writeln!(out, "{name}={}", deps.join(" "));
        }
    }
    if let Some(spec) = &unit.crypt {
        let _ = writeln!(
            out,
            "\n[Crypt]\nWhat={}\nKeyFile={}\nReadOnly={}",
            spec.device,
            spec.key.display(),
            if spec.read_only { "yes" } else { "no" }
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Graph;

    fn compact_test_id(id: usize) -> u16 {
        u16::try_from(id).unwrap()
    }

    fn mount_group(fstab: &str) -> Vec<Unit> {
        let mut units = vec![
            Unit::parse(
                "local-fs.service",
                "[Service]\nType=oneshot\nExecStart=/usr/bin/mount -a\n",
                PathBuf::new(),
            )
            .unwrap(),
        ];
        crate::fstab::generate(&mut units, Path::new(crate::fstab::PATH), fstab).unwrap();
        units
    }

    #[test]
    fn connects_required_mounts_and_uses_soft_optional_mappings() {
        let mut units = mount_group("/dev/mapper/data /mnt/data ext4 defaults 0 0\n");
        generate(
            &mut units, Path::new(PATH),
            "data UUID=12345678-1234-5678-9abc-def012345678 /etc/keys/data luks,noauto\noptional /dev/vdb /etc/keys/optional luks,nofail,readonly\n",
        ).unwrap();
        let graph = Graph::compile(units).unwrap();
        let data = graph.lookup("data.crypt").unwrap();
        let group = graph.lookup(TARGET).unwrap();
        let opt = graph.lookup("optional.crypt").unwrap();
        let mount = graph
            .units
            .iter()
            .position(|unit| unit.kind == Kind::Mount)
            .unwrap();
        assert_eq!(graph.requires[mount], [compact_test_id(data)]);
        assert!(graph.requires[group].is_empty());
        assert_eq!(graph.wants[group], [compact_test_id(opt)]);
        let device_mapper = graph.lookup("rynit-device-mapper.service").unwrap();
        assert!(graph.requires[data].contains(&compact_test_id(device_mapper)));
        assert!(graph.prerequisites[data].contains(&compact_test_id(device_mapper)));
        assert!(graph.requires[opt].contains(&compact_test_id(device_mapper)));
        assert!(graph.prerequisites[opt].contains(&compact_test_id(device_mapper)));
        assert_eq!(
            graph.units[device_mapper].command,
            ["/usr/bin/modprobe", "dm_crypt"]
        );
        let spec = graph.units[data].crypt.as_ref().unwrap();
        assert_eq!(
            spec.device,
            "/dev/disk/by-uuid/12345678-1234-5678-9abc-def012345678"
        );
        assert!(graph.units[opt].crypt.as_ref().unwrap().read_only);
    }

    #[test]
    fn rejects_invalid_fields_and_cyclic_key_mounts() {
        for record in [
            "control /dev/vdb /etc/key luks",
            "data /dev/vdb /etc/key luks unexpected",
            "data /tmp/img /etc/key luks",
            "data /dev/vdb none luks",
            "data /dev/vdb /etc/key tpm2-device=auto",
            "data UUID=+2345678-1234-5678-9abc-def012345678 /etc/key luks",
            "data /dev/vdb /etc/../key luks",
        ] {
            let mut units = mount_group("");
            assert!(
                generate(&mut units, Path::new(PATH), record).is_err(),
                "{record}"
            );
            assert_eq!(units.len(), 1);
        }
        let mut units = mount_group("/dev/mapper/data /mnt/data ext4 defaults 0 0\n");
        generate(
            &mut units,
            Path::new(PATH),
            "data /dev/vdb /mnt/data/key luks",
        )
        .unwrap();
        assert!(
            Graph::compile(units)
                .unwrap_err()
                .to_string()
                .contains("cycle")
        );
    }

    #[test]
    fn uses_artix_device_readiness_when_its_unit_is_installed() {
        let source = PathBuf::new();
        let mapping = Unit::parse(
            "data.crypt",
            "[Crypt]\nWhat=/dev/vdb\nKeyFile=/etc/keys/data\n",
            source.clone(),
        )
        .unwrap();
        let coldplug = Unit::parse(
            "udev-coldplug.service",
            "[Service]\nType=oneshot\nExecStart=/usr/bin/true\n",
            source,
        )
        .unwrap();
        let graph = Graph::compile(vec![mapping, coldplug]).unwrap();
        let crypt = graph.lookup("data.crypt").unwrap();
        let coldplug = graph.lookup("udev-coldplug.service").unwrap();
        let device_mapper = graph.lookup("rynit-device-mapper.service").unwrap();
        assert!(graph.requires[crypt].contains(&compact_test_id(coldplug)));
        assert!(graph.requires[crypt].contains(&compact_test_id(device_mapper)));
        assert!(graph.prerequisites[crypt].contains(&compact_test_id(device_mapper)));
        assert_eq!(
            graph.units[device_mapper].command,
            ["/usr/bin/modprobe", "dm_crypt"]
        );
    }
}
