use std::io;
use std::path::Path;
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("rynit-fsck: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> io::Result<()> {
    let mut args = std::env::args().skip(1);
    let filesystem = args.next().ok_or_else(usage)?;
    let device = args.next().ok_or_else(usage)?;
    if args.next().is_some() {
        return Err(usage());
    }
    validate(&filesystem, &device)?;

    let status = Command::new("/usr/bin/fsck")
        .args(["-p", "-t", &filesystem, &device])
        .status()?;
    let code = status.code();
    check_status(code, &device)?;
    println!(
        "filesystem check complete: {device} ({filesystem}, status {})",
        code.unwrap_or(0)
    );
    Ok(())
}

fn check_status(code: Option<i32>, device: &str) -> io::Result<()> {
    match code {
        // fsck uses bit 0 to report that errors were corrected. That is a
        // successful preen and the filesystem may be mounted.
        Some(0 | 1) => Ok(()),
        Some(2) => Err(io::Error::other(format!(
            "fsck requires a system reboot before mounting {device}"
        ))),
        Some(value) => Err(io::Error::other(format!(
            "fsck failed for {device} with status {value}"
        ))),
        None => Err(io::Error::other(format!(
            "fsck terminated by signal for {device}"
        ))),
    }
}

fn usage() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        "usage: rynit-fsck FILESYSTEM /dev/DEVICE",
    )
}

fn validate(filesystem: &str, device: &str) -> io::Result<()> {
    if !matches!(
        filesystem,
        "ext2" | "ext3" | "ext4" | "vfat" | "exfat" | "f2fs"
    ) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "unsupported filesystem checker",
        ));
    }
    let path = Path::new(device);
    if !path.is_absolute()
        || !path.starts_with("/dev")
        || path
            .as_os_str()
            .as_encoded_bytes()
            .iter()
            .any(u8::is_ascii_control)
        || path.components().any(|component| {
            matches!(
                component,
                std::path::Component::ParentDir | std::path::Component::CurDir
            )
        })
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "filesystem checks require a safe /dev device path",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_device_and_unsupported_inputs_before_spawning() {
        for (filesystem, device) in [
            ("ext4", "/etc/passwd"),
            ("ext4", "/dev/../etc/passwd"),
            ("nfs", "/dev/vdb"),
            ("ext4", "/dev/vdb\n--help"),
        ] {
            let error = validate(filesystem, device).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        }
    }

    #[test]
    fn accepts_clean_and_corrected_checks_but_rejects_reboot_and_repair_results() {
        assert!(check_status(Some(0), "/dev/vdb").is_ok());
        assert!(check_status(Some(1), "/dev/vdb").is_ok());
        assert!(
            check_status(Some(2), "/dev/vdb")
                .unwrap_err()
                .to_string()
                .contains("reboot")
        );
        assert!(check_status(Some(4), "/dev/vdb").is_err());
        assert!(
            check_status(None, "/dev/vdb")
                .unwrap_err()
                .to_string()
                .contains("signal")
        );
    }
}
