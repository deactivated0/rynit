//! Device-mapper lifecycle for the privileged Rynit storage worker.

use super::{OPEN_DIR, open_directory};
use rustix::fs::{self as linux_fs, Mode, OFlags};
use rynit::crypttab::{CryptSpec, luks_uuid, valid_mapping};
use rynit::device_mapper;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::process::{Command, Stdio};

const CRYPTSETUP: &str = "/usr/bin/cryptsetup";

pub(super) fn open(spec: &CryptSpec) -> io::Result<()> {
    if device_mapper::find_mapping(&spec.name)?.is_some() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "LUKS mapping is already active",
        ));
    }
    let device = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(&spec.device)?;
    let metadata = device.metadata()?;
    if !metadata.file_type().is_block_device() || metadata.uid() != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "LUKS source must be a root-owned block device",
        ));
    }
    let (key, key_bytes) = read_key(&spec.key)?;
    let device_path = fd_path(&device);
    let key_path = fd_path(&key);
    let mut identify = cryptsetup();
    identify
        .args(["luksUUID", &device_path])
        .stdout(Stdio::piped());
    let output = identify.output()?;
    let identity = std::str::from_utf8(&output.stdout)
        .ok()
        .and_then(|text| luks_uuid(text.trim()))
        .filter(|_| output.status.success())
        .ok_or_else(|| io::Error::other("failed to read the LUKS header UUID"))?;
    if device_mapper::find_mapping(&spec.name)?.is_some() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "LUKS mapping appeared before open",
        ));
    }

    // Send the intended identity before mutation. The manager can then
    // clean up an interrupted command even if this worker never returns.
    let mut reply = io::stdout().lock();
    reply.write_all(&identity.to_ne_bytes())?;
    reply.flush()?;
    drop(reply);

    let mut command = cryptsetup();
    command.args([
        "open",
        "--type",
        "luks",
        "--batch-mode",
        "--key-file",
        &key_path,
    ]);
    command.arg("--keyfile-size").arg(key_bytes.to_string());
    if spec.read_only {
        command.arg("--readonly");
    }
    let status = command.args([&device_path, &spec.name]).status()?;
    if !status.success() {
        return Err(io::Error::other(format!(
            "cryptsetup open returned {status}"
        )));
    }
    device_mapper::validate_mapping(&spec.name, identity, Path::new(&spec.device))?;
    Ok(())
}

pub(super) fn close(name: &str, identity: u128) -> io::Result<()> {
    if !valid_mapping(name) || identity == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid LUKS detach identity",
        ));
    }
    let Some(actual) = device_mapper::find_mapping(name)? else {
        return Ok(());
    };
    if actual.identity(name) != Some(identity) {
        return Err(io::Error::other(
            "refusing to close a different mapper identity",
        ));
    }
    let status = cryptsetup().args(["close", name]).status()?;
    if !status.success() || device_mapper::find_mapping(name)?.is_some() {
        return Err(io::Error::other(format!(
            "cryptsetup close did not remove {name}: {status}"
        )));
    }
    Ok(())
}

fn cryptsetup() -> Command {
    let mut command = Command::new(CRYPTSETUP);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit());
    command
}

fn fd_path(file: &File) -> String {
    format!("/proc/{}/fd/{}", std::process::id(), file.as_raw_fd())
}

fn read_key(path: &Path) -> io::Result<(File, u64)> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("missing key directory"))?;
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::other("missing key filename"))?;
    let directory = if parent == Path::new("/") {
        linux_fs::open(c"/", OPEN_DIR, Mode::empty())?
    } else {
        open_directory(parent, false)?.1
    };
    let metadata = linux_fs::fstat(&directory)?;
    if metadata.st_uid != 0 || metadata.st_mode & 0o022 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "key directory is writable by other users",
        ));
    }
    let fd = linux_fs::openat(
        &directory,
        name,
        OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
        Mode::empty(),
    )?;
    let file = File::from(fd);
    let metadata = file.metadata()?;
    if !metadata.is_file()
        || metadata.uid() != 0
        || metadata.mode() & 0o077 != 0
        || !(1..=65536).contains(&metadata.len())
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "LUKS key file must be a root-only regular file of at most 64 KiB",
        ));
    }
    Ok((file, metadata.len()))
}
