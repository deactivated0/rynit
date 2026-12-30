use crate::config::{Kind, Unit};
use std::fmt::Write;
use std::io;
use std::path::Path;

pub const PATH: &str = "/etc/fstab";
const GROUP: &str = "local-fs.service";
const MAX_ENTRIES: usize = 128;

#[derive(Default)]
struct Conversion {
    generated: Vec<Unit>,
    hard: Vec<String>,
    soft: Vec<String>,
    remote_hard: Vec<String>,
    remote_soft: Vec<String>,
    fsck_passes: Vec<(u32, String, bool)>,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

pub(crate) fn generate(units: &mut Vec<Unit>, source: &Path, contents: &str) -> io::Result<()> {
    let group = units
        .iter()
        .position(|unit| {
            unit.name == GROUP
                && unit.kind == Kind::Oneshot
                && unit.command == ["/usr/bin/mount", "-a"]
        })
        .ok_or_else(|| invalid("native fstab needs the standard local-fs.service mount command"))?;
    let mut converted = Conversion::default();
    let mut records = 0;
    for (index, line) in contents.lines().enumerate() {
        let line = line.split_once('#').map_or(line, |(value, _)| value).trim();
        if line.is_empty() {
            continue;
        }
        records += 1;
        if records > MAX_ENTRIES {
            return Err(invalid(format!(
                "{}: too many fstab records",
                source.display()
            )));
        }
        convert(line, source, &mut converted)
            .map_err(|err| invalid(format!("{}:{}: {err}", source.display(), index + 1)))?;
    }
    let Conversion {
        mut generated,
        hard,
        soft,
        remote_hard,
        remote_soft,
        fsck_passes,
    } = converted;
    for (pass, name, _) in &fsck_passes {
        if *pass != 2 {
            continue;
        }
        let Some(unit) = generated.iter_mut().find(|unit| unit.name == *name) else {
            continue;
        };
        unit.after.extend(
            fsck_passes
                .iter()
                .filter(|(prior_pass, _, prior_boot_scheduled)| {
                    *prior_pass == 1 && *prior_boot_scheduled
                })
                .map(|(_, prior_name, _)| prior_name.clone()),
        );
    }
    let needs_network = generated.iter().any(|unit| {
        unit.requires
            .iter()
            .any(|name| name == "network-online.target")
    });
    if needs_network {
        match units
            .iter()
            .find(|unit| unit.name == "network-online.target")
        {
            Some(unit) if unit.kind == Kind::Target => (),
            Some(_) => return Err(invalid("network-online.target must be a target unit")),
            None => return Err(invalid("network fstab entries need network-online.target")),
        }
    }
    if !remote_hard.is_empty() || !remote_soft.is_empty() {
        if units
            .iter()
            .any(|unit| unit.name == "remote-fs.target" && unit.kind != Kind::Target)
        {
            return Err(invalid("remote-fs.target must be a target unit"));
        }
        if !units
            .iter()
            .any(|unit| unit.name == "default.target" && unit.kind == Kind::Target)
        {
            return Err(invalid("network fstab entries need default.target"));
        }
    }
    let uses_device_alias = generated.iter().any(|unit| {
        unit.swap
            .as_ref()
            .is_some_and(|swap| is_device_alias(&swap.path))
            || unit
                .mount
                .as_ref()
                .is_some_and(|mount| is_device_alias(Path::new(&mount.what)))
    });
    let has_device_target = units
        .iter()
        .any(|unit| unit.name == "devices.target" && unit.kind == Kind::Target);
    let unit = &mut units[group];
    unit.kind = Kind::Target;
    unit.command.clear();
    unit.requires.extend(hard);
    unit.wants.extend(soft);
    if uses_device_alias && has_device_target {
        unit.requires.push("devices.target".into());
        unit.after.push("devices.target".into());
    }
    unit.source = source.into();
    if !remote_hard.is_empty() || !remote_soft.is_empty() {
        let remote = match units
            .iter()
            .position(|unit| unit.name == "remote-fs.target")
        {
            Some(id) if units[id].kind == Kind::Target => id,
            Some(_) => return Err(invalid("remote-fs.target must be a target unit")),
            None => {
                units.push(Unit::parse(
                    "remote-fs.target",
                    "[Unit]\nDescription=Network filesystems\n",
                    source.into(),
                )?);
                units.len() - 1
            }
        };
        units[remote].source = source.into();
        units[remote].requires.extend(remote_hard);
        units[remote].wants.extend(remote_soft);
        let default = units
            .iter_mut()
            .find(|unit| unit.name == "default.target" && unit.kind == Kind::Target)
            .ok_or_else(|| invalid("network fstab entries need default.target"))?;
        default.requires.push("remote-fs.target".into());
        default.after.push("remote-fs.target".into());
    }
    units.extend(generated);
    Ok(())
}

fn convert(line: &str, source: &Path, converted: &mut Conversion) -> io::Result<()> {
    let mut fields = line.split_ascii_whitespace();
    let (Some(what), Some(where_), Some(filesystem), Some(options)) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return Err(invalid(
            "expected source, mount point, filesystem and options",
        ));
    };
    let dump = fields.next();
    let pass = fields.next();
    if fields.next().is_some()
        || dump.is_some_and(|value| value.parse::<u32>().is_err())
        || pass.is_some_and(|value| value.parse::<u32>().is_err())
    {
        return Err(invalid("invalid fstab dump or fsck fields"));
    }
    let passno = pass
        .map_or(Ok(0), |value| value.parse::<u32>())
        .map_err(|_| invalid("invalid fstab fsck pass number"))?;
    if passno > 2 {
        return Err(invalid("fstab fsck pass number must be 0, 1 or 2"));
    }
    if filesystem == "swap" {
        if passno != 0 {
            return Err(invalid("swap entries cannot request filesystem checks"));
        }
        let (mut noauto, mut nofail, mut priority) = (false, false, None);
        for option in options.split(',') {
            match option {
                "defaults" => (),
                "auto" => noauto = false,
                "noauto" => noauto = true,
                "nofail" => nofail = true,
                option if option.starts_with("pri=") && priority.is_none() => {
                    priority = Some(crate::config::swap_priority_value(&option[4..])?);
                }
                _ => return Err(invalid(format!("unsupported swap option {option:?}"))),
            }
        }
        let path = device_source(what)?;
        let name = format!("{}.swap", unit_stem(&path));
        let mut body = format!("[Swap]\nWhat={path}\n");
        if let Some(priority) = priority {
            let _ = writeln!(body, "Priority={priority}");
        }
        converted
            .generated
            .push(Unit::parse(&name, &body, source.into())?);
        if !noauto {
            (if nofail {
                &mut converted.soft
            } else {
                &mut converted.hard
            })
            .push(name);
        }
        return Ok(());
    }
    let where_ = unescape(where_)?;
    if where_ == "/" {
        return Ok(());
    }
    if matches!(
        (where_.as_str(), filesystem),
        ("/proc", "proc")
            | ("/sys", "sysfs")
            | ("/dev", "devtmpfs")
            | ("/run" | "/dev/shm", "tmpfs")
            | ("/dev/pts", "devpts")
            | ("/sys/fs/cgroup", "cgroup2")
    ) {
        if passno != 0 {
            return Err(invalid("API filesystems cannot request filesystem checks"));
        }
        return Ok(());
    }
    if !matches!(
        filesystem,
        "none"
            | "ext2"
            | "ext3"
            | "ext4"
            | "btrfs"
            | "xfs"
            | "vfat"
            | "exfat"
            | "ntfs3"
            | "f2fs"
            | "tmpfs"
            | "ramfs"
            | "iso9660"
            | "udf"
            | "squashfs"
            | "erofs"
            | "nfs"
            | "nfs4"
            | "cifs"
            | "smb3"
    ) {
        return Err(invalid(format!(
            "filesystem {filesystem} requires the legacy mount path"
        )));
    }
    let mut noauto = false;
    let mut nofail = false;
    let mut auto = false;
    let mut idle = None;
    let mut netdev = false;
    let mut mount_options = Vec::new();
    for option in options.split(',') {
        match option {
            "" => return Err(invalid("empty fstab mount option")),
            "auto" => noauto = false,
            "noauto" => noauto = true,
            "nofail" => nofail = true,
            "_netdev" => netdev = true,
            "x-rynit.automount" | "x-systemd.automount" => auto = true,
            option
                if option.starts_with("x-rynit.idle-timeout=")
                    || option.starts_with("x-systemd.idle-timeout=") =>
            {
                let value = option.split_once('=').map_or("", |(_, value)| value);
                if idle.replace(value).is_some() || value.is_empty() {
                    return Err(invalid("expected one automount idle timeout"));
                }
            }
            option => mount_options.push(unescape(option)?),
        }
    }
    if idle.is_some() && !auto {
        return Err(invalid("idle timeout requires x-rynit.automount"));
    }
    let what = device_source(what)?;
    let stem = unit_stem(&where_);
    let mount = format!("{stem}.mount");
    let options = mount_options.join(",");
    let remote = netdev || matches!(filesystem, "nfs" | "nfs4" | "cifs" | "smb3");
    let fsck = if passno == 0 {
        None
    } else {
        if !matches!(
            filesystem,
            "ext2" | "ext3" | "ext4" | "vfat" | "exfat" | "f2fs"
        ) {
            return Err(invalid(format!(
                "filesystem {filesystem} has no supported automatic checker"
            )));
        }
        let device = fsck_device(&what)?;
        let name = format!("{stem}-fsck.service");
        let body = format!(
            "[Unit]\nDescription=Check filesystem for {}\n\n[Service]\nType=oneshot\nExecStart=/usr/lib/rynit/rynit-fsck {} {}\n",
            unit_argument(&where_),
            unit_argument(filesystem),
            unit_argument(&device),
        );
        converted
            .generated
            .push(Unit::parse(&name, &body, source.into())?);
        converted
            .fsck_passes
            .push((passno, name.clone(), !noauto && !auto));
        Some(name)
    };
    let body =
        format!("[Mount]\nWhat={what}\nWhere={where_}\nType={filesystem}\nOptions={options}\n");
    let mut mount_unit = Unit::parse(&mount, &body, source.into())?;
    if remote {
        mount_unit.requires.push("network-online.target".into());
        mount_unit.after.push("network-online.target".into());
    }
    if let Some(fsck) = fsck {
        mount_unit.requires.push(fsck.clone());
        mount_unit.after.push(fsck);
    }
    converted.generated.push(mount_unit);
    let entry = if auto {
        let name = format!("{stem}.automount");
        let body = format!(
            "[Automount]\nWhere={where_}\nTimeoutIdleSec={}\n",
            idle.unwrap_or("0")
        );
        converted
            .generated
            .push(Unit::parse(&name, &body, source.into())?);
        name
    } else {
        mount
    };
    if auto || !noauto {
        match (remote, nofail) {
            (false, false) => converted.hard.push(entry),
            (false, true) => converted.soft.push(entry),
            (true, false) => converted.remote_hard.push(entry),
            (true, true) => converted.remote_soft.push(entry),
        }
    }
    Ok(())
}

fn device_source(source: &str) -> io::Result<String> {
    if let Some(uuid) = source.strip_prefix("UUID=") {
        let uuid = unescape(uuid)?;
        if !(4..=64).contains(&uuid.len())
            || !uuid
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
            || !uuid.as_bytes()[0].is_ascii_hexdigit()
            || !uuid.as_bytes()[uuid.len() - 1].is_ascii_hexdigit()
        {
            return Err(invalid("invalid device UUID"));
        }
        return Ok(format!("/dev/disk/by-uuid/{uuid}"));
    }
    if let Some(label) = source.strip_prefix("LABEL=") {
        let label = unescape(label)?;
        if label.is_empty() {
            return Err(invalid("device label cannot be empty"));
        }
        let dot_component = matches!(label.as_str(), "." | "..");
        let mut encoded = String::with_capacity(label.len());
        for character in label.chars() {
            if !character.is_ascii()
                || (!dot_component
                    && (character.is_ascii_alphanumeric()
                        || b"#+-.:=@_".contains(&(character as u8))))
            {
                encoded.push(character);
            } else {
                let _ = write!(encoded, "\\x{:02x}", character as u8);
            }
        }
        return Ok(format!("/dev/disk/by-label/{encoded}"));
    }
    unescape(source)
}

fn is_device_alias(path: &Path) -> bool {
    path.starts_with("/dev/disk/by-uuid") || path.starts_with("/dev/disk/by-label")
}

fn fsck_device(source: &str) -> io::Result<String> {
    let path = Path::new(source);
    if !path.is_absolute()
        || !path.starts_with("/dev")
        || path.components().any(|component| {
            matches!(
                component,
                std::path::Component::ParentDir | std::path::Component::CurDir
            )
        })
    {
        return Err(invalid("filesystem checks require a safe /dev device path"));
    }
    Ok(source.into())
}

fn unit_argument(value: &str) -> String {
    let mut quoted = String::with_capacity(value.len() + 2);
    quoted.push('"');
    for character in value.chars() {
        if matches!(character, '\\' | '"') {
            quoted.push('\\');
        }
        quoted.push(character);
    }
    quoted.push('"');
    quoted
}

fn unit_stem(path: &str) -> String {
    let hash = path.bytes().fold(0xcbf29ce484222325u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    });
    let label: String = path
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .bytes()
        .take(32)
        .map(|byte| {
            if byte.is_ascii_alphanumeric() {
                char::from(byte)
            } else {
                '-'
            }
        })
        .collect();
    format!("fstab-{label}-{hash:016x}")
}

pub(crate) fn unescape(field: &str) -> io::Result<String> {
    let mut value = String::new();
    let mut parts = field.split('\\');
    value.push_str(parts.next().unwrap_or_default());
    for part in parts {
        let (escaped, rest) = part
            .split_at_checked(3)
            .ok_or_else(|| invalid("invalid fstab escape"))?;
        value.push(match escaped {
            "040" => ' ',
            "043" => '#',
            "134" => '\\',
            _ => return Err(invalid("unsupported fstab escape")),
        });
        value.push_str(rest);
    }
    if value.trim() != value || value.chars().any(char::is_control) {
        return Err(invalid(
            "fstab field cannot be represented safely in a native unit",
        ));
    }
    Ok(value)
}

pub(crate) fn describe(unit: &Unit) -> String {
    let mut out = String::from("# Generated from /etc/fstab\n[Unit]\n");
    for (name, edges) in [
        ("Requires", &unit.requires),
        ("Wants", &unit.wants),
        ("After", &unit.after),
    ] {
        if !edges.is_empty() {
            let _ = writeln!(out, "{name}={}", edges.join(" "));
        }
    }
    if let Some(spec) = &unit.swap {
        let _ = writeln!(out, "\n[Swap]\nWhat={}", spec.path.display());
        if let Some(priority) = spec.priority {
            let _ = writeln!(out, "Priority={priority}");
        }
    } else if let Some(spec) = &unit.mount {
        let _ = writeln!(
            out,
            "\n[Mount]\nWhat={}\nWhere={}\nType={}\nOptions={}",
            spec.what,
            spec.where_.display(),
            spec.filesystem,
            spec.options
        );
    } else if let Some(spec) = unit.automount_spec() {
        let _ = writeln!(
            out,
            "\n[Automount]\nWhere={}\nTimeoutIdleSec={}",
            spec.path.display(),
            spec.idle_secs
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

    fn base() -> Vec<Unit> {
        vec![
            Unit::parse(
                GROUP,
                "[Service]\nType=oneshot\nExecStart=/usr/bin/mount -a\n",
                PATH.into(),
            )
            .unwrap(),
        ]
    }

    #[test]
    fn generates_hard_soft_manual_and_lazy_mounts() {
        let mut units = base();
        generate(&mut units, Path::new(PATH),
            "/dev/a / ext4 defaults 0 1\n/dev/s none swap defaults 0 0\n\
             /dev/b /srv ext4 rw 0 2\ntmpfs /srv/nested tmpfs nosuid,nofail 0 0\n\
             tmpfs /manual tmpfs noauto\ntmpfs /cold\\040store tmpfs noauto,x-systemd.automount,x-rynit.idle-timeout=10s\n").unwrap();
        let graph = Graph::compile(units).unwrap();
        let group = graph.lookup(GROUP).unwrap();
        let id = |path: &str, kind: &str| {
            graph
                .lookup(&format!("{}.{kind}", unit_stem(path)))
                .unwrap()
        };
        let srv = id("/srv", "mount");
        let nested = id("/srv/nested", "mount");
        let auto = id("/cold store", "automount");
        assert_eq!(graph.units[group].kind, Kind::Target);
        assert!(graph.requires[group].contains(&compact_test_id(srv)));
        assert!(graph.requires[group].contains(&compact_test_id(auto)));
        assert_eq!(graph.wants[group], [compact_test_id(nested)]);
        assert_eq!(graph.requires[nested], [compact_test_id(srv)]);
        assert_eq!(graph.trigger_target(auto), Some(id("/cold store", "mount")));
        assert!(graph.requires[group].contains(&compact_test_id(id("/dev/s", "swap"))));
        assert_eq!(graph.units.len(), 8);
    }

    #[test]
    fn filesystem_checks_are_hard_ordered_before_mounts_and_device_coldplug() {
        let mut units = base();
        units.push(
            Unit::parse(
                "devices.target",
                "[Unit]\nDescription=Device discovery\n",
                PATH.into(),
            )
            .unwrap(),
        );
        generate(
            &mut units,
            Path::new(PATH),
            "UUID=01234567-89ab-cdef-0123-456789abcdef /srv/data ext4 defaults 0 2\n",
        )
        .unwrap();
        let graph = Graph::compile(units).unwrap();
        let mount = graph
            .lookup(&format!("{}.mount", unit_stem("/srv/data")))
            .unwrap();
        let fsck = graph
            .lookup(&format!("{}-fsck.service", unit_stem("/srv/data")))
            .unwrap();
        let local_fs = graph.lookup(GROUP).unwrap();
        let devices = graph.lookup("devices.target").unwrap();
        assert!(graph.requires[mount].contains(&compact_test_id(fsck)));
        assert!(graph.prerequisites[mount].contains(&compact_test_id(fsck)));
        assert!(graph.requires[local_fs].contains(&compact_test_id(devices)));
        assert!(graph.requires[local_fs].contains(&compact_test_id(mount)));
        assert_eq!(
            graph.units[fsck].command,
            [
                "/usr/lib/rynit/rynit-fsck",
                "ext4",
                "/dev/disk/by-uuid/01234567-89ab-cdef-0123-456789abcdef"
            ]
        );
        assert_eq!(graph.units[fsck].kind, Kind::Oneshot);
    }

    #[test]
    fn pass_one_checks_finish_before_pass_two_without_eager_lazy_checks() {
        let mut units = base();
        generate(
            &mut units,
            Path::new(PATH),
            "/dev/vdb /srv/first ext4 defaults 0 1\n\
             /dev/vdc /srv/second ext4 defaults 0 2\n\
             /dev/vdd /srv/manual ext4 noauto 0 1\n\
             /dev/vde /srv/lazy ext4 x-rynit.automount 0 1\n",
        )
        .unwrap();

        let graph = Graph::compile(units).unwrap();
        let pass_one = graph
            .lookup(&format!("{}-fsck.service", unit_stem("/srv/first")))
            .unwrap();
        let pass_two = graph
            .lookup(&format!("{}-fsck.service", unit_stem("/srv/second")))
            .unwrap();
        let manual = graph
            .lookup(&format!("{}-fsck.service", unit_stem("/srv/manual")))
            .unwrap();
        let lazy = graph
            .lookup(&format!("{}-fsck.service", unit_stem("/srv/lazy")))
            .unwrap();

        assert!(graph.prerequisites[pass_two].contains(&compact_test_id(pass_one)));
        assert!(!graph.prerequisites[pass_two].contains(&compact_test_id(manual)));
        assert!(!graph.prerequisites[pass_two].contains(&compact_test_id(lazy)));
    }

    #[test]
    fn pass_zero_skips_checks_and_non_device_checks_are_rejected() {
        let mut units = base();
        generate(
            &mut units,
            Path::new(PATH),
            "/dev/vdb /srv/data ext4 defaults 0 0\n",
        )
        .unwrap();
        assert!(!units.iter().any(|unit| unit.name.contains("-fsck.service")));

        for contents in [
            "tmpfs /srv/data ext4 defaults 0 2",
            "/run/image /srv/data ext4 defaults 0 2",
            "/dev/vdb /srv/data btrfs defaults 0 2",
            "/dev/vdb /srv/data ext4 defaults 0 3",
            "tmpfs /run tmpfs defaults 0 2",
        ] {
            let mut units = base();
            assert!(
                generate(&mut units, Path::new(PATH), contents).is_err(),
                "accepted {contents}"
            );
            assert_eq!(units, base());
        }
    }

    #[test]
    fn resolves_swap_uuid_and_encodes_labels_as_device_aliases() {
        let mut units = base();
        generate(
            &mut units,
            Path::new(PATH),
            "UUID=01234567-89ab-cdef-0123-456789abcdef none swap noauto\n\
             LABEL=swap\\040partition none swap noauto\n\
             LABEL=.. none swap noauto\n",
        )
        .unwrap();
        let uuid = units
            .iter()
            .find(|unit| {
                unit.name.ends_with(".swap")
                    && unit.swap.as_ref().is_some_and(|swap| {
                        swap.path.to_string_lossy()
                            == "/dev/disk/by-uuid/01234567-89ab-cdef-0123-456789abcdef"
                    })
            })
            .unwrap();
        assert_eq!(
            uuid.swap.as_ref().unwrap().path,
            Path::new("/dev/disk/by-uuid/01234567-89ab-cdef-0123-456789abcdef")
        );
        assert!(
            units.iter().any(|unit| unit
                .swap
                .as_ref()
                .is_some_and(
                    |swap| swap.path.to_string_lossy() == "/dev/disk/by-label/swap\\x20partition"
                ))
        );
        assert!(units.iter().any(|unit| {
            unit.swap
                .as_ref()
                .is_some_and(|swap| swap.path.to_string_lossy() == "/dev/disk/by-label/\\x2e\\x2e")
        }));
    }

    #[test]
    fn device_alias_swaps_wait_for_coldplug_when_artix_target_is_available() {
        let mut units = base();
        units.push(
            Unit::parse(
                "devices.target",
                "[Unit]\nDescription=Devices\n",
                PATH.into(),
            )
            .unwrap(),
        );
        generate(
            &mut units,
            Path::new(PATH),
            "UUID=01234567-89ab-cdef-0123-456789abcdef none swap noauto\n",
        )
        .unwrap();
        let graph = Graph::compile(units).unwrap();
        let local_fs = graph.lookup(GROUP).unwrap();
        let devices = graph.lookup("devices.target").unwrap();
        assert!(graph.requires[local_fs].contains(&compact_test_id(devices)));
        assert!(graph.prerequisites[local_fs].contains(&compact_test_id(devices)));
        assert!(
            graph.units[local_fs]
                .after
                .contains(&"devices.target".into())
        );
    }

    #[test]
    fn rejects_malformed_or_unhandled_records_without_mutating_units() {
        for contents in [
            "/dev/a /srv ext4 defaults 0 invalid",
            "/dev/a /srv ext4 defaults 0 0 unexpected",
            "/dev/a /srv ext4 defaults,noauto,",
            "//server/../share /srv/smb cifs credentials=/etc/smb 0 0",
            "tmpfs /srv tmpfs x-rynit.idle-timeout=10s",
            "tmpfs /srv\\012inject tmpfs defaults",
            "/dev/s none swap pri=32768",
            "/dev/s none swap discard",
            "UUID=../../etc/passwd none swap defaults",
            "UUID=xyz! none swap defaults",
            "LABEL= none swap defaults",
        ] {
            let mut units = base();
            assert!(
                generate(&mut units, Path::new(PATH), contents).is_err(),
                "{contents}"
            );
            assert_eq!(units, base());
        }
        let mut units = base();
        generate(
            &mut units,
            Path::new(PATH),
            "tmpfs /srv tmpfs defaults\ntmpfs /srv tmpfs noauto",
        )
        .unwrap();
        assert!(Graph::compile(units).is_err());
    }

    #[test]
    fn remote_fstab_mounts_are_separated_and_wait_for_network_readiness() {
        let mut units = base();
        units.push(
            Unit::parse(
                "default.target",
                "[Unit]\nDescription=Default\n",
                Path::new("/etc/rynit/system/default.target").into(),
            )
            .unwrap(),
        );
        units.push(
            Unit::parse(
                "network-online.target",
                "[Unit]\nDescription=Network online\n",
                Path::new("/etc/rynit/system/network-online.target").into(),
            )
            .unwrap(),
        );
        generate(
            &mut units,
            Path::new(PATH),
            "server:/export /srv/nfs nfs4 rw,nofail 0 0\n//server/share /srv/smb cifs credentials=/etc/secret,_netdev 0 0\n/dev/disk /srv/netdev ext4 rw,_netdev 0 0\n",
        )
        .unwrap();
        let graph = Graph::compile(units).unwrap();
        let local = graph.lookup(GROUP).unwrap();
        let remote = graph.lookup("remote-fs.target").unwrap();
        let default = graph.lookup("default.target").unwrap();
        let online = graph.lookup("network-online.target").unwrap();
        assert!(graph.requires[default].contains(&compact_test_id(remote)));
        assert_eq!(graph.units[remote].wants.len(), 1);
        assert_eq!(graph.units[remote].requires.len(), 2);
        assert!(!graph.requires[remote].contains(&compact_test_id(local)));
        for path in ["/srv/nfs", "/srv/smb", "/srv/netdev"] {
            let id = graph
                .units
                .iter()
                .position(|unit| {
                    unit.mount
                        .as_ref()
                        .is_some_and(|mount| mount.where_ == Path::new(path))
                })
                .unwrap();
            assert!(
                graph.requires[id].contains(&compact_test_id(online)),
                "{path}"
            );
            assert!(
                graph.prerequisites[id].contains(&compact_test_id(online)),
                "{path}"
            );
        }
        let smb = graph
            .units
            .iter()
            .find(|unit| {
                unit.mount
                    .as_ref()
                    .is_some_and(|mount| mount.where_ == Path::new("/srv/smb"))
            })
            .unwrap();
        assert_eq!(
            smb.mount.as_ref().unwrap().options,
            "credentials=/etc/secret"
        );
    }

    #[test]
    fn network_fstab_requires_network_target_and_is_transactional() {
        let mut units = base();
        let before = units.clone();
        assert!(
            generate(
                &mut units,
                Path::new(PATH),
                "server:/export /srv/nfs nfs rw 0 0\n"
            )
            .is_err()
        );
        assert_eq!(units, before);

        let mut units = base();
        units.push(
            Unit::parse(
                "default.target",
                "[Unit]\nDescription=Default\n",
                Path::new("/etc/rynit/system/default.target").into(),
            )
            .unwrap(),
        );
        let before = units.clone();
        assert!(
            generate(
                &mut units,
                Path::new(PATH),
                "server:/export /srv/nfs nfs rw 0 0\n",
            )
            .is_err()
        );
        assert_eq!(units, before);
    }
}
