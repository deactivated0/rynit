use rustix::fd::{AsFd, AsRawFd, OwnedFd};
use rustix::fs::{self, Mode, OFlags};
use rustix::io::Errno;
use rustix::mount::{
    self, FsMountFlags, FsOpenFlags, MountAttrFlags, MoveMountFlags, OpenTreeFlags, UnmountFlags,
};
use rustix::process::{self, Pid};
use rynit::autofs;
use rynit::mount_config::{MountSpec, set_mount_attributes};
use std::ffi::CString;
#[cfg(feature = "vm-reexec-test")]
use std::io::Read;
use std::io::{self, Write};
use std::path::{Component, Path};
use std::process::{Command, ExitCode, Stdio};
#[cfg(feature = "vm-reexec-test")]
use std::{
    fs::OpenOptions,
    os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
};

#[path = "worker/crypt.rs"]
mod crypt;

const OPEN_DIR: OFlags = OFlags::PATH
    .union(OFlags::DIRECTORY)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

fn open_directory(path: &Path, create: bool) -> io::Result<(OwnedFd, OwnedFd)> {
    let mut components = path.components().skip(1).peekable();
    let mut current = fs::open("/", OPEN_DIR, Mode::empty())?;
    while let Some(Component::Normal(part)) = components.next() {
        let parent = fs::fstat(&current)?;
        if parent.st_uid != 0 || parent.st_mode & 0o022 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "mount path has an untrusted parent",
            ));
        }
        let next = match fs::openat(&current, part, OPEN_DIR, Mode::empty()) {
            Err(Errno::NOENT) if create => {
                match fs::mkdirat(&current, part, Mode::from_raw_mode(0o755)) {
                    Ok(()) | Err(Errno::EXIST) => {}
                    Err(err) => return Err(err.into()),
                }
                fs::openat(&current, part, OPEN_DIR, Mode::empty())?
            }
            result => result?,
        };
        if components.peek().is_none() {
            return Ok((current, next));
        }
        current = next;
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        "expected a normalized mount path",
    ))
}

fn mount_id(fd: impl AsFd) -> io::Result<u64> {
    rynit::mount_identity::mount_id(fd)
}

#[cfg(feature = "vm-reexec-test")]
fn wait_for_vm_worker_gate(action: &str) -> io::Result<()> {
    use std::fs;

    const GATE_DIR: &str = "/run/rynit-vm-mount-worker-gate";
    let lab_machine = fs::read_to_string("/sys/class/dmi/id/product_name")
        .is_ok_and(|name| name.trim() == "RynitLab");
    let opted_in = fs::read_to_string("/proc/cmdline").is_ok_and(|cmdline| {
        cmdline
            .split_ascii_whitespace()
            .any(|arg| arg == "rynit.vm-reexec-worker-gate=1")
    });
    if !lab_machine || !opted_in {
        return Ok(());
    }

    let directory = Path::new(GATE_DIR);
    let metadata = match fs::symlink_metadata(directory) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if !metadata.is_dir() || metadata.uid() != 0 || metadata.mode() & 0o022 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "VM mount-worker gate directory is not root-controlled",
        ));
    }

    let fifo = directory.join(format!("{action}.fifo"));
    let metadata = match fs::symlink_metadata(&fifo) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if !metadata.file_type().is_fifo() || metadata.uid() != 0 || metadata.mode() & 0o077 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "VM mount-worker gate is not a private root-owned FIFO",
        ));
    }

    let entered = directory.join(format!("{action}.entered"));
    let mut marker = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(entered)?;
    marker.write_all(action.as_bytes())?;
    drop(marker);

    let mut release = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(fifo)?;
    let mut byte = [0; 1];
    release.read_exact(&mut byte)?;
    if byte[0] != b'R' {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "VM mount-worker gate received an invalid release byte",
        ));
    }
    Ok(())
}

fn open_filesystem(spec: &MountSpec, attrs: MountAttrFlags) -> io::Result<OwnedFd> {
    if spec.is_bind() {
        let (_, source) = open_directory(Path::new(&spec.what), false)?;
        let tree = mount::open_tree(
            source,
            c"",
            OpenTreeFlags::OPEN_TREE_CLONE
                | OpenTreeFlags::OPEN_TREE_CLOEXEC
                | OpenTreeFlags::AT_EMPTY_PATH,
        )?;
        if !attrs.is_empty() {
            set_mount_attributes(&tree, attrs, false)?;
        }
        return Ok(tree);
    }
    let context = mount::fsopen(spec.filesystem.as_str(), FsOpenFlags::FSOPEN_CLOEXEC)?;
    mount::fsconfig_set_string(&context, c"source", spec.source_path()?.as_str())?;
    if attrs.contains(MountAttrFlags::MOUNT_ATTR_RDONLY) {
        mount::fsconfig_set_flag(&context, c"ro")?;
    }
    for option in spec
        .tokens()
        .filter(|option| !MountSpec::is_mount_attribute(option))
    {
        let (key, value) = MountSpec::filesystem_option(option)?;
        if let Some(value) = value {
            mount::fsconfig_set_string(&context, key, value)?;
        } else {
            mount::fsconfig_set_flag(&context, key)?;
        }
    }
    mount::fsconfig_create(&context)?;
    Ok(mount::fsmount(
        &context,
        FsMountFlags::FSMOUNT_CLOEXEC,
        attrs,
    )?)
}

struct Destination {
    parent: OwnedFd,
    target: OwnedFd,
    top: u64,
}

impl Destination {
    fn new(path: &Path, beneath: Option<u64>) -> io::Result<Self> {
        let (parent, target) = open_directory(path, true)?;
        let top = match beneath {
            Some(identity) => identity,
            None => mount_id(&parent)?,
        };
        if top != mount_id(&target)? {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "unexpected filesystem at mount point",
            ));
        }
        Ok(Self {
            parent,
            target,
            top,
        })
    }

    fn attach(self, path: &Path, tree: OwnedFd) -> io::Result<()> {
        let name = path
            .file_name()
            .ok_or_else(|| io::Error::other("missing mount basename"))?;
        let current = fs::openat(&self.parent, name, OPEN_DIR, Mode::empty())?;
        let previous = fs::fstat(&self.target)?;
        let observed = fs::fstat(&current)?;
        if mount_id(&current)? != self.top
            || (previous.st_dev, previous.st_ino) != (observed.st_dev, observed.st_ino)
        {
            return Err(io::Error::other(
                "mount target changed while preparing the filesystem",
            ));
        }
        mount::move_mount(
            tree,
            c"",
            current,
            c"",
            MoveMountFlags::MOVE_MOUNT_F_EMPTY_PATH | MoveMountFlags::MOVE_MOUNT_T_EMPTY_PATH,
        )?;
        Ok(())
    }
}

fn mount_unit(spec: &MountSpec, beneath: Option<u64>) -> io::Result<()> {
    #[cfg(feature = "vm-reexec-test")]
    wait_for_vm_worker_gate("attach")?;
    let dest = Destination::new(&spec.where_, beneath)?;
    let tree = open_filesystem(spec, spec.attributes()?)?;
    let id = mount_id(&tree)?;

    // Record the identity before committing. A timeout or interrupted stop
    // can then clean up this mount without adopting unrelated filesystem state.
    let mut reply = io::stdout().lock();
    reply.write_all(&id.to_ne_bytes())?;
    reply.flush()?;
    dest.attach(&spec.where_, tree)
}

fn automount_unit(path: &Path, timeout: libc::c_ulong) -> io::Result<()> {
    let dest = Destination::new(path, None)?;
    let context = mount::fsopen(c"autofs", FsOpenFlags::FSOPEN_CLOEXEC)?;
    mount::fsconfig_set_string(&context, c"source", c"rynit")?;
    mount::fsconfig_set_fd(&context, c"fd", io::stdin())?;
    mount::fsconfig_set_flag(&context, c"direct")?;
    mount::fsconfig_set_string(&context, c"minproto", c"5")?;
    mount::fsconfig_set_string(&context, c"maxproto", c"5")?;
    mount::fsconfig_create(&context)?;
    let tree = mount::fsmount(
        &context,
        FsMountFlags::FSMOUNT_CLOEXEC,
        MountAttrFlags::MOUNT_ATTR_NODEV
            | MountAttrFlags::MOUNT_ATTR_NOSUID
            | MountAttrFlags::MOUNT_ATTR_NOEXEC,
    )?;
    let control = fs::openat(
        &tree,
        c".",
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    if timeout != 0 {
        autofs::set_timeout(&control, timeout)?;
    }
    autofs::send_control(io::stdout(), mount_id(&tree)?, &control)?;
    dest.attach(path, tree)
}

fn unmount_unit(path: &Path, expected: u64, beneath: Option<u64>) -> io::Result<()> {
    #[cfg(feature = "vm-reexec-test")]
    wait_for_vm_worker_gate("detach")?;
    let (parent, target) = match open_directory(path, false) {
        Ok(pair) => pair,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    };
    let actual = mount_id(&target)?;
    if actual == mount_id(&parent)? || Some(actual) == beneath {
        return Ok(());
    }
    if actual != expected {
        return Err(io::Error::other(
            "another filesystem covers the managed mount point",
        ));
    }
    // umount must not see this worker's own open references to the mount.
    drop((parent, target));
    mount::unmount(path, UnmountFlags::NOFOLLOW)?;
    Ok(())
}

fn swap_resource(
    path: &str,
    priority: Option<i32>,
    expected: Option<u64>,
    zram_bytes: Option<u64>,
) -> io::Result<()> {
    if !Path::new(path).is_absolute() {
        return Err(io::Error::other("swap source must be absolute"));
    }
    let source = fs::open(path, OFlags::PATH | OFlags::CLOEXEC, Mode::empty())?;
    let stat = fs::fstat(&source)?;
    let kind = fs::FileType::from_raw_mode(stat.st_mode);
    if stat.st_uid != 0
        || !(kind == fs::FileType::BlockDevice
            || (kind == fs::FileType::RegularFile && stat.st_mode & 0o077 == 0))
    {
        return Err(io::Error::other(
            "swap requires a root-owned block device or private file",
        ));
    }
    let identity = rynit::storage_identity::swap_identity(stat.st_dev, stat.st_ino, stat.st_rdev);
    let name = CString::new(format!("/proc/self/fd/{}", source.as_raw_fd()))?;
    let zram = zram_bytes
        .map(|_| {
            if kind != fs::FileType::BlockDevice {
                return Err(io::Error::other("ZRAM requires a block device"));
            }
            let sys = std::fs::canonicalize(format!(
                "/sys/dev/block/{}:{}",
                fs::major(stat.st_rdev),
                fs::minor(stat.st_rdev)
            ))?;
            let device = Path::new(path).file_name();
            if sys.parent() != Some(Path::new("/sys/devices/virtual/block"))
                || sys.file_name() != device
                || !device
                    .and_then(|name| name.to_str())
                    .and_then(|name| name.strip_prefix("zram"))
                    .is_some_and(|id| id.parse::<u32>().is_ok())
            {
                return Err(io::Error::other("not the requested ZRAM block device"));
            }
            Ok(sys)
        })
        .transpose()?;
    if let Some(expected) = expected {
        if expected != identity {
            return Err(io::Error::other("swap source identity has changed"));
        }
        // SAFETY: name is NUL-terminated and source pins the original inode.
        if unsafe { libc::swapoff(name.as_ptr()) } < 0 {
            let error = io::Error::last_os_error();
            if zram.is_none() || error.raw_os_error() != Some(libc::EINVAL) {
                return Err(error);
            }
        }
        if let Some(sys) = &zram {
            std::fs::write(sys.join("reset"), b"1")?;
        }
        return Ok(());
    }
    // Linux sys/swap.h uses bit 15 to enable the low 15-bit priority.
    let flags = match priority {
        Some(-1) => 0,
        Some(value @ 0..=32767) => 0x8000 | value,
        _ => return Err(io::Error::other("invalid swap priority")),
    };
    if let Some(sys) = &zram {
        if std::fs::read_to_string(sys.join("disksize"))?.trim() != "0" {
            return Err(io::Error::other("ZRAM device is already initialized"));
        }
        let bytes = zram_bytes.ok_or_else(|| io::Error::other("missing ZRAM size"))?;
        std::fs::write(sys.join("disksize"), bytes.to_string())?;
        // Resolve the path through this worker's open descriptor. Keep the
        // formatter's output away from the binary storage reply channel.
        let pinned = format!("/proc/{}/fd/{}", std::process::id(), source.as_raw_fd());
        let format = Command::new("/usr/bin/mkswap")
            .arg(pinned)
            .stdout(Stdio::null())
            .status();
        match format {
            Ok(status) if status.success() => (),
            other => {
                let _ = std::fs::write(sys.join("reset"), b"1");
                return Err(io::Error::other(format!(
                    "ZRAM formatter failed: {other:?}"
                )));
            }
        }
    }
    // SAFETY: name is NUL-terminated and source pins the selected inode.
    if unsafe { libc::swapon(name.as_ptr(), flags) } < 0 {
        let error = io::Error::last_os_error();
        if let Some(sys) = &zram {
            let _ = std::fs::write(sys.join("reset"), b"1");
        }
        return Err(error);
    }
    if let Err(error) = io::stdout().lock().write_all(&identity.to_ne_bytes()) {
        // SAFETY: undo our activation against the same pinned inode.
        if unsafe { libc::swapoff(name.as_ptr()) } == 0
            && let Some(sys) = &zram
        {
            let _ = std::fs::write(sys.join("reset"), b"1");
        }
        return Err(error);
    }
    Ok(())
}

fn run() -> io::Result<()> {
    if !process::geteuid().is_root() || process::getppid() != Some(Pid::INIT) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "the mount worker requires a root PID 1 parent",
        ));
    }
    let params: Vec<_> = std::env::args().skip(1).take(7).collect();
    let number = |id: &str| id.parse::<u64>().map_err(io::Error::other);
    let beneath = |id: &str| number(id).map(|n| (n != 0).then_some(n));
    match params.as_slice() {
        [action, name, device, key, mode]
            if action == "crypt-open" && matches!(mode.as_str(), "0" | "1") =>
        {
            crypt::open(&rynit::crypttab::CryptSpec::parse(
                name,
                device,
                key,
                mode == "1",
            )?)
        }
        [action, name, identity] if action == "crypt-close" => crypt::close(
            name,
            u128::from_str_radix(identity, 16).map_err(io::Error::other)?,
        ),
        [action, what, where_, filesystem, options, base] if action == "attach" => mount_unit(
            &MountSpec::parse(what, where_, filesystem, options)?,
            beneath(base)?,
        ),
        [action, where_, id, base] if action == "detach" && id != "0" => unmount_unit(
            &MountSpec::destination(where_)?,
            number(id)?,
            beneath(base)?,
        ),
        [action, where_, seconds] if action == "automount" => automount_unit(
            &MountSpec::destination(where_)?,
            seconds.parse().map_err(io::Error::other)?,
        ),
        [action] if action == "expire" => {
            #[cfg(feature = "vm-reexec-test")]
            wait_for_vm_worker_gate("expire")?;
            autofs::expire(io::stdin())
        }
        [action, path, value] if action == "swap-on" => swap_resource(
            path,
            Some(value.parse().map_err(io::Error::other)?),
            None,
            None,
        ),
        [action, path, value] if action == "swap-off" => {
            swap_resource(path, None, Some(number(value)?), None)
        }
        [action, path, value, bytes] if action == "swap-on" => swap_resource(
            path,
            Some(value.parse().map_err(io::Error::other)?),
            None,
            Some(number(bytes)?),
        ),
        [action, path, value, bytes] if action == "swap-off" => {
            swap_resource(path, None, Some(number(value)?), Some(number(bytes)?))
        }
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid mount worker arguments",
        )),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("rynit-mount: {err}");
            ExitCode::FAILURE
        }
    }
}
