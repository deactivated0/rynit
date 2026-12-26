use std::fs;
use std::io;
use std::os::unix::process::ExitStatusExt;
use std::process::Command;

pub(super) fn run(mode: &str) -> io::Result<()> {
    if fs::read_to_string("/sys/class/dmi/id/product_name")?.trim() != "RynitLab" {
        return Err(io::Error::other(
            "seccomp probe requires the RynitLab guest",
        ));
    }
    match mode {
        "control" | "filtered" | "descendant" => {
            let filtered = mode != "control";
            check_mode(65200, filtered)?;
            let result = read_own_memory();
            if filtered {
                if result.as_ref().err().and_then(io::Error::raw_os_error) != Some(libc::EPERM) {
                    return Err(io::Error::other(format!(
                        "unexpected filtered memory read: {result:?}"
                    )));
                }
            } else {
                result?;
            }
            if mode == "filtered" {
                let fixture = std::env::current_exe()?;
                let descendant = Command::new(&fixture)
                    .args(["seccomp", "descendant"])
                    .status()?;
                if !descendant.success() {
                    return Err(io::Error::other("exec descendant did not inherit filter"));
                }
                #[cfg(all(target_arch = "x86_64", target_pointer_width = "64"))]
                for abi in ["x32", "legacy"] {
                    let status = Command::new(&fixture).args(["seccomp", abi]).status()?;
                    if status.signal() != Some(libc::SIGSYS) {
                        return Err(io::Error::other(format!("unexpected {abi} exit: {status}")));
                    }
                    println!("RYNIT_SECCOMP_ABI {abi} SIGSYS");
                }
            }
            println!("RYNIT_SECCOMP_PROBE {mode} uid=65200");
        }
        "mount-control" | "mount-filtered" => {
            let filtered = mode == "mount-filtered";
            check_mode(0, filtered)?;
            let target = c"/run/rynit-seccomp-mount";
            // SAFETY: this is the guarded disposable test guest. All string
            // pointers remain live through the synchronous mount call.
            let result = unsafe {
                libc::mount(
                    c"tmpfs".as_ptr(),
                    target.as_ptr(),
                    c"tmpfs".as_ptr(),
                    0,
                    std::ptr::null(),
                )
            };
            if result == 0 {
                // SAFETY: this is the fixture's mount, created above.
                if unsafe { libc::umount(target.as_ptr()) } != 0 {
                    return Err(io::Error::last_os_error());
                }
                if filtered {
                    return Err(io::Error::other("filtered service mounted a filesystem"));
                }
            } else {
                let error = io::Error::last_os_error();
                if !filtered || error.raw_os_error() != Some(libc::EPERM) {
                    return Err(error);
                }
            }
            println!("RYNIT_SECCOMP_PROBE {mode} uid=0");
        }
        #[cfg(all(target_arch = "x86_64", target_pointer_width = "64"))]
        "x32" | "legacy" => {
            let number = if mode == "x32" {
                libc::SYS_getpid | libc::c_long::from(linux_raw_sys::general::__X32_SYSCALL_BIT)
            } else {
                512
            };
            // SAFETY: the ABI probes run only in separate filtered children
            // of this disposable guest. Null arguments provide no data.
            unsafe { libc::syscall(number, 0, 0, 0, 0, 0, 0) };
            return Err(io::Error::other("ABI probe returned"));
        }
        _ => return Err(io::Error::other("unknown seccomp test mode")),
    }
    Ok(())
}

fn check_mode(uid: u32, filtered: bool) -> io::Result<()> {
    let status = fs::read_to_string("/proc/self/status")?;
    let expected = if filtered { "2" } else { "0" };
    if rustix::process::geteuid().as_raw() != uid
        || !status.lines().any(|line| {
            line.strip_prefix("Seccomp:")
                .is_some_and(|value| value.trim() == expected)
        })
        || !status.lines().any(|line| {
            line.strip_prefix("NoNewPrivs:")
                .is_some_and(|value| value.trim() == "1")
        })
    {
        return Err(io::Error::other("unexpected credentials or seccomp state"));
    }
    Ok(())
}

fn read_own_memory() -> io::Result<()> {
    let input = [0x47u8];
    let mut output = [0u8];
    let local = libc::iovec {
        iov_base: output.as_mut_ptr().cast(),
        iov_len: output.len(),
    };
    let remote = libc::iovec {
        iov_base: input.as_ptr().cast_mut().cast(),
        iov_len: input.len(),
    };
    // SAFETY: both buffers and vectors remain valid through the call. The
    // remote buffer is only read and belongs to the calling test process.
    let read = unsafe {
        libc::process_vm_readv(std::process::id() as libc::pid_t, &local, 1, &remote, 1, 0)
    };
    if read < 0 {
        Err(io::Error::last_os_error())
    } else if read == 1 && output == input {
        Ok(())
    } else {
        Err(io::Error::other(
            "self-memory probe returned incorrect data",
        ))
    }
}
