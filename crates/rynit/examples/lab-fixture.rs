use std::os::fd::BorrowedFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static NOTIFY_REEXEC_SIGNAL: AtomicBool = AtomicBool::new(false);

extern "C" fn notify_reexec_signal(_: libc::c_int) {
    NOTIFY_REEXEC_SIGNAL.store(true, Ordering::Relaxed);
}

#[path = "fixture/forking.rs"]
mod forking;
#[path = "fixture/launch_gate.rs"]
mod launch_gate;
#[path = "fixture/namespace.rs"]
mod namespace;
#[path = "fixture/sd_listen.rs"]
mod sd_listen;
#[path = "fixture/sd_notify.rs"]
mod sd_notify;
#[path = "fixture/seccomp.rs"]
mod seccomp_fixture;
#[path = "fixture/socket.rs"]
mod socket;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    match std::env::args().nth(1).as_deref() {
        Some("launch-gate") => Ok(launch_gate::serve()?),
        Some("launch-gate-release") => Ok(launch_gate::release(
            &std::env::args().nth(2).unwrap_or_default(),
        )?),
        Some("namespace") => Ok(namespace::run(
            &std::env::args().nth(2).unwrap_or_default(),
        )?),
        Some("namespace-latency") => Ok(namespace::latency()?),
        Some("ready-only") => {
            let fd = std::env::var("RYNIT_NOTIFY_FD")?.parse()?;
            // SAFETY: the manager supplies the inherited service datagram fd.
            let fd = unsafe { BorrowedFd::borrow_raw(fd) };
            rustix::net::send(fd, b"READY=1", rustix::net::SendFlags::NOSIGNAL)?;
            Ok(())
        }
        Some("seccomp") => Ok(seccomp_fixture::run(
            &std::env::args().nth(2).unwrap_or_default(),
        )?),
        Some("recovery-marker") => {
            use std::io::Write;
            use std::os::fd::AsRawFd;
            let mut serial = std::fs::OpenOptions::new().write(true).open("/dev/ttyS0")?;
            serial.write_all(b"\nDINIT_RECOVERY_READY\n")?;
            loop {
                // SAFETY: serial owns an open descriptor for the guest's TTY.
                if unsafe { libc::tcdrain(serial.as_raw_fd()) } == 0 {
                    break;
                }
                let error = std::io::Error::last_os_error();
                if error.kind() != std::io::ErrorKind::Interrupted {
                    return Err(error.into());
                }
            }
            Ok(())
        }
        Some("notify") => {
            let fd = std::env::var("RYNIT_NOTIFY_FD")?.parse()?;
            // SAFETY: Rynit gave this fixture an open datagram descriptor and
            // leaves it owned by the fixture until process exit.
            let fd = unsafe { BorrowedFd::borrow_raw(fd) };
            rustix::net::send(fd, b"READY=1", rustix::net::SendFlags::NOSIGNAL)?;
            println!("fixture accepted readiness");
            loop {
                std::thread::sleep(Duration::from_millis(50));
                rustix::net::send(fd, b"WATCHDOG=1", rustix::net::SendFlags::NOSIGNAL)?;
            }
        }
        Some("notify-reexec") => {
            let fd = std::env::var("RYNIT_NOTIFY_FD")?.parse()?;
            // SAFETY: Rynit gives this fixture a live datagram descriptor and
            // retains the peer while the service is active.
            let fd = unsafe { BorrowedFd::borrow_raw(fd) };
            // SAFETY: this handler only sets a lock-free atomic flag and does
            // no allocation, I/O, or calls into async-unsafe library code.
            if unsafe {
                libc::signal(
                    libc::SIGUSR1,
                    notify_reexec_signal as *const () as libc::sighandler_t,
                )
            } == libc::SIG_ERR
            {
                return Err(std::io::Error::last_os_error().into());
            }
            rustix::net::send(fd, b"READY=1", rustix::net::SendFlags::NOSIGNAL)?;
            println!("RYNIT_NOTIFY_LOG_BEFORE");
            let mut watchdog_enabled = true;
            let mut next_watchdog = Instant::now() + Duration::from_millis(500);
            loop {
                if NOTIFY_REEXEC_SIGNAL.swap(false, Ordering::Relaxed) {
                    rustix::net::send(fd, b"WATCHDOG=1", rustix::net::SendFlags::NOSIGNAL)?;
                    println!("RYNIT_NOTIFY_LOG_AFTER");
                    watchdog_enabled = false;
                }
                if watchdog_enabled && Instant::now() >= next_watchdog {
                    rustix::net::send(fd, b"WATCHDOG=1", rustix::net::SendFlags::NOSIGNAL)?;
                    next_watchdog = Instant::now() + Duration::from_millis(500);
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        Some("notify-stall") | Some("notify-recover") => {
            let recover = std::env::args().nth(1).as_deref() == Some("notify-recover");
            let fd = std::env::var("RYNIT_NOTIFY_FD")?.parse()?;
            // SAFETY: the manager passes an open datagram descriptor to this
            // fixture and it remains owned by the process until exit.
            let fd = unsafe { BorrowedFd::borrow_raw(fd) };
            let resumed = recover && std::fs::read("/run/rynit-watchdog-recovered").is_ok();
            if recover && !resumed {
                std::fs::write("/run/rynit-watchdog-recovered", b"restart")?;
            }
            rustix::net::send(fd, b"READY=1", rustix::net::SendFlags::NOSIGNAL)?;
            println!("watchdog fixture ready resumed={resumed}");
            if resumed {
                loop {
                    std::thread::sleep(Duration::from_millis(50));
                    rustix::net::send(fd, b"WATCHDOG=1", rustix::net::SendFlags::NOSIGNAL)?;
                }
            }
            loop {
                std::thread::park();
            }
        }
        Some("log-burst") => {
            let payload = "r".repeat(580);
            for n in 0..24 {
                println!("rynit-archive-burst-{n:02} {payload}");
            }
            eprintln!("rynit-archive-error");
            Ok(())
        }
        Some("syslog-receiver") => {
            let socket = std::os::unix::net::UnixDatagram::bind("/run/rynit-lab-syslog")?;
            let mut packet = [0u8; 2048];
            loop {
                let len = socket.recv(&mut packet)?;
                if packet[..len].ends_with(b"rynit-follow-event") {
                    std::fs::write("/run/rynit-lab-syslog-packet", &packet[..len])?;
                    break;
                }
            }
            // Keep the socket open without draining its queue.
            loop {
                std::thread::park();
            }
        }
        Some("idle") => loop {
            std::thread::park();
        },
        Some("orphan-parent") => {
            use std::os::unix::process::CommandExt;
            let mut command = std::process::Command::new(std::env::current_exe()?);
            command.arg("orphan-child");
            // SAFETY: no allocation or locking is done in the post-fork hook.
            unsafe {
                command.pre_exec(|| {
                    if libc::setsid() < 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
            let _child = command.spawn()?;
            let deadline = std::time::Instant::now() + Duration::from_secs(3);
            while !std::path::Path::new("/run/rynit-orphan-child").exists() {
                if std::time::Instant::now() >= deadline {
                    return Err("orphan child did not initialize".into());
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(())
        }
        Some("orphan-child") => {
            std::fs::write(
                "/sys/fs/cgroup/cgroup.procs",
                format!("{}\n", std::process::id()),
            )?;
            std::fs::write("/run/rynit-orphan-child", std::process::id().to_string())?;
            while !std::path::Path::new("/run/rynit-orphan-release").exists() {
                std::thread::sleep(Duration::from_millis(10));
            }
            std::fs::write("/run/rynit-orphan-exited", b"clean exit")?;
            Ok(())
        }
        Some("tree-child") => {
            // SAFETY: this fixture runs only in its own process. SIG_IGN is a
            // valid signal disposition and requires no captured state.
            if unsafe { libc::signal(libc::SIGTERM, libc::SIG_IGN) } == libc::SIG_ERR {
                return Err(std::io::Error::last_os_error().into());
            }
            std::fs::write("/run/rynit-tree-child", std::process::id().to_string())?;
            loop {
                std::thread::park();
            }
        }
        Some("tree-parent") => {
            use std::os::unix::process::CommandExt;
            let mut command = std::process::Command::new(std::env::current_exe()?);
            command.arg("tree-child");
            // SAFETY: setsid is async-signal-safe and affects only the child
            // between fork and exec. No locks or allocations are used here.
            unsafe {
                command.pre_exec(|| {
                    if libc::setsid() < 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
            let mut child = command.spawn()?;
            let deadline = std::time::Instant::now() + Duration::from_secs(3);
            while !std::path::Path::new("/run/rynit-tree-child").exists() {
                if child.try_wait()?.is_some() || std::time::Instant::now() >= deadline {
                    return Err("detached child did not initialize".into());
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            let fd = std::env::var("RYNIT_NOTIFY_FD")?.parse()?;
            // SAFETY: the manager passes an open datagram descriptor and the
            // fixture retains it until process exit.
            let fd = unsafe { BorrowedFd::borrow_raw(fd) };
            rustix::net::send(fd, b"READY=1", rustix::net::SendFlags::NOSIGNAL)?;
            loop {
                std::thread::park();
            }
        }
        Some("task-limit") => {
            let mut tasks = Vec::new();
            for _ in 0..32 {
                match std::thread::Builder::new().spawn(|| {
                    loop {
                        std::thread::park()
                    }
                }) {
                    Ok(task) => tasks.push(task),
                    Err(error) if error.raw_os_error() == Some(libc::EAGAIN) => break,
                    Err(error) => return Err(error.into()),
                }
            }
            if tasks.len() != 7 {
                return Err(format!("expected seven extra tasks, got {}", tasks.len()).into());
            }
            let fd = std::env::var("RYNIT_NOTIFY_FD")?.parse()?;
            // SAFETY: the manager provides this open datagram descriptor and
            // the fixture retains it for the lifetime of the process.
            let fd = unsafe { BorrowedFd::borrow_raw(fd) };
            rustix::net::send(fd, b"READY=1", rustix::net::SendFlags::NOSIGNAL)?;
            loop {
                std::thread::park();
            }
        }
        Some("supplementary-groups") => {
            if std::fs::read_to_string("/run/rynit-group-allowed")? != "allowed" {
                return Err("unexpected group-readable file content".into());
            }
            match std::fs::read("/run/rynit-group-denied") {
                Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => (),
                _ => return Err("unauthorized group access was not denied".into()),
            }
            // SAFETY: getgroups writes at most `group_count` gid_t values to
            // the initialized, writable vector. A zero count permits a null
            // pointer, and the second call is checked for a changed count.
            let group_count = unsafe { libc::getgroups(0, std::ptr::null_mut()) };
            if group_count < 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            let mut groups = vec![0 as libc::gid_t; group_count as usize];
            // SAFETY: the vector is writable for exactly `group_count` gids.
            // If the supplementary group list grew after the first query,
            // Linux returns EINVAL instead of writing beyond this buffer.
            let actual_count = unsafe { libc::getgroups(group_count, groups.as_mut_ptr()) };
            if actual_count < 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            if actual_count != group_count {
                return Err(format!(
                    "supplementary group count changed from {group_count} to {actual_count}"
                )
                .into());
            }
            groups.sort_unstable();
            std::fs::write("/run/rynit-group-actual", format!("{groups:?}"))?;
            if groups != [12345, 23456, 65534] {
                return Err(format!("unexpected supplementary groups: {groups:?}").into());
            }
            println!("RYNIT_SUPPLEMENTARY_GROUPS_VERIFIED gids=12345,23456,65534");
            let fd = std::env::var("RYNIT_NOTIFY_FD")?.parse()?;
            // SAFETY: Rynit passes an open notification descriptor to this process.
            let fd = unsafe { BorrowedFd::borrow_raw(fd) };
            rustix::net::send(fd, b"READY=1", rustix::net::SendFlags::NOSIGNAL)?;
            loop {
                std::thread::park();
            }
        }
        Some("shutdown-timeout-hold") => {
            // SAFETY: setting this process's SIGTERM disposition to SIG_IGN is
            // valid; the process has no other threads or signal handlers.
            if unsafe { libc::signal(libc::SIGTERM, libc::SIG_IGN) } == libc::SIG_ERR {
                return Err(std::io::Error::last_os_error().into());
            }
            let fd = std::env::var("RYNIT_NOTIFY_FD")?.parse()?;
            // SAFETY: Rynit passes an open notification descriptor to this process.
            let fd = unsafe { BorrowedFd::borrow_raw(fd) };
            rustix::net::send(fd, b"READY=1", rustix::net::SendFlags::NOSIGNAL)?;
            loop {
                // SAFETY: pause blocks until a signal; SIGTERM is ignored and
                // the VM test forces PID 1 to terminate this process at timeout.
                unsafe { libc::pause() };
            }
        }
        Some("memory-consumer") => {
            let mut data = vec![0u8; 96 * 1024 * 1024];
            for byte in data.iter_mut().step_by(4096) {
                *byte = 1;
            }
            std::hint::black_box(&data);
            Err("memory consumer unexpectedly survived its limit".into())
        }
        Some("memory-pressure") => {
            use std::io::Read;
            use std::os::unix::process::ExitStatusExt;
            let fd = std::env::var("RYNIT_NOTIFY_FD")?.parse()?;
            // SAFETY: the manager passes an open datagram descriptor to this process.
            let fd = unsafe { BorrowedFd::borrow_raw(fd) };
            rustix::net::send(fd, b"READY=1", rustix::net::SendFlags::NOSIGNAL)?;
            let mut byte = [0u8; 1];
            std::fs::File::open("/run/rynit-memory-trigger")?.read_exact(&mut byte)?;
            let status = std::process::Command::new(std::env::current_exe()?)
                .arg("memory-consumer")
                .status()?;
            if status.signal() != Some(libc::SIGKILL) {
                return Err(format!("expected cgroup OOM SIGKILL, got {status}").into());
            }
            std::fs::write("/run/rynit-memory-oom-verified", b"verified")?;
            loop {
                std::thread::park();
            }
        }
        Some("resource-limit") => {
            let mut files = Vec::new();
            loop {
                match std::fs::File::open("/dev/null") {
                    Ok(file) => files.push(file),
                    Err(error) if error.raw_os_error() == Some(libc::EMFILE) => break,
                    Err(error) => return Err(error.into()),
                }
                if files.len() > 48 {
                    return Err("file descriptor limit was not enforced".into());
                }
            }
            drop(files);
            let fd = std::env::var("RYNIT_NOTIFY_FD")?.parse()?;
            // SAFETY: Rynit passes an open notification descriptor to this process.
            let fd = unsafe { BorrowedFd::borrow_raw(fd) };
            rustix::net::send(fd, b"READY=1", rustix::net::SendFlags::NOSIGNAL)?;
            loop {
                std::thread::park();
            }
        }
        Some("socket-serve") => socket::serve(),
        Some("socket-accept-queue-serve") => socket::serve_accept_queue_test(),
        Some("socket-reexec-desktop") => socket::reexec_desktop_test(),
        Some("socket-accept-queue-client") => {
            let mut args = std::env::args().skip(2);
            let reply = socket::accept_queue_test_client(
                &args.next().ok_or("missing socket path")?,
                &args.next().ok_or("missing request")?,
            )?;
            print!("{reply}");
            Ok(())
        }
        Some("socket-serve-systemd") => sd_listen::serve(),
        Some("socket-serve-native-notify") => sd_listen::serve_native(),
        Some("socket-activation-latency") => Ok(sd_listen::latency()?),
        Some("sd-notify") => sd_notify::run(&std::env::args().nth(2).unwrap_or_default()),
        Some("forking") => {
            let mut args = std::env::args().skip(2);
            let path = args.next().ok_or("missing PIDFile")?;
            let mode = args.next();
            forking::run(&path, mode.as_deref().unwrap_or("serve"))?;
            Ok(())
        }
        Some("socket-client") => {
            let mut args = std::env::args().skip(2);
            let reply = socket::client(
                &args.next().ok_or("missing transport")?,
                &args.next().ok_or("missing address")?,
            )?;
            println!("{reply}");
            Ok(())
        }
        Some("socket-echo-client") => {
            let mut args = std::env::args().skip(2);
            let address = args.next().ok_or("missing socket address")?;
            let payload = args.next().ok_or("missing payload")?;
            let reply = socket::echo_client(&address, payload.as_bytes())?;
            print!("{}", String::from_utf8(reply)?);
            Ok(())
        }
        Some("fail") => {
            eprintln!("fixture triggered a crash");
            std::process::exit(23);
        }
        Some("fail-if-run") => {
            eprintln!("dependency unexpectedly ran");
            std::process::exit(24);
        }
        _ => Err("unknown fixture operation".into()),
    }
}
