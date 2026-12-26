//! Paired microbenchmark of clone3(CLONE_PIDFD) versus fork()+pidfd_open().
//!
//! This is a benchmark helper, not part of the init or management binaries.

use std::env;
use std::fmt::Write as FmtWrite;
use std::io;
use std::io::Write as IoWrite;
use std::os::raw::{c_int, c_long};
use std::process;
use std::time::Instant;

const SYS_PIDFD_OPEN: c_long = 434;
const SYS_CLONE3: c_long = 435;
const CLONE_PIDFD: u64 = 0x0000_1000;

#[repr(C)]
#[derive(Default)]
struct CloneArgs {
    flags: u64,
    pidfd: u64,
    child_tid: u64,
    parent_tid: u64,
    exit_signal: u64,
    stack: u64,
    stack_size: u64,
    tls: u64,
    set_tid: u64,
    set_tid_size: u64,
    cgroup: u64,
}

unsafe extern "C" {
    fn syscall(number: c_long, ...) -> c_long;
    fn fork() -> c_int;
    fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
    fn close(fd: c_int) -> c_int;
    fn _exit(status: c_int) -> !;
}

#[derive(Clone, Copy)]
enum Mode {
    Clone3,
    ForkPidfdOpen,
}

fn wait_for_child(pid: c_int) -> io::Result<()> {
    let mut status = 0;
    loop {
        // SAFETY: `status` is writable and `pid` is the child returned by fork/clone3.
        let result = unsafe { waitpid(pid, &mut status, 0) };
        if result == pid {
            break;
        }
        if result < 0 {
            let error = io::Error::last_os_error();
            if error.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(error);
        }
        return Err(io::Error::other("waitpid returned an unexpected child"));
    }
    if status != 0 {
        return Err(io::Error::other(format!(
            "benchmark child status was {status}"
        )));
    }
    Ok(())
}

fn pidfd_for_child(mode: Mode) -> io::Result<(c_int, c_int)> {
    match mode {
        Mode::Clone3 => {
            let mut pidfd = -1;
            let mut args = CloneArgs {
                flags: CLONE_PIDFD,
                pidfd: (&mut pidfd as *mut c_int) as u64,
                exit_signal: 17, // SIGCHLD on x86_64 Linux.
                ..CloneArgs::default()
            };
            // SAFETY: `args` follows the x86_64 Linux clone_args ABI and remains
            // writable throughout the syscall. No shared VM/thread flags are set.
            let result = unsafe {
                syscall(
                    SYS_CLONE3,
                    &mut args as *mut CloneArgs,
                    std::mem::size_of::<CloneArgs>(),
                )
            };
            if result == 0 {
                // SAFETY: in the child, terminate without running Rust destructors
                // or touching state duplicated from the parent.
                unsafe { _exit(0) };
            }
            if result < 0 {
                return Err(io::Error::last_os_error());
            }
            let pid = result as c_int;
            if pidfd < 0 {
                let _ = wait_for_child(pid);
                return Err(io::Error::other(
                    "clone3 did not return its requested pidfd",
                ));
            }
            Ok((pid, pidfd))
        }
        Mode::ForkPidfdOpen => {
            // SAFETY: this benchmark is single-threaded; the child immediately
            // calls _exit and runs no inherited Rust or libc cleanup handlers.
            let pid = unsafe { fork() };
            if pid == 0 {
                // SAFETY: terminate only the forked child.
                unsafe { _exit(0) };
            }
            if pid < 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: pid is a live child that has not been reaped; the flags are zero.
            let pidfd = unsafe { syscall(SYS_PIDFD_OPEN, pid, 0) };
            if pidfd < 0 {
                let error = io::Error::last_os_error();
                let _ = wait_for_child(pid);
                return Err(error);
            }
            Ok((pid, pidfd as c_int))
        }
    }
}

fn spawn_and_reap(mode: Mode) -> io::Result<()> {
    let (pid, pidfd) = pidfd_for_child(mode)?;
    let waited = wait_for_child(pid);
    // SAFETY: pidfd is an owned descriptor returned by clone3 or pidfd_open.
    let closed = unsafe { close(pidfd) };
    waited?;
    if closed < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

fn batch(mode: Mode, iterations: usize) -> io::Result<u128> {
    let start = Instant::now();
    for _ in 0..iterations {
        spawn_and_reap(mode)?;
    }
    Ok(start.elapsed().as_nanos() / iterations as u128)
}

fn parse_arg(args: &[String], name: &str, default: usize) -> Result<usize, String> {
    let Some(index) = args.iter().position(|arg| arg == name) else {
        return Ok(default);
    };
    let value = args
        .get(index + 1)
        .ok_or_else(|| format!("missing value after {name}"))?;
    value
        .parse::<usize>()
        .ok()
        .filter(|value| *value > 0)
        .ok_or_else(|| format!("{name} must be a positive integer"))
}

fn run() -> io::Result<()> {
    if !cfg!(target_arch = "x86_64") || !cfg!(target_os = "linux") {
        return Err(io::Error::other("benchmark requires x86_64 Linux"));
    }
    let args = env::args().skip(1).collect::<Vec<_>>();
    let pairs = parse_arg(&args, "--pairs", 30).map_err(io::Error::other)?;
    let iterations = parse_arg(&args, "--iterations", 1000).map_err(io::Error::other)?;
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("Usage: clone3-primitive [--pairs N] [--iterations N]");
        return Ok(());
    }

    // Warm both paths before retaining samples.
    batch(Mode::Clone3, 100)?;
    batch(Mode::ForkPidfdOpen, 100)?;
    let mut output = String::with_capacity(pairs.saturating_mul(120).saturating_add(80));
    writeln!(
        &mut output,
        "RYNIT_CLONE3_BENCH_BEGIN pairs={pairs} iterations={iterations}"
    )
    .expect("writing to a String cannot fail");
    for pair in 1..=pairs {
        let clone_first = pair % 2 == 1;
        let (clone3, fork_pidfd_open) = if clone_first {
            let clone3 = batch(Mode::Clone3, iterations)?;
            let fork_pidfd_open = batch(Mode::ForkPidfdOpen, iterations)?;
            (clone3, fork_pidfd_open)
        } else {
            let fork_pidfd_open = batch(Mode::ForkPidfdOpen, iterations)?;
            let clone3 = batch(Mode::Clone3, iterations)?;
            (clone3, fork_pidfd_open)
        };
        writeln!(
            &mut output,
            "RYNIT_CLONE3_BENCH_SAMPLE pair={pair} first={} clone3_ns={clone3} fork_pidfd_open_ns={fork_pidfd_open}",
            if clone_first { "clone3" } else { "fork_pidfd_open" }
        )
        .expect("writing to a String cannot fail");
    }
    writeln!(&mut output, "RYNIT_CLONE3_BENCH_END").expect("writing to a String cannot fail");
    io::stdout().write_all(output.as_bytes())?;
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("clone3 primitive benchmark failed: {error}");
        process::exit(1);
    }
}
