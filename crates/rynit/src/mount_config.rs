use crate::config::normalized_path;
use rustix::fd::{AsFd, AsRawFd};
use rustix::mount::MountAttrFlags as A;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MountSpec {
    pub what: String,
    pub where_: PathBuf,
    pub filesystem: String,
    pub options: String,
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[doc(hidden)]
pub fn set_mount_attributes(fd: impl AsFd, attrs: A, recursive: bool) -> io::Result<()> {
    let attr = libc::mount_attr {
        attr_set: attrs.bits().into(),
        attr_clr: 0,
        propagation: 0,
        userns_fd: 0,
    };
    let flags = libc::AT_EMPTY_PATH | if recursive { libc::AT_RECURSIVE } else { 0 };
    // SAFETY: mount_setattr reads the initialized structure and a static empty
    // C string. The descriptor is borrowed for the duration of the call.
    if unsafe {
        libc::syscall(
            libc::SYS_mount_setattr,
            fd.as_fd().as_raw_fd(),
            c"".as_ptr(),
            flags,
            &raw const attr,
            size_of::<libc::mount_attr>(),
        )
    } < 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

impl MountSpec {
    pub fn parse(what: &str, where_: &str, filesystem: &str, options: &str) -> io::Result<Self> {
        let target = Self::destination(where_)?;
        if what.is_empty() || what.len() > 4095 || what.bytes().any(|b| b.is_ascii_control()) {
            return Err(invalid("invalid mount source"));
        }
        let spec = Self {
            what: what.into(),
            where_: target,
            filesystem: filesystem.into(),
            options: options.into(),
        };
        spec.attributes()?;
        if spec.is_bind() {
            let source = normalized_path(what)?;
            if !filesystem.is_empty() && filesystem != "none" {
                return Err(invalid("Type must be absent or none for a bind mount"));
            }
            if source.starts_with(&spec.where_) || spec.where_.starts_with(&source) {
                return Err(invalid("bind source and target must not overlap"));
            }
        } else {
            if filesystem.is_empty()
                || filesystem.len() > 32
                || !filesystem
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_+-.".contains(&b))
                || matches!(filesystem, "none" | "auto" | "autofs")
            {
                return Err(invalid("Type must name a kernel filesystem"));
            }
            if what.starts_with("//") && matches!(filesystem, "cifs" | "smb3") {
                let mut count = 0usize;
                for part in what[2..].split('/') {
                    count += 1;
                    if part.is_empty()
                        || matches!(part, "." | "..")
                        || part.chars().any(char::is_control)
                    {
                        return Err(invalid("invalid CIFS network source"));
                    }
                }
                if count < 2 {
                    return Err(invalid("invalid CIFS network source"));
                }
            } else if what.starts_with('/') {
                normalized_path(what)?;
            }
            spec.source_path()?;
        }
        Ok(spec)
    }

    pub fn destination(value: &str) -> io::Result<PathBuf> {
        let path = normalized_path(value)?;
        if path == Path::new("/run")
            || ["/dev", "/proc", "/sys", "/run/rynit"]
                .iter()
                .any(|api| path.starts_with(api))
        {
            return Err(invalid(
                "mount target overlaps an init API filesystem or control directory",
            ));
        }
        Ok(path)
    }

    pub fn tokens(&self) -> impl Iterator<Item = &str> {
        self.options.split_terminator(',')
    }

    pub fn is_bind(&self) -> bool {
        self.tokens().any(|token| token == "bind")
    }

    pub fn is_network(&self) -> bool {
        matches!(self.filesystem.as_str(), "nfs" | "nfs4" | "cifs" | "smb3")
            || self.tokens().any(|token| token == "_netdev")
    }

    pub fn optional_source_path(&self) -> Option<&Path> {
        self.what.starts_with('/').then(|| Path::new(&self.what))
    }

    pub fn source_path(&self) -> io::Result<String> {
        for (prefix, dir) in [
            ("UUID=", "by-uuid"),
            ("LABEL=", "by-label"),
            ("PARTUUID=", "by-partuuid"),
            ("PARTLABEL=", "by-partlabel"),
        ] {
            if let Some(name) = self.what.strip_prefix(prefix) {
                if name.is_empty() || matches!(name, "." | "..") || name.contains('/') {
                    return Err(invalid("invalid device identifier"));
                }
                // udev exposes identifier characters with unsafe filename
                // bytes encoded as literal hex escapes.
                let mut encoded = String::new();
                for b in name.bytes() {
                    if b.is_ascii_alphanumeric() || b"+-._:@".contains(&b) {
                        encoded.push(b.into());
                    } else {
                        use std::fmt::Write as _;
                        let _ = write!(encoded, "\\x{b:02x}");
                    }
                }
                return Ok(format!("/dev/disk/{dir}/{encoded}"));
            }
        }
        Ok(self.what.clone())
    }

    pub fn attributes(&self) -> io::Result<A> {
        let mut attrs = A::empty();
        if self.options.len() > 4096
            || self.options.ends_with(',')
            || self.options.bytes().any(|b| b.is_ascii_control())
        {
            return Err(invalid("invalid mount option list"));
        }
        let bind = self.is_bind();
        for (index, option) in self.tokens().enumerate() {
            if index >= 64 {
                return Err(invalid("too many mount options"));
            }
            let (set, clear) = match option {
                "ro" => (A::MOUNT_ATTR_RDONLY, A::empty()),
                "rw" if !bind => (A::empty(), A::MOUNT_ATTR_RDONLY),
                "nosuid" => (A::MOUNT_ATTR_NOSUID, A::empty()),
                "suid" if !bind => (A::empty(), A::MOUNT_ATTR_NOSUID),
                "nodev" => (A::MOUNT_ATTR_NODEV, A::empty()),
                "dev" if !bind => (A::empty(), A::MOUNT_ATTR_NODEV),
                "noexec" => (A::MOUNT_ATTR_NOEXEC, A::empty()),
                "exec" if !bind => (A::empty(), A::MOUNT_ATTR_NOEXEC),
                "nosymfollow" => (A::MOUNT_ATTR_NOSYMFOLLOW, A::empty()),
                "symfollow" if !bind => (A::empty(), A::MOUNT_ATTR_NOSYMFOLLOW),
                "noatime" if !bind => (A::MOUNT_ATTR_NOATIME, A::MOUNT_ATTR__ATIME),
                "strictatime" if !bind => (A::MOUNT_ATTR_STRICTATIME, A::MOUNT_ATTR__ATIME),
                "relatime" if !bind => (A::empty(), A::MOUNT_ATTR__ATIME),
                "nodiratime" if !bind => (A::MOUNT_ATTR_NODIRATIME, A::empty()),
                "diratime" if !bind => (A::empty(), A::MOUNT_ATTR_NODIRATIME),
                "bind" | "defaults" => continue,
                _ if !bind => {
                    Self::filesystem_option(option)?;
                    continue;
                }
                _ => return Err(invalid("bind mounts accept only restrictive mount flags")),
            };
            attrs.remove(clear);
            attrs.insert(set);
        }
        Ok(attrs)
    }

    pub fn filesystem_option(option: &str) -> io::Result<(&str, Option<&str>)> {
        let (key, value) = option
            .split_once('=')
            .map_or((option, None), |(k, v)| (k, Some(v)));
        if key.is_empty()
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
            || key.starts_with("x-")
            || matches!(
                key,
                "source"
                    | "rbind"
                    | "remount"
                    | "move"
                    | "auto"
                    | "noauto"
                    | "nofail"
                    | "user"
                    | "users"
                    | "_netdev"
                    | "loop"
                    | "shared"
                    | "private"
                    | "slave"
                    | "unbindable"
                    | "rshared"
                    | "rprivate"
                    | "rslave"
                    | "runbindable"
            )
        {
            return Err(invalid(
                "mount option is invalid or handled through unit dependencies",
            ));
        }
        Ok((key, value))
    }

    pub fn is_mount_attribute(option: &str) -> bool {
        matches!(
            option,
            "ro" | "rw"
                | "nosuid"
                | "suid"
                | "nodev"
                | "dev"
                | "noexec"
                | "exec"
                | "nosymfollow"
                | "symfollow"
                | "noatime"
                | "strictatime"
                | "relatime"
                | "nodiratime"
                | "diratime"
                | "defaults"
        )
    }
}
