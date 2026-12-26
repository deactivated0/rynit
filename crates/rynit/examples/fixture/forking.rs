use rustix::process::{self, Pid, WaitOptions};
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::process::{Command, Stdio};

pub(super) fn run(path: &str, mode: &str) -> io::Result<()> {
    let (mut launcher, daemon) = UnixStream::pair()?;
    if let Some(child) = fork()? {
        drop(daemon);
        launcher.read_exact(&mut [0])?;
        let status = process::waitpid(Some(child), WaitOptions::empty())?;
        if !status.is_some_and(|(_, status)| status.exit_status() == Some(0)) {
            return Err(io::Error::other("intermediate launcher failed"));
        }
        if mode == "block" {
            loop {
                std::thread::park();
            }
        }
        return Ok(());
    }

    drop(launcher);
    process::setsid()?;
    if fork()?.is_some() {
        // SAFETY: the intermediate child has published no buffered output.
        unsafe { libc::_exit(0) }
    }
    if mode == "socket" {
        publish_pid(path, daemon)?;
        return super::socket::serve().map_err(|err| io::Error::other(err.to_string()));
    }

    // SAFETY: this single-threaded fixture uses initialized native storage
    // for the signal set and calls sigwait only after blocking those signals.
    let signals = unsafe {
        let mut set = std::mem::zeroed::<libc::sigset_t>();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, libc::SIGTERM);
        libc::sigaddset(&mut set, libc::SIGUSR1);
        if libc::sigprocmask(libc::SIG_BLOCK, &set, std::ptr::null_mut()) < 0 {
            return Err(io::Error::last_os_error());
        }
        set
    };
    if mode != "alone" {
        let helper = Command::new("/usr/bin/setsid")
            .args(["/usr/bin/sleep", "120"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        fs::write(format!("{path}.sidecar"), helper.id().to_string())?;
    }
    publish_pid(path, daemon)?;
    let mut signal = 0;
    // SAFETY: this uses the blocked signal set and a writable result slot.
    let result = unsafe { libc::sigwait(&signals, &mut signal) };
    if result != 0 {
        return Err(io::Error::from_raw_os_error(result));
    }
    if signal == libc::SIGUSR1 {
        std::process::exit(23);
    }
    fs::write(
        format!("{path}.term"),
        process::getpid().as_raw_pid().to_string(),
    )
}

fn publish_pid(path: &str, mut daemon: UnixStream) -> io::Result<()> {
    fs::write(path, format!("{}\n", process::getpid()))?;
    daemon.write_all(b"1")?;
    println!("forking fixture ready");
    Ok(())
}

fn fork() -> io::Result<Option<Pid>> {
    // SAFETY: the lab fixture is single-threaded and both branches have
    // exclusive access to their copy of the Rust process state.
    let raw = unsafe { libc::fork() };
    if raw < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Pid::from_raw(raw))
}
