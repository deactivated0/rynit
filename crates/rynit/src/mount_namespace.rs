//! Private service mounts. Prepare paths in the parent and change mounts only in the child.

use crate::{config::MountNamespace, mount_config::set_mount_attributes};
use rustix::fd::{AsFd, OwnedFd};
use rustix::fs::{self, Mode, OFlags};
use rustix::io::{Errno, Result};
use rustix::mount::{
    self, FsMountFlags, FsOpenFlags, MountAttrFlags, MountPropagationFlags, MoveMountFlags,
    OpenTreeFlags,
};
use rustix::process;
use std::ffi::{CStr, CString};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path};

const DIRECTORY: OFlags = OFlags::PATH
    .union(OFlags::DIRECTORY)
    .union(OFlags::CLOEXEC)
    .union(OFlags::NOFOLLOW);

pub(crate) struct Setup {
    read_only: Vec<Vec<CString>>,
    private_tmp: bool,
    working_dir: CString,
}

impl Setup {
    pub(crate) fn new(policy: &MountNamespace, working_dir: Option<&Path>) -> io::Result<Self> {
        let mut read_only = Vec::new();
        read_only
            .try_reserve_exact(policy.read_only.len())
            .map_err(io::Error::other)?;
        for path in &policy.read_only {
            let mut parts = path.components();
            if parts.next() != Some(Component::RootDir) {
                return Err(Errno::INVAL.into());
            }
            let mut name = Vec::new();
            name.try_reserve_exact(parts.clone().count())
                .map_err(io::Error::other)?;
            for component in parts {
                let Component::Normal(value) = component else {
                    return Err(Errno::INVAL.into());
                };
                name.push(try_cstring(value.as_bytes())?);
            }
            if name.is_empty() {
                return Err(Errno::INVAL.into());
            }
            read_only.push(name);
        }
        let path = working_dir.unwrap_or(Path::new("/"));
        if !path.is_absolute() {
            return Err(Errno::INVAL.into());
        }
        Ok(Self {
            read_only,
            private_tmp: policy.private_tmp,
            working_dir: try_cstring(path.as_os_str().as_bytes())?,
        })
    }

    // Called after fork and before dropping credentials. All Rust strings
    // have already been converted to C strings and every fd is close-on-exec.
    pub(crate) fn install(&self) -> io::Result<()> {
        // SAFETY: this runs in the forked service child. Only its FS context
        // and namespace are unshared, with no pointer arguments.
        if unsafe { libc::unshare(libc::CLONE_NEWNS) } < 0 {
            return Err(io::Error::last_os_error());
        }
        mount::mount_change(
            c"/",
            MountPropagationFlags::PRIVATE | MountPropagationFlags::REC,
        )?;
        for path in &self.read_only {
            let target = open_directory(path.iter().map(CString::as_c_str))?;
            let tree = mount::open_tree(
                &target,
                c"",
                OpenTreeFlags::OPEN_TREE_CLONE
                    | OpenTreeFlags::OPEN_TREE_CLOEXEC
                    | OpenTreeFlags::AT_EMPTY_PATH
                    | OpenTreeFlags::AT_RECURSIVE,
            )?;
            set_mount_attributes(&tree, MountAttrFlags::MOUNT_ATTR_RDONLY, true)?;
            attach(&tree, &target)?;
        }
        if self.private_tmp {
            private_tmp([c"tmp"].into_iter())?;
            private_tmp([c"var", c"tmp"].into_iter())?;
        }
        Ok(())
    }

    pub(crate) fn enter_working_dir(&self) -> io::Result<()> {
        process::chdir(self.working_dir.as_c_str()).map_err(Into::into)
    }
}

fn try_cstring(bytes: &[u8]) -> io::Result<CString> {
    let capacity = bytes
        .len()
        .checked_add(1)
        .ok_or_else(|| io::Error::other("mount namespace path length overflow"))?;
    let mut storage = Vec::new();
    storage
        .try_reserve_exact(capacity)
        .map_err(io::Error::other)?;
    storage.extend_from_slice(bytes);
    storage.push(0);
    CString::from_vec_with_nul(storage).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "mount namespace path contains NUL",
        )
    })
}

fn open_directory<'a>(parts: impl Iterator<Item = &'a CStr>) -> Result<OwnedFd> {
    let mut directory = fs::open(c"/", DIRECTORY, Mode::empty())?;
    for part in parts {
        // A writable or non-root parent could let another user replace the
        // entry while the private namespace is being assembled.
        let parent = fs::fstat(&directory)?;
        if parent.st_uid != 0 || parent.st_mode & 0o022 != 0 {
            return Err(Errno::PERM);
        }
        directory = fs::openat(&directory, part, DIRECTORY, Mode::empty())?;
    }
    Ok(directory)
}

fn attach(tree: impl AsFd, target: impl AsFd) -> Result<()> {
    mount::move_mount(
        tree,
        c"",
        target,
        c"",
        MoveMountFlags::MOVE_MOUNT_F_EMPTY_PATH | MoveMountFlags::MOVE_MOUNT_T_EMPTY_PATH,
    )
}

fn private_tmp<'a>(parts: impl Iterator<Item = &'a CStr>) -> Result<()> {
    let target = open_directory(parts)?;
    let context = mount::fsopen(c"tmpfs", FsOpenFlags::FSOPEN_CLOEXEC)?;
    mount::fsconfig_set_string(&context, c"mode", c"1777")?;
    mount::fsconfig_set_string(&context, c"size", c"64m")?;
    mount::fsconfig_set_string(&context, c"nr_inodes", c"16k")?;
    mount::fsconfig_create(&context)?;
    let tree = mount::fsmount(
        &context,
        FsMountFlags::FSMOUNT_CLOEXEC,
        MountAttrFlags::MOUNT_ATTR_NOSUID | MountAttrFlags::MOUNT_ATTR_NODEV,
    )?;
    attach(&tree, &target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_prepares_paths_without_changing_their_bytes() {
        let policy = MountNamespace {
            private_tmp: true,
            read_only: vec![Path::new("/usr/share/rynit").to_path_buf()],
        };
        let setup = Setup::new(&policy, Some(Path::new("/var/lib/rynit"))).unwrap();
        assert!(setup.private_tmp);
        assert_eq!(setup.read_only.len(), 1);
        assert_eq!(
            setup.read_only[0]
                .iter()
                .map(|part| part.to_bytes())
                .collect::<Vec<_>>(),
            [b"usr".as_slice(), b"share".as_slice(), b"rynit".as_slice()]
        );
        assert_eq!(setup.working_dir.to_bytes(), b"/var/lib/rynit");
    }

    #[test]
    fn setup_rejects_nul_and_relative_paths() {
        let policy = MountNamespace {
            private_tmp: false,
            read_only: Vec::new(),
        };
        assert_eq!(
            Setup::new(&policy, Some(Path::new("relative")))
                .err()
                .unwrap()
                .kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            try_cstring(b"/tmp\0private").unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }
}
