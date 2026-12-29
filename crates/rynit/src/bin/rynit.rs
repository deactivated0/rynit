#[cfg(feature = "allocator-mimalloc")]
#[global_allocator]
static GLOBAL_ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

use rynit::manager::{self, Options};
use rynit::reexec::{self, RollbackInfo};
use rynit::scheduler::{Concurrency, JobLimit, Policy};
use std::io;
#[cfg(feature = "vm-reexec-test")]
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
#[cfg(feature = "vm-reexec-test")]
use std::process::Command;
use std::time::Instant;

fn main() {
    if let Err(payload) = catch_manager_entry(run) {
        // Panic payloads can have user-defined destructors. PID 1 must not
        // trigger a second panic while unwinding into emergency recovery.
        std::mem::forget(payload);
        let message = b"rynit: panic in manager; entering authenticated emergency recovery\n";
        // SAFETY: the byte string is initialized and the write is best effort;
        // a broken console must not trigger another panic on the PID 1 path.
        unsafe {
            libc::write(2, message.as_ptr().cast(), message.len());
        }
        if std::process::id() == 1 {
            manager::emergency_shell();
        }
        std::process::exit(101);
    }
}

fn catch_manager_entry(
    entry: impl FnOnce(),
) -> Result<(), Box<dyn std::any::Any + Send + 'static>> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(entry))
}

fn run() {
    #[cfg(feature = "vm-reexec-test")]
    if std::process::id() == 1 && std::env::var_os("RYNIT_VM_TEST_PANIC").is_some() {
        panic!("VM-injected PID 1 manager panic");
    }

    let mut rollback_info = match rollback_argument() {
        // SAFETY: PID 1 adopts the private recovery bundle once, before
        // constructing manager state or spawning any children.
        Some(fd) if std::process::id() == 1 => match unsafe { reexec::read_rollback_info(fd) } {
            Ok(info) => Some(info),
            Err(error) => {
                eprintln!("rynit: invalid re-exec rollback data: {error}");
                manager::emergency_shell();
            }
        },
        _ => None,
    };

    #[cfg(feature = "vm-reexec-test")]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|argument| argument == "--vm-reexec-test-client")
    {
        std::process::exit(run_vm_reexec_test_client());
    }

    let started = Instant::now();
    let parsed_options = options(started);
    #[cfg(feature = "vm-reexec-test")]
    if let Ok(Some(options)) = &parsed_options
        && let Err(error) = spawn_vm_reexec_test_client(options)
    {
        eprintln!("rynit: could not start VM re-execution test client: {error}");
        manager::emergency_shell();
    }
    let result = parsed_options.and_then(|options| {
        options.map_or(Ok(()), |opts| {
            manager::run_with_recovery(opts, &mut rollback_info)
        })
    });
    if let Err(err) = result {
        if let Some(info) = rollback_info.as_ref() {
            eprintln!("rynit: replacement startup failed ({err}); restoring previous image");
            if let Err(rollback_error) = rollback_to_previous_image(info) {
                eprintln!("rynit: previous image rollback failed: {rollback_error}");
            }
        }
        eprintln!("rynit: {err}");
        manager::emergency_shell();
    }
}

fn rollback_argument() -> Option<i32> {
    std::env::args_os().find_map(|argument| {
        argument
            .to_str()?
            .strip_prefix("--rynit-rollback-fd=")?
            .parse::<i32>()
            .ok()
    })
}

fn rollback_to_previous_image(info: &RollbackInfo) -> io::Result<()> {
    // SAFETY: single-threaded PID 1 exclusively owns the inherited recovery slots until commit.
    unsafe { reexec::restore_rollback_descriptors(info) }?;

    let mut args = std::env::args_os();
    let argv0 = args.next().unwrap_or_else(|| "rynit".into());
    let mut argv = vec![argv0];
    argv.extend(args.filter(|argument| {
        let Some(text) = argument.to_str() else {
            return true;
        };
        !text.starts_with("--rynit-rollback-fd=")
            && !text.starts_with("--rynit-rollback-notice=")
            && !text.starts_with("--rynit-test-fail-restore=")
            && !text.starts_with("--rynit-test-corrupt-handoff-fd=")
    }));
    argv.push("--rynit-rollback-notice=1".into());

    let argv = argv
        .iter()
        .map(|arg| {
            std::ffi::CString::new(arg.as_os_str().as_bytes()).map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidInput, "PID 1 argument contains NUL")
            })
        })
        .collect::<io::Result<Vec<_>>>()?;
    let mut argv_ptrs = argv.iter().map(|arg| arg.as_ptr()).collect::<Vec<_>>();
    argv_ptrs.push(std::ptr::null());

    let env = std::env::vars_os()
        .map(|(key, value)| {
            let mut bytes = key.as_os_str().as_bytes().to_vec();
            bytes.push(b'=');
            bytes.extend_from_slice(value.as_os_str().as_bytes());
            std::ffi::CString::new(bytes).map_err(|_| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "PID 1 environment contains NUL",
                )
            })
        })
        .collect::<io::Result<Vec<_>>>()?;
    let mut env_ptrs = env.iter().map(|value| value.as_ptr()).collect::<Vec<_>>();
    env_ptrs.push(std::ptr::null());

    // SAFETY: all C strings and pointer arrays remain alive for the syscall.
    // The executable descriptor pins the image that launched PID 1 before the
    // failed replacement.
    let status = unsafe {
        libc::syscall(
            libc::SYS_execveat,
            info.executable_fd(),
            c"".as_ptr(),
            argv_ptrs.as_ptr(),
            env_ptrs.as_ptr(),
            libc::AT_EMPTY_PATH,
        )
    };
    if status == -1 {
        Err(io::Error::last_os_error())
    } else {
        Err(io::Error::other(
            "execveat returned without replacing PID 1",
        ))
    }
}

#[cfg(feature = "vm-reexec-test")]
fn spawn_vm_reexec_test_client(options: &Options) -> io::Result<()> {
    if std::process::id() != 1
        || options.user
        || options.handoff_fd.is_some()
        || options.reexec_client_fd.is_some()
        || !matches!(
            options.target.as_deref(),
            Some("reexec-live.target" | "reexec-multi.target" | "reexec-notify.target")
        )
    {
        return Ok(());
    }
    let cmdline = std::fs::read_to_string("/proc/cmdline")?;
    if !cmdline
        .split_ascii_whitespace()
        .any(|argument| argument == "rynit.vm-reexec-test=1")
    {
        return Ok(());
    }
    let child = Command::new("/usr/bin/rynit")
        .arg("--vm-reexec-test-client")
        .spawn()?;
    drop(child);
    Ok(())
}

#[cfg(feature = "vm-reexec-test")]
fn run_tmpfs_options_with_size(options: &[String], size_bytes: u64) -> Vec<String> {
    let mut resized = options
        .iter()
        .filter(|option| !option.starts_with("size="))
        .cloned()
        .collect::<Vec<_>>();
    resized.push(format!("size={size_bytes}"));
    resized
}

#[cfg(feature = "vm-reexec-test")]
fn run_mount_options() -> io::Result<Vec<String>> {
    let mounts = std::fs::read_to_string("/proc/mounts")?;
    for line in mounts.lines() {
        let fields = line.split_whitespace().collect::<Vec<_>>();
        if fields.get(1) != Some(&"/run") {
            continue;
        }
        if fields.get(2) != Some(&"tmpfs") {
            return Err(io::Error::other("/run is not a tmpfs mount"));
        }
        let options = fields
            .get(3)
            .ok_or_else(|| io::Error::other("/run mount options are missing"))?;
        return Ok(options.split(',').map(str::to_owned).collect());
    }
    Err(io::Error::other("/run tmpfs mount was not found"))
}

#[cfg(feature = "vm-reexec-test")]
fn run_tmpfs_stats() -> io::Result<(u64, u64, u64)> {
    let stats = rustix::fs::statvfs("/run").map_err(io::Error::from)?;
    let block_size = if stats.f_frsize == 0 {
        stats.f_bsize
    } else {
        stats.f_frsize
    };
    if block_size == 0 {
        return Err(io::Error::other(
            "/run reports a zero filesystem block size",
        ));
    }
    let total = stats
        .f_blocks
        .checked_mul(block_size)
        .ok_or_else(|| io::Error::other("/run capacity overflow"))?;
    let free = stats
        .f_bfree
        .checked_mul(block_size)
        .ok_or_else(|| io::Error::other("/run free-space overflow"))?;
    Ok((total, total.saturating_sub(free), block_size))
}

#[cfg(feature = "vm-reexec-test")]
fn remount_run(options: &[String]) -> io::Result<()> {
    let option_list = format!("remount,{}", options.join(","));
    let output = Command::new("/usr/bin/mount")
        .arg("-t")
        .arg("tmpfs")
        .arg("-o")
        .arg(option_list)
        .arg("tmpfs")
        .arg("/run")
        .output()?;
    if output.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "remounting /run failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
}

#[cfg(feature = "vm-reexec-test")]
struct FullRunPressure {
    original_options: Vec<String>,
    original_size_bytes: u64,
    configured_limit_bytes: u64,
    filled_bytes: u64,
    fill_path: PathBuf,
    constrained: bool,
}

#[cfg(feature = "vm-reexec-test")]
impl FullRunPressure {
    fn fill() -> io::Result<Self> {
        if std::fs::read_to_string("/sys/class/dmi/id/product_name")?.trim() != "RynitLab" {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "full-/run fault injection is restricted to the RynitLab VM",
            ));
        }
        const EXTRA_CAPACITY: u64 = 16 * 1024 * 1024;
        let original_options = run_mount_options()?;
        let (original_size_bytes, used_bytes, _) = run_tmpfs_stats()?;
        let configured_limit_bytes = used_bytes
            .checked_add(EXTRA_CAPACITY)
            .ok_or_else(|| io::Error::other("/run test size overflow"))?;
        let mut pressure = Self {
            original_options: original_options.clone(),
            original_size_bytes,
            configured_limit_bytes,
            filled_bytes: 0,
            fill_path: PathBuf::from("/run/.rynit-reexec-full-run.fill"),
            constrained: false,
        };
        let limited_options =
            run_tmpfs_options_with_size(&original_options, configured_limit_bytes);
        remount_run(&limited_options)?;
        pressure.constrained = true;

        let mut filler = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&pressure.fill_path)?;
        let zeroes = [0u8; 4096];
        loop {
            match filler.write(&zeroes) {
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::WriteZero,
                        "tmpfs write made no progress",
                    ));
                }
                Ok(bytes) => pressure.filled_bytes += bytes as u64,
                Err(error) if error.raw_os_error() == Some(libc::ENOSPC) => break,
                Err(error) => return Err(error),
            }
        }
        drop(filler);
        if pressure.filled_bytes == 0 {
            return Err(io::Error::other(
                "/run reached ENOSPC without accepting any data",
            ));
        }
        Ok(pressure)
    }

    fn restore(&mut self) -> io::Result<u64> {
        if self.constrained {
            match std::fs::remove_file(&self.fill_path) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            let restored_options =
                run_tmpfs_options_with_size(&self.original_options, self.original_size_bytes);
            remount_run(&restored_options)?;
            self.constrained = false;
        }
        let (restored_size_bytes, _, block_size) = run_tmpfs_stats()?;
        if restored_size_bytes.abs_diff(self.original_size_bytes) > block_size {
            return Err(io::Error::other(format!(
                "/run capacity was not restored: expected {}, observed {restored_size_bytes}",
                self.original_size_bytes
            )));
        }
        Ok(restored_size_bytes)
    }
}

#[cfg(feature = "vm-reexec-test")]
impl Drop for FullRunPressure {
    fn drop(&mut self) {
        if let Err(error) = self.restore() {
            eprintln!("RYNIT_REEXEC_FULL_RUN_CLEANUP_FAILED error={error}");
        }
    }
}

#[cfg(feature = "vm-reexec-test")]
fn run_vm_reexec_test_client() -> i32 {
    use std::time::{Duration, Instant};

    let fail = |stage: &str, detail: &str| {
        eprintln!("RYNIT_REEXEC_TEST_FAILED stage={stage} detail={detail}");
        let _ = Command::new("/usr/bin/rynctl").arg("poweroff").status();
        1
    };

    let cmdline = match std::fs::read_to_string("/proc/cmdline") {
        Ok(cmdline) => cmdline,
        Err(error) => return fail("cmdline", &error.to_string()),
    };
    let handoff_fault = vm_reexec_handoff_fault_requested(&cmdline);
    let multi_service = cmdline.split_ascii_whitespace().any(|argument| {
        matches!(
            argument,
            "rynit.target=reexec-multi.target" | "rynit.target=reexec-notify.target"
        )
    });
    let notify_service = cmdline
        .split_ascii_whitespace()
        .any(|argument| argument == "rynit.target=reexec-notify.target");
    let full_run_test = cmdline
        .split_ascii_whitespace()
        .any(|argument| argument == "rynit.vm-reexec-full-run=1");
    let child_exit_test = cmdline
        .split_ascii_whitespace()
        .any(|argument| argument == "rynit.vm-reexec-child-exit=1");
    let target = if notify_service {
        "reexec-notify.target"
    } else if multi_service {
        "reexec-multi.target"
    } else {
        "reexec-live.target"
    };
    let mut target_ready = false;
    let readiness_deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < readiness_deadline {
        if Command::new("/usr/bin/rynctl")
            .args(["is-active", target])
            .output()
            .is_ok_and(|output| output.status.success())
            && Command::new("/usr/bin/rynctl")
                .args(["is-active", "reexec-live.service"])
                .output()
                .is_ok_and(|output| output.status.success())
            && (!multi_service
                || Command::new("/usr/bin/rynctl")
                    .args(["is-active", "reexec-live-simple.service"])
                    .output()
                    .is_ok_and(|output| output.status.success()))
            && (!notify_service
                || Command::new("/usr/bin/rynctl")
                    .args(["is-active", "reexec-live-notify.service"])
                    .output()
                    .is_ok_and(|output| output.status.success()))
            && (!notify_service
                || Command::new("/usr/bin/rynctl")
                    .args(["is-active", "reexec-live-forking.service"])
                    .output()
                    .is_ok_and(|output| output.status.success()))
            && (!notify_service
                || Command::new("/usr/bin/rynctl")
                    .args(["is-active", "reexec-live-timer.timer"])
                    .output()
                    .is_ok_and(|output| output.status.success()))
        {
            target_ready = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    if !target_ready {
        return fail("target", "live-service test target did not become active");
    }
    if !std::path::Path::new("/run/rynit-reexec-start-pre-once").is_dir()
        || !std::path::Path::new("/run/rynit-reexec-start-post-once").is_dir()
    {
        return fail(
            "hook-before",
            "completed start hooks did not leave their markers",
        );
    }

    let service_pid_before = match service_main_pid("reexec-live.service") {
        Ok(pid) => pid,
        Err(error) => return fail("service-before", &error),
    };
    let service_log_before_count =
        match wait_for_service_log("reexec-live.service", "RYNIT_LIVE_LOG_BEFORE") {
            Ok(count) => count,
            Err(error) => return fail("service-log-before", &error),
        };
    let service_starttime_before = match process_starttime(service_pid_before) {
        Ok(starttime) => starttime,
        Err(error) => return fail("service-before", &error.to_string()),
    };
    let child_exit_cgroup = if child_exit_test {
        match service_cgroup_path("reexec-live.service") {
            Ok(path) => Some(path),
            Err(error) => return fail("child-exit-cgroup-before", &error),
        }
    } else {
        None
    };
    let secondary_before = if multi_service {
        let pid = match service_main_pid("reexec-live-simple.service") {
            Ok(pid) => pid,
            Err(error) => return fail("secondary-service-before", &error),
        };
        if let Err(error) =
            wait_for_service_log("reexec-live-simple.service", "RYNIT_MULTI_LOG_BEFORE")
        {
            return fail("secondary-service-log-before", &error);
        }
        let starttime = match process_starttime(pid) {
            Ok(starttime) => starttime,
            Err(error) => return fail("secondary-service-before", &error.to_string()),
        };
        Some((pid, starttime))
    } else {
        None
    };
    let notify_before = if notify_service {
        if let Err(error) =
            wait_for_service_log("reexec-live-notify.service", "RYNIT_NOTIFY_LOG_BEFORE")
        {
            return fail("notify-log-before", &error);
        }
        let pid = match service_main_pid("reexec-live-notify.service") {
            Ok(pid) => pid,
            Err(error) => return fail("notify-service-before", &error),
        };
        let starttime = match process_starttime(pid) {
            Ok(starttime) => starttime,
            Err(error) => return fail("notify-service-before", &error.to_string()),
        };
        Some((pid, starttime))
    } else {
        None
    };
    let forking_before = if notify_service {
        if let Err(error) =
            wait_for_service_log("reexec-live-forking.service", "forking fixture ready")
        {
            return fail("forking-service-log-before", &error);
        }
        let pid = match service_main_pid("reexec-live-forking.service") {
            Ok(pid) => pid,
            Err(error) => return fail("forking-service-before", &error),
        };
        let starttime = match process_starttime(pid) {
            Ok(starttime) => starttime,
            Err(error) => return fail("forking-service-before", &error.to_string()),
        };
        Some((pid, starttime))
    } else {
        None
    };
    let timer_remaining_before_ms = if notify_service {
        let marker = std::path::Path::new("/run/rynit-reexec-timer-fired");
        if marker.exists() {
            return fail("timer-before", "timer fired before the re-exec request");
        }
        match activation_timer_remaining_ms("reexec-live-timer.timer") {
            Ok(remaining) if remaining > 1_000 => Some(remaining),
            Ok(remaining) => {
                return fail(
                    "timer-before",
                    &format!("timer deadline is too close before re-exec: {remaining} ms"),
                );
            }
            Err(error) => return fail("timer-before", &error),
        }
    } else {
        None
    };
    let timer_before_reexec = Instant::now();
    let before = match process_starttime(1) {
        Ok(starttime) => starttime,
        Err(error) => return fail("before", &error.to_string()),
    };
    let mut full_run_pressure = if full_run_test {
        match FullRunPressure::fill() {
            Ok(pressure) => {
                println!(
                    "RYNIT_REEXEC_FULL_RUN_PRESSURE filled_bytes={} configured_limit_bytes={} enospc=1",
                    pressure.filled_bytes, pressure.configured_limit_bytes
                );
                Some(pressure)
            }
            Err(error) => return fail("full-run-setup", &error.to_string()),
        }
    } else {
        None
    };
    let expect_exec_failure = vm_reexec_failure_requested();
    let expect_restore_failure = vm_reexec_restore_failure_requested() || handoff_fault.is_some();
    let output = match Command::new("/usr/bin/rynctl")
        .arg("daemon-reexec")
        .output()
    {
        Ok(output) => output,
        Err(error) => return fail("request", &error.to_string()),
    };
    if child_exit_test {
        if service_log_before_count != 1 {
            return fail(
                "child-exit-log-before",
                "test service did not emit exactly one pre-re-exec marker",
            );
        }
        if output.status.success()
            || !String::from_utf8_lossy(&output.stderr)
                .contains("replacement restore failed; previous manager restored")
        {
            let detail = String::from_utf8_lossy(&output.stderr);
            return fail(
                "child-exit-rollback",
                &format!("exited child was not rejected during restore: {detail}"),
            );
        }
        let Some(cgroup) = child_exit_cgroup.as_deref() else {
            return fail(
                "child-exit-cgroup-before",
                "service cgroup path was not captured",
            );
        };
        if let Err(error) = verify_vm_reexec_child_exit(
            before,
            service_pid_before,
            service_starttime_before,
            cgroup,
        ) {
            return fail("child-exit-recovery", &error);
        }
        return match Command::new("/usr/bin/rynctl").arg("poweroff").status() {
            Ok(status) if status.success() => 0,
            Ok(status) => fail("poweroff", &status.to_string()),
            Err(error) => fail("poweroff", &error.to_string()),
        };
    }
    if let Some(fault) = handoff_fault {
        let refusal = String::from_utf8_lossy(&output.stderr);
        if output.status.success()
            || !refusal.contains("replacement restore failed; previous manager restored")
        {
            return fail(
                "handoff-fault-refusal",
                &format!("injected {fault} was not refused after rollback: {refusal}"),
            );
        }
        println!("RYNIT_REEXEC_HANDOFF_FAULT_REJECTED fault={fault} refusal=1");
    }
    if expect_restore_failure {
        if output.status.success()
            || !String::from_utf8_lossy(&output.stderr)
                .contains("replacement restore failed; previous manager restored")
        {
            let detail = String::from_utf8_lossy(&output.stderr);
            return fail(
                "restore-rollback",
                &format!("failed replacement did not restore the previous manager: {detail}"),
            );
        }
    } else if expect_exec_failure {
        if output.status.success()
            || !String::from_utf8_lossy(&output.stderr).contains("VM-injected execve failure:")
        {
            let detail = String::from_utf8_lossy(&output.stderr);
            return fail(
                "exec-failure",
                &format!("injected exec failure did not return a manager refusal: {detail}"),
            );
        }
    } else if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        if let Some(pressure) = full_run_pressure.as_mut()
            && let Err(error) = pressure.restore()
        {
            return fail("full-run-cleanup", &error.to_string());
        }
        return fail("request", detail.trim());
    }

    let full_run_restored = if let Some(pressure) = full_run_pressure.as_mut() {
        match pressure.restore() {
            Ok(restored_size_bytes) => Some((
                pressure.filled_bytes,
                pressure.configured_limit_bytes,
                pressure.original_size_bytes,
                restored_size_bytes,
            )),
            Err(error) => return fail("full-run-cleanup", &error.to_string()),
        }
    } else {
        None
    };

    if cmdline
        .split_ascii_whitespace()
        .any(|arg| arg == "rynit.vm-reexec-config-race=1")
    {
        let path = "/etc/rynit/system/reexec-invalid.service";
        let reload = || {
            Command::new("/usr/bin/rynctl")
                .arg("daemon-reload")
                .output()
        };
        if !std::fs::read(path).is_ok_and(|b| b == b"[Service]\nInvalidDirective=yes\n")
            || !reload().is_ok_and(|out| {
                !out.status.success()
                    && String::from_utf8_lossy(&out.stderr).contains("InvalidDirective")
            })
            || std::fs::remove_file(path).is_err()
            || !reload().is_ok_and(|out| out.status.success())
        {
            return fail(
                "config-race",
                "expected invalid reload refusal followed by clean reload",
            );
        }
        println!("RYNIT_REEXEC_CONFIG_PRESERVED invalid_rejected=1 reload_ok=1");
    }
    let after = match process_starttime(1) {
        Ok(starttime) => starttime,
        Err(error) => return fail("after", &error.to_string()),
    };
    if before != after {
        return fail("pid", "PID 1 start time changed across re-execution");
    }
    if let Some((filled, configured_limit, original_size, restored_size)) = full_run_restored {
        println!(
            "RYNIT_REEXEC_FULL_RUN_RECOVERED filled_bytes={filled} configured_limit_bytes={configured_limit} original_size_bytes={original_size} restored_size_bytes={restored_size}"
        );
    }
    if !std::path::Path::new("/run/rynit-reexec-start-pre-once").is_dir()
        || !std::path::Path::new("/run/rynit-reexec-start-post-once").is_dir()
    {
        return fail("hook-after", "completed start-hook state was not retained");
    }
    let timer_remaining_after_ms = if let Some(remaining_before) = timer_remaining_before_ms {
        let remaining_after = match activation_timer_remaining_ms("reexec-live-timer.timer") {
            Ok(remaining) => remaining,
            Err(error) => return fail("timer-after", &error),
        };
        let handoff_elapsed_ms = timer_before_reexec.elapsed().as_millis() as u64;
        let expected_after = remaining_before.saturating_sub(handoff_elapsed_ms);
        if remaining_after.abs_diff(expected_after) > 100 {
            return fail(
                "timer-deadline",
                &format!(
                    "timer deadline changed across re-exec: before={remaining_before} ms after={remaining_after} ms elapsed={handoff_elapsed_ms} ms"
                ),
            );
        }
        Some((remaining_before, remaining_after, handoff_elapsed_ms))
    } else {
        None
    };
    let service_pid_after = match service_main_pid("reexec-live.service") {
        Ok(pid) => pid,
        Err(error) => return fail("service-after", &error),
    };
    let service_starttime_after = match process_starttime(service_pid_after) {
        Ok(starttime) => starttime,
        Err(error) => return fail("service-after", &error.to_string()),
    };
    if service_pid_before != service_pid_after
        || service_starttime_before != service_starttime_after
    {
        return fail(
            "service-pid",
            "foreground service identity changed across re-execution",
        );
    }
    let secondary_after = if let Some((pid_before, starttime_before)) = secondary_before {
        let pid_after = match service_main_pid("reexec-live-simple.service") {
            Ok(pid) => pid,
            Err(error) => return fail("secondary-service-after", &error),
        };
        let starttime_after = match process_starttime(pid_after) {
            Ok(starttime) => starttime,
            Err(error) => return fail("secondary-service-after", &error.to_string()),
        };
        if pid_before != pid_after || starttime_before != starttime_after {
            return fail(
                "secondary-service-pid",
                "foreground simple service identity changed across re-execution",
            );
        }
        Some((pid_before, pid_after, starttime_before, starttime_after))
    } else {
        None
    };
    let notify_after = if let Some((pid_before, starttime_before)) = notify_before {
        let pid_after = match service_main_pid("reexec-live-notify.service") {
            Ok(pid) => pid,
            Err(error) => return fail("notify-service-after", &error),
        };
        let starttime_after = match process_starttime(pid_after) {
            Ok(starttime) => starttime,
            Err(error) => return fail("notify-service-after", &error.to_string()),
        };
        if pid_before != pid_after || starttime_before != starttime_after {
            return fail(
                "notify-service-pid",
                "notification service identity changed across re-execution",
            );
        }
        Some((pid_before, pid_after, starttime_before, starttime_after))
    } else {
        None
    };
    let forking_after = if let Some((pid_before, starttime_before)) = forking_before {
        let pid_after = match service_main_pid("reexec-live-forking.service") {
            Ok(pid) => pid,
            Err(error) => return fail("forking-service-after", &error),
        };
        let starttime_after = match process_starttime(pid_after) {
            Ok(starttime) => starttime,
            Err(error) => return fail("forking-service-after", &error.to_string()),
        };
        if pid_before != pid_after || starttime_before != starttime_after {
            return fail(
                "forking-service-pid",
                "adopted forking service identity changed across re-execution",
            );
        }
        Some((pid_before, pid_after, starttime_before, starttime_after))
    } else {
        None
    };
    if let Err(error) = signal_vm_reexec_service(service_pid_after) {
        return fail("service-log-signal", &error.to_string());
    }
    let service_log_after_count =
        match wait_for_service_log("reexec-live.service", "RYNIT_LIVE_LOG_AFTER") {
            Ok(count) => count,
            Err(error) => return fail("service-log-after", &error),
        };
    if service_log_after_count != 1 {
        return fail("service-log-after", "service log marker was duplicated");
    }
    let secondary_log_after_count = if let Some((pid_before, _, _, _)) = secondary_after {
        if let Err(error) = signal_vm_reexec_service(pid_before) {
            return fail("secondary-service-log-signal", &error.to_string());
        }
        let count =
            match wait_for_service_log("reexec-live-simple.service", "RYNIT_MULTI_LOG_AFTER") {
                Ok(count) if count == 1 => count,
                Ok(_) => {
                    return fail(
                        "secondary-service-log-after",
                        "simple service log marker was duplicated",
                    );
                }
                Err(error) => return fail("secondary-service-log-after", &error),
            };
        Some(count)
    } else {
        None
    };
    let notify_event_count_before_signal = if notify_after.is_some() {
        match service_log_count("reexec-live-notify.service", "RYNIT_NOTIFY_EVENT_RECEIVED") {
            Ok(count) => Some(count),
            Err(error) => return fail("notify-event-before-signal", &error),
        }
    } else {
        None
    };
    let notify_log_after_count = if let Some((pid, _, _, _)) = notify_after {
        if let Err(error) = signal_vm_reexec_service(pid) {
            return fail("notify-service-signal", &error.to_string());
        }
        match wait_for_service_log("reexec-live-notify.service", "RYNIT_NOTIFY_LOG_AFTER") {
            Ok(count) if count == 1 => Some(count),
            Ok(_) => return fail("notify-service-log-after", "marker was duplicated"),
            Err(error) => return fail("notify-service-log-after", &error),
        }
    } else {
        None
    };
    let notify_event_count = if let Some(count_before) = notify_event_count_before_signal {
        let Some(minimum_count) = count_before.checked_add(1) else {
            return fail(
                "notify-event-after",
                "manager event marker count overflowed",
            );
        };
        match wait_for_service_log_count(
            "reexec-live-notify.service",
            "RYNIT_NOTIFY_EVENT_RECEIVED",
            minimum_count,
        ) {
            Ok(count_after) => Some(count_after - count_before),
            Err(error) => return fail("notify-event-after", &error),
        }
    } else {
        None
    };
    let notify_watchdog_expired = if notify_after.is_some() {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let failed = match Command::new("/usr/bin/rynctl")
                .args(["--quiet", "is-failed", "reexec-live-notify.service"])
                .output()
            {
                Ok(output) => output,
                Err(error) => return fail("watchdog-status", &error.to_string()),
            };
            if failed.status.success() {
                let status = match Command::new("/usr/bin/rynctl")
                    .args(["show", "reexec-live-notify.service"])
                    .output()
                {
                    Ok(output) => output,
                    Err(error) => return fail("watchdog-status", &error.to_string()),
                };
                let body = String::from_utf8_lossy(&status.stdout);
                if status.status.success()
                    && body.lines().any(|line| line == "Result=watchdog timed out")
                {
                    break Some(1);
                }
                return fail(
                    "watchdog-status",
                    "notify service failed for an unexpected reason",
                );
            }
            if Instant::now() >= deadline {
                return fail(
                    "watchdog-expiry",
                    "restored notify watchdog deadline did not expire",
                );
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    } else {
        None
    };
    let timer_fired = if timer_remaining_after_ms.is_some() {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if std::path::Path::new("/run/rynit-reexec-timer-fired").is_dir() {
                let status = match Command::new("/usr/bin/rynctl")
                    .args(["show", "reexec-live-timer.service"])
                    .output()
                {
                    Ok(output) if output.status.success() => output,
                    Ok(output) => {
                        return fail(
                            "timer-service-status",
                            &String::from_utf8_lossy(&output.stderr),
                        );
                    }
                    Err(error) => return fail("timer-service-status", &error.to_string()),
                };
                let body = String::from_utf8_lossy(&status.stdout);
                if body.lines().any(|line| line == "Result=") {
                    // The fixture is Type=oneshot without RemainAfterExit;
                    // successful completion is inactive, not is-active.
                    break Some(1);
                }
            }
            if Instant::now() >= deadline {
                return fail(
                    "timer-expiry",
                    "timer activation did not run its one-shot service after re-exec",
                );
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    } else {
        None
    };
    if !notify_service {
        let active = match Command::new("/usr/bin/rynctl")
            .args(["is-active", target])
            .output()
        {
            Ok(output) => output,
            Err(error) => return fail("restore", &error.to_string()),
        };
        if !active.status.success() {
            return fail("restore", "restored target is not active");
        }
    }

    if expect_restore_failure {
        if service_log_before_count != 1 {
            return fail(
                "rollback-log-before",
                "service did not emit exactly one pre-re-exec marker",
            );
        }
        let service_state = match Command::new("/usr/bin/rynctl")
            .args(["show", "reexec-live.service"])
            .output()
        {
            Ok(output) if output.status.success() => {
                String::from_utf8_lossy(&output.stdout).into_owned()
            }
            Ok(output) => {
                return fail(
                    "rollback-service-status",
                    &String::from_utf8_lossy(&output.stderr),
                );
            }
            Err(error) => return fail("rollback-service-status", &error.to_string()),
        };
        let target_active = Command::new("/usr/bin/rynctl")
            .args(["--quiet", "is-active", target])
            .status()
            .is_ok_and(|status| status.success());
        if !service_state
            .lines()
            .any(|line| line == "ActiveState=active")
            || !service_state
                .lines()
                .any(|line| line == format!("MainPID={service_pid_after}"))
            || !service_state.lines().any(|line| line == "NRestarts=0")
            || !target_active
        {
            return fail(
                "rollback-state",
                &format!(
                    "service or required target did not retain its live state: {service_state}"
                ),
            );
        }
        println!(
            "RYNIT_REEXEC_ROLLBACK_STATE service_active=1 main_pid_same=1 restarts_zero=1 target_active=1 start_hooks_once=1 manager_responsive=1"
        );
        println!(
            "RYNIT_REEXEC_ROLLBACK_RECOVERED pid1_starttime_before={before} pid1_starttime_after={after} service_pid_before={service_pid_before} service_pid_after={service_pid_after} service_starttime_before={service_starttime_before} service_starttime_after={service_starttime_after} service_log_after_count={service_log_after_count} rollback=1"
        );
    } else if expect_exec_failure {
        println!(
            "RYNIT_REEXEC_FAILURE_RECOVERED pid1_starttime_before={before} pid1_starttime_after={after} service_pid_before={service_pid_before} service_pid_after={service_pid_after} service_starttime_before={service_starttime_before} service_starttime_after={service_starttime_after} service_log_after_count={service_log_after_count} refusal=1"
        );
        println!("RYNIT_REEXEC_FAILURE_TEST_COMPLETE");
    } else {
        println!(
            "RYNIT_REEXEC_SUCCESS pid1=1 starttime_before={before} starttime_after={after} service_pid_before={service_pid_before} service_pid_after={service_pid_after} service_starttime_before={service_starttime_before} service_starttime_after={service_starttime_after} service_log_after_count={service_log_after_count}"
        );
    }
    if !expect_exec_failure {
        if let (Some((pid_before, pid_after, start_before, start_after)), Some(log_count)) =
            (secondary_after, secondary_log_after_count)
        {
            println!(
                "RYNIT_REEXEC_MULTI_SUCCESS simple_pid_before={pid_before} simple_pid_after={pid_after} simple_starttime_before={start_before} simple_starttime_after={start_after} simple_log_after_count={log_count}"
            );
        }
        if let (
            Some((pid_before, pid_after, start_before, start_after)),
            Some(service_log_count),
            Some(event_count),
            Some(watchdog_expired),
        ) = (
            notify_after,
            notify_log_after_count,
            notify_event_count,
            notify_watchdog_expired,
        ) {
            println!(
                "RYNIT_REEXEC_NOTIFY_SUCCESS notify_pid_before={pid_before} notify_pid_after={pid_after} notify_starttime_before={start_before} notify_starttime_after={start_after} notify_service_log_after_count={service_log_count} notify_event_after_count={event_count} notify_watchdog_expired={watchdog_expired}"
            );
        }
        if let (Some((before, after, elapsed)), Some(fired)) =
            (timer_remaining_after_ms, timer_fired)
        {
            println!(
                "RYNIT_REEXEC_TIMER_SUCCESS timer_remaining_before_ms={before} timer_remaining_after_ms={after} handoff_elapsed_ms={elapsed} timer_fired={fired}"
            );
        }
        if let Some((pid_before, pid_after, start_before, start_after)) = forking_after {
            println!(
                "RYNIT_REEXEC_FORKING_SUCCESS forking_pid_before={pid_before} forking_pid_after={pid_after} forking_starttime_before={start_before} forking_starttime_after={start_after}"
            );
        }
        if expect_restore_failure {
            println!("RYNIT_REEXEC_ROLLBACK_TEST_COMPLETE");
        } else {
            println!("RYNIT_REEXEC_TEST_COMPLETE");
        }
    }
    match Command::new("/usr/bin/rynctl").arg("poweroff").status() {
        Ok(status) if status.success() => 0,
        Ok(status) => fail("poweroff", &status.to_string()),
        Err(error) => fail("poweroff", &error.to_string()),
    }
}

#[cfg(feature = "vm-reexec-test")]
fn vm_reexec_failure_requested() -> bool {
    std::fs::read_to_string("/proc/cmdline").is_ok_and(|cmdline| {
        cmdline
            .split_ascii_whitespace()
            .any(|argument| argument == "rynit.vm-reexec-fail-exec=1")
    })
}

#[cfg(feature = "vm-reexec-test")]
fn vm_reexec_restore_failure_requested() -> bool {
    std::fs::read_to_string("/proc/cmdline").is_ok_and(|cmdline| {
        cmdline
            .split_ascii_whitespace()
            .any(|argument| argument == "rynit.vm-reexec-fail-restore=1")
    })
}

#[cfg(feature = "vm-reexec-test")]
fn vm_reexec_handoff_fault_requested(cmdline: &str) -> Option<&'static str> {
    if !cmdline
        .split_ascii_whitespace()
        .any(|argument| argument == "rynit.vm-reexec-test=1")
        || std::fs::read_to_string("/sys/class/dmi/id/product_name")
            .ok()?
            .trim()
            != "RynitLab"
    {
        return None;
    }
    cmdline
        .split_ascii_whitespace()
        .find_map(|argument| match argument {
            "rynit.vm-reexec-handoff-fault=manifest" => Some("manifest"),
            "rynit.vm-reexec-handoff-fault=version" => Some("version"),
            _ => None,
        })
}

#[cfg(feature = "vm-reexec-test")]
fn process_starttime(pid: u32) -> io::Result<u64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat"))?;
    let command_end = stat
        .rfind(')')
        .ok_or_else(|| io::Error::other("PID 1 stat has no command terminator"))?;
    stat[command_end + 1..]
        .split_ascii_whitespace()
        .nth(19)
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| io::Error::other("PID 1 stat has no start time"))
}

#[cfg(feature = "vm-reexec-test")]
fn service_main_pid(unit: &str) -> Result<u32, String> {
    let output = Command::new("/usr/bin/rynctl")
        .args(["show", "--json", unit])
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    let body = std::str::from_utf8(&output.stdout).map_err(|error| error.to_string())?;
    let pid = body
        .split_once("\"MainPID\":")
        .and_then(|(_, value)| {
            value
                .split(|character: char| !character.is_ascii_digit())
                .next()
        })
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|pid| *pid > 1)
        .ok_or_else(|| format!("live service did not report a main PID: {body}"))?;
    Ok(pid)
}

#[cfg(feature = "vm-reexec-test")]
fn signal_vm_reexec_service(pid: u32) -> io::Result<()> {
    let raw_pid = i32::try_from(pid).map_err(io::Error::other)?;
    let pid = rustix::process::Pid::from_raw(raw_pid)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "service PID is invalid"))?;
    let signal = rustix::process::Signal::USR1;
    if let Ok(pidfd) = rustix::process::pidfd_open(pid, rustix::process::PidfdFlags::empty()) {
        rustix::process::pidfd_send_signal(&pidfd, signal).map_err(io::Error::from)
    } else {
        rustix::process::kill_process(pid, signal).map_err(io::Error::from)
    }
}

#[cfg(feature = "vm-reexec-test")]
fn activation_timer_remaining_ms(unit: &str) -> Result<u64, String> {
    let output = Command::new("/usr/bin/rynctl")
        .arg("list-timers")
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    let body = std::str::from_utf8(&output.stdout).map_err(|error| error.to_string())?;
    parse_activation_timer_remaining_ms(body, unit)
}

#[cfg(feature = "vm-reexec-test")]
fn parse_activation_timer_remaining_ms(body: &str, unit: &str) -> Result<u64, String> {
    let line = body
        .lines()
        .find(|line| line.split_whitespace().next() == Some(unit))
        .ok_or_else(|| format!("timer {unit} is missing from list-timers: {body}"))?;
    let mut fields = line.split_whitespace();
    let _unit = fields.next();
    let state = fields.next();
    if state != Some("active") {
        return Err(format!("timer {unit} is not active in list-timers: {line}"));
    }
    fields
        .next()
        .and_then(|remaining| remaining.strip_suffix("ms"))
        .and_then(|remaining| remaining.parse::<u64>().ok())
        .ok_or_else(|| format!("timer {unit} has no numeric deadline: {line}"))
}

#[cfg(feature = "vm-reexec-test")]
fn service_log_count(unit: &str, marker: &str) -> Result<usize, String> {
    let output = Command::new("/usr/bin/rynlog")
        .args(["-b", "-u", unit, "--json"])
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .matches(marker)
        .count())
}

#[cfg(feature = "vm-reexec-test")]
fn wait_for_service_log_count(
    unit: &str,
    marker: &str,
    minimum_count: usize,
) -> Result<usize, String> {
    use std::time::Duration;

    for _ in 0..200 {
        let count = service_log_count(unit, marker)?;
        if count >= minimum_count {
            return Ok(count);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Err(format!(
        "service log marker {marker} count did not reach {minimum_count}"
    ))
}

#[cfg(feature = "vm-reexec-test")]
fn wait_for_service_log(unit: &str, marker: &str) -> Result<usize, String> {
    wait_for_service_log_count(unit, marker, 1)
}

#[cfg(feature = "vm-reexec-test")]
fn verify_vm_reexec_child_exit(
    pid1_starttime: u64,
    service_pid: u32,
    service_starttime: u64,
    cgroup: &std::path::Path,
) -> Result<(), String> {
    use std::time::{Duration, Instant};

    let after = process_starttime(1).map_err(|error| error.to_string())?;
    if after != pid1_starttime {
        return Err("PID 1 identity changed while the previous image recovered".into());
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let failed = Command::new("/usr/bin/rynctl")
            .args(["--quiet", "is-failed", "reexec-live.service"])
            .output()
            .map_err(|error| error.to_string())?;
        if failed.status.success() {
            let status = Command::new("/usr/bin/rynctl")
                .args(["show", "reexec-live.service"])
                .output()
                .map_err(|error| error.to_string())?;
            if !status.status.success() {
                return Err(String::from_utf8_lossy(&status.stderr).trim().to_owned());
            }
            let status = String::from_utf8_lossy(&status.stdout);
            let unit_failed = status.lines().any(|line| line == "ActiveState=failed");
            let main_pid_zero = status.lines().any(|line| line == "MainPID=0");
            let restarts_zero = status.lines().any(|line| line == "NRestarts=0");
            let target_failed = Command::new("/usr/bin/rynctl")
                .args(["--quiet", "is-failed", "reexec-live.target"])
                .status()
                .is_ok_and(|status| status.success());
            let target_active = Command::new("/usr/bin/rynctl")
                .args(["--quiet", "is-active", "reexec-live.target"])
                .status()
                .is_ok_and(|status| status.success());
            let process_gone = match process_starttime(service_pid) {
                Ok(starttime) => starttime != service_starttime,
                Err(error) if error.kind() == io::ErrorKind::NotFound => true,
                Err(error) => return Err(error.to_string()),
            };
            let group_empty = service_cgroup_empty(cgroup).map_err(|error| error.to_string())?;
            let logs = Command::new("/usr/bin/rynlog")
                .args(["-b", "-u", "reexec-live.service", "--json"])
                .output()
                .map_err(|error| error.to_string())?;
            if !logs.status.success() {
                return Err(String::from_utf8_lossy(&logs.stderr).trim().to_owned());
            }
            let logs = String::from_utf8_lossy(&logs.stdout);
            let before_count = logs.matches("RYNIT_LIVE_LOG_BEFORE").count();
            let after_count = logs.matches("RYNIT_LIVE_LOG_AFTER").count();
            let last_state = format!(
                "unit_failed={unit_failed} main_pid_zero={main_pid_zero} target_failed={target_failed} target_active={target_active} process_gone={process_gone} service_group_empty={group_empty} restarts_zero={restarts_zero} log_before_count={before_count} log_after_count={after_count}"
            );
            if unit_failed
                && main_pid_zero
                && restarts_zero
                && target_failed
                && !target_active
                && process_gone
                && group_empty
                && before_count == 1
                && after_count == 0
            {
                println!(
                    "RYNIT_REEXEC_CHILD_EXIT_RECOVERED pid1_same=1 unit_failed=1 main_pid_zero=1 target_failed=1 target_active=0 process_gone=1 service_group_empty=1 restarts_zero=1 log_before_count={before_count} log_after_count={after_count} manager_responsive=1 refusal=1"
                );
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "old manager did not report a clean failed-service state after rollback ({last_state})"
                ));
            }
        } else {
            if Instant::now() >= deadline {
                return Err(format!(
                    "old manager did not report a clean failed-service state after rollback (is-failed returned {})",
                    failed.status
                ));
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(feature = "vm-reexec-test")]
fn service_cgroup_path(unit: &str) -> Result<PathBuf, String> {
    let output = Command::new("/usr/bin/rynctl")
        .args(["show", unit])
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    let body = String::from_utf8_lossy(&output.stdout);
    let path = body
        .lines()
        .find_map(|line| line.strip_prefix("ControlGroup="))
        .filter(|path| path.starts_with("/sys/fs/cgroup/rynit/"))
        .ok_or_else(|| format!("service cgroup path is missing or outside Rynit: {body}"))?;
    Ok(PathBuf::from(path))
}

#[cfg(feature = "vm-reexec-test")]
fn service_cgroup_empty(path: &std::path::Path) -> io::Result<bool> {
    if !path.exists() {
        return Ok(true);
    }
    let events = match std::fs::read_to_string(path.join("cgroup.events")) {
        Ok(events) => events,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(true),
        Err(error) => return Err(error),
    };
    Ok(events.lines().any(|line| line == "populated 0"))
}

fn options(started: Instant) -> io::Result<Option<Options>> {
    let mut user = false;
    let mut config = Vec::new();
    let mut target = None;
    let cpus = std::thread::available_parallelism().map_or(1, usize::from);
    let mut jobs = JobLimit::default();
    let mut storage_jobs = None;
    let mut policy = Policy::Static;
    let mut concurrency = Concurrency::Static;
    let mut learn = false;
    let mut native_fstab = false;
    let mut native_crypttab = false;
    let mut compiled_graph = false;
    // Keep PID 1's event loop responsive when child pre-exec setup takes
    // longer than expected. A kernel command-line override can still request
    // the legacy synchronous launcher explicitly.
    let mut async_launch = true;
    let mut handoff_fd = None;
    let mut reexec_client_fd = None;
    let mut config_fd = None;
    let mut rollback_fd = None;
    let mut rollback_notice = false;
    #[cfg(feature = "vm-reexec-test")]
    let mut fail_restore = false;
    #[cfg(feature = "vm-reexec-test")]
    let mut test_corrupt_handoff_fd = None;
    #[cfg(not(feature = "vm-reexec-test"))]
    let fail_restore = false;
    let invalid = |message: String| io::Error::new(io::ErrorKind::InvalidInput, message);
    let mut args = std::env::args().skip(1);
    let pid_one = std::process::id() == 1;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" if !pid_one => {
                println!(
                    "Usage: rynit --user [--config DIRECTORY] [--target NAME.target] [--jobs N|logical|cores] [--storage-jobs N] [--schedule static|adaptive] [--concurrency static|adaptive] [--launch sync|async] [--learn]\nSystem mode starts as PID 1 via the kernel init= parameter."
                );
                return Ok(None);
            }
            "--version" if !pid_one => {
                println!("rynit {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            "--user" if !pid_one => user = true,
            "--learn" if !pid_one => learn = true,
            "--launch" if !pid_one => async_launch = parse_launch(args.next().as_deref())?,
            "--schedule" if !pid_one => {
                policy = args
                    .next()
                    .as_deref()
                    .and_then(Policy::parse)
                    .ok_or_else(|| invalid("--schedule requires static or adaptive".into()))?;
            }
            "--concurrency" if !pid_one => {
                concurrency = args
                    .next()
                    .as_deref()
                    .and_then(Concurrency::parse)
                    .ok_or_else(|| invalid("--concurrency requires static or adaptive".into()))?;
            }
            "--config" if !pid_one => config.push(
                args.next()
                    .map(PathBuf::from)
                    .ok_or_else(|| invalid("--config requires a directory".into()))?,
            ),
            "--target" if !pid_one => {
                target = Some(
                    args.next()
                        .ok_or_else(|| invalid("--target requires a unit name".into()))?,
                )
            }
            "--storage-jobs" if !pid_one => {
                storage_jobs = Some(parse_storage_jobs(args.next().as_deref())?);
            }
            "--jobs" if !pid_one => {
                jobs = args
                    .next()
                    .as_deref()
                    .and_then(JobLimit::parse)
                    .ok_or_else(|| {
                        invalid("--jobs requires a number from 1 to 64, logical, or cores".into())
                    })?
            }
            _ if pid_one && arg.starts_with("--rynit-handoff-fd=") => {
                handoff_fd = Some(parse_inherited_fd(&arg, "--rynit-handoff-fd=")?);
            }
            _ if pid_one && arg.starts_with("--rynit-reexec-client-fd=") => {
                reexec_client_fd = Some(parse_inherited_fd(&arg, "--rynit-reexec-client-fd=")?);
            }
            _ if pid_one && arg.starts_with("--rynit-config-fd=") => {
                config_fd = Some(parse_inherited_fd(&arg, "--rynit-config-fd=")?);
            }
            _ if pid_one && arg.starts_with("--rynit-rollback-fd=") => {
                rollback_fd = Some(parse_inherited_fd(&arg, "--rynit-rollback-fd=")?);
            }
            #[cfg(feature = "vm-reexec-test")]
            _ if pid_one && arg.starts_with("--rynit-test-corrupt-handoff-fd=") => {
                test_corrupt_handoff_fd = Some(parse_inherited_fd(
                    &arg,
                    "--rynit-test-corrupt-handoff-fd=",
                )?);
            }
            "--rynit-rollback-notice=1" if pid_one => rollback_notice = true,
            #[cfg(feature = "vm-reexec-test")]
            "--rynit-test-fail-restore=1" if pid_one => fail_restore = true,
            _ if pid_one => {}
            _ => return Err(invalid(format!("unknown option {arg}"))),
        }
    }
    #[cfg(feature = "vm-reexec-test")]
    if let Some(fd) = test_corrupt_handoff_fd {
        let original_handoff_fd = handoff_fd.ok_or_else(|| {
            invalid("test corruption descriptor requires an original handoff".into())
        })?;
        if fd == original_handoff_fd
            || Some(fd) == reexec_client_fd
            || Some(fd) == config_fd
            || Some(fd) == rollback_fd
            || Some(original_handoff_fd) == reexec_client_fd
            || Some(original_handoff_fd) == config_fd
            || Some(original_handoff_fd) == rollback_fd
        {
            return Err(invalid(
                "test handoff descriptors alias another inherited descriptor".into(),
            ));
        }
        // SAFETY: F_GETFD checks that the test-only inherited descriptor is live.
        let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
        if flags == -1 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the descriptor was checked open above; CLOEXEC prevents the
        // corrupt fixture from leaking into the previous manager's image.
        if unsafe { libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) } == -1 {
            return Err(io::Error::last_os_error());
        }
        handoff_fd = Some(fd);
    }
    if pid_one && let Ok(cmdline) = std::fs::read_to_string("/proc/cmdline") {
        for arg in cmdline.split_ascii_whitespace() {
            if arg == "rynit.learn=1" {
                learn = true;
            }
            if let Some(value) = arg.strip_prefix("rynit.launch=") {
                async_launch = parse_launch(Some(value))?;
            }
            if let Some(value) = arg.strip_prefix("rynit.fstab=") {
                native_fstab = match value {
                    "native" => true,
                    "legacy" => false,
                    _ => return Err(invalid(format!("unknown fstab mode {value}"))),
                };
            }
            if let Some(value) = arg.strip_prefix("rynit.crypttab=") {
                native_crypttab = match value {
                    "native" => true,
                    "off" => false,
                    _ => return Err(invalid(format!("unknown crypttab mode {value}"))),
                };
            }
            if let Some(value) = arg.strip_prefix("rynit.graph=") {
                compiled_graph = match value {
                    "compiled" => true,
                    "text" => false,
                    _ => return Err(invalid(format!("unknown graph mode {value}"))),
                };
            }
            if let Some(value) = arg.strip_prefix("rynit.schedule=") {
                if let Some(selected) = Policy::parse(value) {
                    policy = selected;
                } else {
                    eprintln!("rynit: unknown scheduling policy {value}");
                }
            }
            if let Some(value) = arg.strip_prefix("rynit.concurrency=") {
                if let Some(selected) = Concurrency::parse(value) {
                    concurrency = selected;
                } else {
                    eprintln!("rynit: unknown startup concurrency policy {value}");
                }
            }
            if let Some(value) = arg.strip_prefix("rynit.target=") {
                target = Some(value.into());
            }
            if let Some(value) = arg.strip_prefix("rynit.storage-jobs=") {
                storage_jobs = Some(parse_storage_jobs(Some(value))?);
            }
            if let Some(value) = arg.strip_prefix("rynit.jobs=") {
                if let Some(limit) = JobLimit::parse(value) {
                    jobs = limit;
                } else {
                    eprintln!("rynit: unknown startup job limit {value}");
                }
            }
        }
    }
    if config.is_empty() {
        config = if user {
            vec![manager::user_config()?]
        } else {
            rynit::config::system_dirs()
        };
    }
    if native_crypttab && !native_fstab {
        return Err(invalid(
            "native crypttab requires rynit.fstab=native".into(),
        ));
    }
    if handoff_fd.is_some() != config_fd.is_some()
        || handoff_fd.is_some() != reexec_client_fd.is_some()
    {
        return Err(invalid(
            "re-execution handoff requires both inherited descriptor arguments".into(),
        ));
    }
    if rollback_fd.is_some() && handoff_fd.is_none()
        || handoff_fd.is_some() && rollback_fd.is_none() && !rollback_notice
    {
        return Err(invalid(
            "re-execution rollback metadata does not match the handoff state".into(),
        ));
    }
    let config_fd = if let Some(fd) = config_fd {
        use std::os::fd::{FromRawFd, OwnedFd};
        if Some(fd) == handoff_fd || Some(fd) == reexec_client_fd || Some(fd) == rollback_fd || {
            // SAFETY: fd is an inherited raw descriptor number. F_GETFD
            // reads its flags and does not dereference the caller's memory.
            (unsafe { libc::fcntl(fd, libc::F_GETFD) }) < 0
        } {
            return Err(invalid("invalid inherited configuration slot".into()));
        }
        // SAFETY: PID 1 supplies a distinct sealed configuration slot in its
        // private exec arguments. No manager descriptor has been adopted yet.
        Some(unsafe { OwnedFd::from_raw_fd(fd) })
    } else {
        None
    };
    Ok(Some(Options {
        user,
        config,
        target,
        jobs,
        storage_jobs,
        cpus,
        policy,
        concurrency,
        learn,
        native_fstab,
        native_crypttab,
        compiled_graph,
        async_launch,
        handoff_fd,
        reexec_client_fd,
        config_fd,
        rollback_notice,
        fail_restore,
        started,
    }))
}

fn parse_inherited_fd(argument: &str, prefix: &str) -> io::Result<i32> {
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{prefix} requires an inherited descriptor number"),
        )
    };
    argument
        .strip_prefix(prefix)
        .and_then(|value| value.parse::<i32>().ok())
        .filter(|fd| *fd >= 3)
        .ok_or_else(invalid)
}

fn parse_launch(value: Option<&str>) -> io::Result<bool> {
    match value {
        Some("sync") => Ok(false),
        Some("async") => Ok(true),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "launch mode must be sync or async",
        )),
    }
}

fn parse_storage_jobs(value: Option<&str>) -> io::Result<usize> {
    value
        .and_then(|value| value.parse().ok())
        .filter(|count| (1..=64).contains(count))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "storage job limit must be 1–64",
            )
        })
}

#[cfg(test)]
mod panic_tests {
    use super::catch_manager_entry;

    #[test]
    fn pid1_entry_catches_panics_for_emergency_recovery() {
        assert!(catch_manager_entry(|| {}).is_ok());
        assert!(catch_manager_entry(|| panic!("injected PID 1 panic")).is_err());
    }
}

#[cfg(all(test, feature = "vm-reexec-test"))]
mod vm_reexec_test_parser_tests {
    use super::{parse_activation_timer_remaining_ms, run_tmpfs_stats, signal_vm_reexec_service};

    #[test]
    fn rejects_invalid_service_pid_before_signaling() {
        assert_eq!(
            signal_vm_reexec_service(0).unwrap_err().kind(),
            std::io::ErrorKind::InvalidInput
        );
        assert!(signal_vm_reexec_service(u32::MAX).is_err());
    }

    #[test]
    fn sends_usr1_to_an_existing_service_pid() {
        use std::os::unix::process::ExitStatusExt;

        let mut child = std::process::Command::new("/usr/bin/sleep")
            .arg("30")
            .spawn()
            .unwrap();
        if let Err(error) = signal_vm_reexec_service(child.id()) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("could not signal test service: {error}");
        }
        let status = child.wait().unwrap();
        assert_eq!(status.signal(), Some(libc::SIGUSR1));
    }

    #[test]
    fn tmpfs_statistics_report_bounded_usage_and_nonzero_block_size() {
        let (total_bytes, used_bytes, block_size) = run_tmpfs_stats().unwrap();
        assert!(total_bytes > 0);
        assert!(used_bytes <= total_bytes);
        assert!(block_size > 0);
    }

    #[test]
    fn parses_aligned_timer_listing_output() {
        let listing = concat!(
            "backup.timer                  active           125ms backup.service\n",
            "reexec-live-timer.timer      active          3841ms reexec-live-timer.service\n",
        );
        assert_eq!(
            parse_activation_timer_remaining_ms(listing, "reexec-live-timer.timer"),
            Ok(3841)
        );
    }

    #[test]
    fn rejects_missing_inactive_and_malformed_timer_rows() {
        assert!(parse_activation_timer_remaining_ms("", "missing.timer").is_err());
        assert!(
            parse_activation_timer_remaining_ms(
                "reexec-live-timer.timer inactive 3841ms reexec-live-timer.service\n",
                "reexec-live-timer.timer"
            )
            .is_err()
        );
        assert!(
            parse_activation_timer_remaining_ms(
                "reexec-live-timer.timer active 3s reexec-live-timer.service\n",
                "reexec-live-timer.timer"
            )
            .is_err()
        );
    }

    #[test]
    fn resizes_run_without_dropping_existing_tmpfs_options() {
        let original = [
            "rw".to_owned(),
            "nosuid".to_owned(),
            "nodev".to_owned(),
            "relatime".to_owned(),
            "size=50%".to_owned(),
            "mode=755".to_owned(),
        ];
        assert_eq!(
            super::run_tmpfs_options_with_size(&original, 32 * 1024 * 1024),
            [
                "rw",
                "nosuid",
                "nodev",
                "relatime",
                "mode=755",
                "size=33554432",
            ]
        );
    }
}
