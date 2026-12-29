use rustix::net::{self, SendFlags, sockopt};
use std::ffi::CStr;
use std::io;
use std::os::fd::BorrowedFd;
use std::time::Instant;

pub(super) fn serve() -> Result<(), Box<dyn std::error::Error>> {
    let pid = std::process::id();
    if std::env::var("LISTEN_PID")?.parse::<u32>()? != pid
        || std::env::var_os("RYNIT_LISTEN_FDS").is_some()
        || std::env::var_os("LISTEN_PIDFDID").is_some()
    {
        return Err("invalid socket adapter environment".into());
    }

    // SAFETY: This function-pointer type matches libelogind's documented C
    // ABI. The call site holds the library open and passes a writable pointer
    // for the returned names array.
    type ListenFds = unsafe extern "C" fn(libc::c_int, *mut *mut *mut libc::c_char) -> libc::c_int;
    let mut names = std::ptr::null_mut();
    // SAFETY: libelogind exports the documented sd_listen_fds_with_names ABI.
    // The fixture runs single-threaded during the library's environment edits.
    let count = unsafe {
        let handle = libc::dlopen(
            c"libelogind.so.0".as_ptr(),
            libc::RTLD_NOW | libc::RTLD_LOCAL,
        );
        if handle.is_null() {
            return Err("failed to load libelogind.so.0".into());
        }
        let symbol = libc::dlsym(handle, c"sd_listen_fds_with_names".as_ptr());
        if symbol.is_null() {
            libc::dlclose(handle);
            return Err("libelogind lacks sd_listen_fds_with_names".into());
        }
        let listen = std::mem::transmute::<*mut libc::c_void, ListenFds>(symbol);
        let count = listen(1, &mut names);
        libc::dlclose(handle);
        count
    };
    if count <= 0 || names.is_null() {
        return Err(format!("sd_listen_fds_with_names returned {count}").into());
    }
    // SAFETY: on success the API returns count allocated C strings in a
    // malloc-allocated array. The fixture copies them before freeing them.
    let names = unsafe {
        let result = std::slice::from_raw_parts(names, count as usize)
            .iter()
            .map(|&name| {
                let result = CStr::from_ptr(name).to_str().map(str::to_owned);
                libc::free(name.cast());
                result
            })
            .collect::<Vec<_>>();
        libc::free(names.cast());
        result.into_iter().collect::<Result<Vec<_>, _>>()?
    };
    if count != 3
        || ["LISTEN_PID", "LISTEN_FDS", "LISTEN_FDNAMES"]
            .iter()
            .any(|key| std::env::var_os(key).is_some())
    {
        return Err("unexpected listener count or residual activation environment".into());
    }
    let mut listeners = Vec::with_capacity(names.len());
    for (number, name) in (3..).zip(&names) {
        // SAFETY: F_GETFD takes an integer descriptor. The fixture keeps the
        // verified inherited descriptors open for its lifetime.
        let flags = unsafe { libc::fcntl(number, libc::F_GETFD) };
        if flags < 0 || flags & libc::FD_CLOEXEC == 0 {
            return Err("sd_listen_fds did not mark a listener close-on-exec".into());
        }
        // SAFETY: the inherited descriptor was just verified open and remains
        // owned by this process for the lifetime of the listener borrow.
        let fd = unsafe { BorrowedFd::borrow_raw(number) };
        listeners.push((name.as_str(), fd, sockopt::socket_type(fd)?));
    }
    notify_ready()?;
    super::socket::serve_listeners(&listeners)
}

fn notify_ready() -> Result<(), Box<dyn std::error::Error>> {
    println!("RYNIT_SDLISTEN_CONSUMER pid={} count=3", std::process::id());
    let Ok(notifier) = std::env::var("RYNIT_NOTIFY_FD") else {
        return super::sd_notify::ready();
    };
    let notifier = notifier.parse()?;
    // SAFETY: the manager passed a separate inherited notification descriptor.
    if notifier < 3 || unsafe { libc::fcntl(notifier, libc::F_GETFD) } < 0 {
        return Err("invalid notification descriptor".into());
    }
    // SAFETY: F_GETFD above verified that the inherited notification
    // descriptor is open, and this borrow does not outlive the function.
    let notifier = unsafe { BorrowedFd::borrow_raw(notifier) };
    net::send(notifier, b"READY=1", SendFlags::NOSIGNAL)?;
    Ok(())
}

pub(super) fn serve_native() -> Result<(), Box<dyn std::error::Error>> {
    super::socket::serve_with(notify_ready)
}

pub(super) fn latency() -> io::Result<()> {
    if std::fs::read_to_string("/sys/class/dmi/id/product_name")?.trim() != "RynitLab"
        || rustix::process::geteuid().as_raw() != 0
    {
        return Err(io::Error::other(
            "socket latency probe requires the lab guest",
        ));
    }
    let units = ["sdlisten-native.service", "sdlisten-echo.service"];
    let mut timings = [[0; 2]; 30];
    for pair in 0..=timings.len() {
        let order = if pair % 2 == 1 { [0, 1] } else { [1, 0] };
        for id in order {
            let unit = units[id];
            let start = Instant::now();
            let response = rynit::ipc::call(false, "start", unit)?;
            let duration = start.elapsed().as_nanos();
            if response.code != 0 {
                return Err(io::Error::other(response.body));
            }
            let response = rynit::ipc::call(false, "stop", unit)?;
            if response.code != 0 {
                return Err(io::Error::other(response.body));
            }
            if pair != 0 {
                timings[pair - 1][id] = duration;
            }
        }
    }
    for (index, [native, compat]) in timings.into_iter().enumerate() {
        println!(
            "RYNIT_SDLISTEN_LATENCY pair={} native_ns={native} compat_ns={compat}",
            index + 1
        );
    }
    Ok(())
}
