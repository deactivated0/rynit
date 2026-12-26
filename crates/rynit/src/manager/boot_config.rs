use crate::config::valid_name;
use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::Path;

const MAX_BYTES: u64 = 64 * 1024;
pub const MAX_ENABLED: usize = 128;
const DIRECTORY: &str = "/var/lib/rynit";

#[derive(Clone, Default)]
pub(super) struct BootConfig {
    pub default_target: Option<String>,
    pub enabled: BTreeSet<String>,
    pub masked: BTreeSet<String>,
}

impl BootConfig {
    pub fn load(system: bool, uid: u32) -> io::Result<Self> {
        let path = state_directory(system)?;
        let dir = path.as_path();
        let owner = if system { 0 } else { uid };
        match validate_dir_for(dir, owner) {
            Ok(()) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(err) => return Err(err),
        }
        let file = match OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(dir.join("boot.conf"))
        {
            Ok(file) => file,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(err) => return Err(err),
        };
        let metadata = file.metadata()?;
        if !metadata.is_file()
            || metadata.uid() != owner
            || metadata.mode() & 0o022 != 0
            || metadata.len() > MAX_BYTES
        {
            return Err(io::Error::other("unsafe boot state file"));
        }
        let mut content = String::new();
        file.take(MAX_BYTES + 1).read_to_string(&mut content)?;
        if content.len() as u64 > MAX_BYTES {
            return Err(io::Error::other("boot state grew beyond limit"));
        }
        Self::parse(&content)
    }

    pub(super) fn encode(&self) -> io::Result<String> {
        if self.enabled.len() > MAX_ENABLED {
            return Err(io::Error::other("too many enabled units"));
        }
        let mut content = String::from("rynit-boot-v1\n");
        if let Some(target) = &self.default_target {
            content.push_str(&format!("default {target}\n"));
        }
        for (key, names) in [("enable", &self.enabled), ("mask", &self.masked)] {
            for name in names {
                content.push_str(&format!("{key} {name}\n"));
            }
        }
        if content.len() as u64 > MAX_BYTES {
            return Err(io::Error::other("boot state exceeds limit"));
        }
        Ok(content)
    }

    pub(super) fn parse(content: &str) -> io::Result<Self> {
        let mut result = Self::default();
        let mut lines = content.lines();
        if lines.next() != Some("rynit-boot-v1") {
            return Err(io::Error::other("unknown boot state format"));
        }
        for line in lines {
            let (key, value) = line
                .split_once(' ')
                .filter(|(_, value)| valid_name(value))
                .ok_or_else(|| io::Error::other("invalid boot state entry"))?;
            match key {
                "default" if result.default_target.is_none() && value.ends_with(".target") => {
                    result.default_target = Some(value.into())
                }
                "enable" => {
                    result.enabled.insert(value.into());
                }
                "mask" => {
                    result.masked.insert(value.into());
                }
                _ => return Err(io::Error::other("unknown or duplicate boot state entry")),
            }
        }
        if result.enabled.len() > MAX_ENABLED {
            return Err(io::Error::other("too many enabled units"));
        }
        Ok(result)
    }

    pub fn save(&self, system: bool, uid: u32) -> io::Result<()> {
        let dir = state_directory(system)?;
        let owner = if system { 0 } else { uid };
        if let Some(parent) = dir.parent() {
            fs::create_dir_all(parent)?;
        }
        match fs::DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => File::open(
                dir.parent()
                    .ok_or_else(|| io::Error::other("missing parent directory"))?,
            )?
            .sync_all()?,
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
            Err(err) => return Err(err),
        }
        validate_dir_for(&dir, owner)?;
        let content = self.encode()?;
        let staged = dir.join("boot.conf.next");
        match fs::remove_file(&staged) {
            Ok(()) => {}
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err),
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&staged)?;
        if !file.metadata()?.is_file() {
            return Err(io::Error::other(
                "boot state staging path is not a regular file",
            ));
        }
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        fs::rename(&staged, dir.join("boot.conf"))?;
        if let Err(err) = File::open(dir).and_then(|file| file.sync_all()) {
            eprintln!("rynit: boot settings directory sync: {err}");
        }
        Ok(())
    }
}

fn state_directory(system: bool) -> io::Result<std::path::PathBuf> {
    if system {
        return Ok(Path::new(DIRECTORY).to_path_buf());
    }
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".local/state")))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "XDG_STATE_HOME or HOME is required",
            )
        })?;
    Ok(base.join("rynit"))
}

fn validate_dir_for(dir: &Path, owner: u32) -> io::Result<()> {
    let metadata = fs::symlink_metadata(dir)?;
    if !metadata.is_dir() || metadata.uid() != owner || metadata.mode() & 0o022 != 0 {
        return Err(io::Error::other("unsafe boot state directory"));
    }
    Ok(())
}
