//! Safe lookup of mount identities for already-mounted unit targets.
//!
//! Mount paths are walked one component at a time without following symlinks,
//! matching the destination checks used by the packaged mount worker. The
//! returned identity is the kernel's unique mount ID (Linux 6.8+).

use rustix::fd::AsFd;
use rustix::fs::{self, AtFlags, Mode, OFlags, StatxFlags};
use std::io;
use std::path::{Component, Path};

const OPEN_DIR: OFlags = OFlags::PATH
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

pub fn mount_id_at_path(path: &Path) -> io::Result<u64> {
    let fd = open_directory(path)?;
    mount_id(fd)
}

pub fn mount_id(fd: impl AsFd) -> io::Result<u64> {
    let unique = StatxFlags::from_bits_retain(libc::STATX_MNT_ID_UNIQUE);
    let info = fs::statx(fd, c"", AtFlags::EMPTY_PATH | AtFlags::NO_AUTOMOUNT, unique)?;
    if info.stx_mask & unique.bits() == 0 || info.stx_mnt_id == 0 {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "unique mount identity requires Linux 6.8 or later",
        ));
    }
    Ok(info.stx_mnt_id)
}

fn open_directory(path: &Path) -> io::Result<rustix::fd::OwnedFd> {
    let mut components = path.components();
    if components.next() != Some(Component::RootDir) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "mount target is not an absolute path",
        ));
    }
    let mut current = fs::open("/", OPEN_DIR, Mode::empty())?;
    for component in components {
        let Component::Normal(name) = component else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "mount target is not a normalized path",
            ));
        };
        let parent = fs::fstat(&current)?;
        if parent.st_uid != 0 || parent.st_mode & 0o022 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "mount target has an untrusted parent",
            ));
        }
        current = fs::openat(&current, name, OPEN_DIR, Mode::empty())?;
    }
    Ok(current)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mount_identity_walk_requires_an_absolute_normalized_directory() {
        assert!(open_directory(Path::new("relative/path")).is_err());
        assert!(open_directory(Path::new("/tmp/../var")).is_err());
        assert!(open_directory(Path::new("/")).is_ok());
    }
}
