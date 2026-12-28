use std::ffi::CStr;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

// SAFETY: These signatures match libelogind's documented C ABIs. Calls keep
// the library handle live and pass either a NUL-terminated message or writable
// storage for the watchdog interval.
type Notify = unsafe extern "C" fn(libc::c_int, *const libc::c_char) -> libc::c_int;
type Watchdog = unsafe extern "C" fn(libc::c_int, *mut u64) -> libc::c_int;

struct Api(*mut libc::c_void);

impl Api {
    fn open() -> Result<Self, Box<dyn std::error::Error>> {
        // SAFETY: the path names a library installed by the guest package.
        let handle = unsafe {
            libc::dlopen(
                c"libelogind.so.0".as_ptr(),
                libc::RTLD_NOW | libc::RTLD_LOCAL,
            )
        };
        if handle.is_null() {
            return Err("cannot open the guest libelogind".into());
        }
        Ok(Self(handle))
    }

    fn symbol(&self, name: &CStr) -> Result<*mut libc::c_void, Box<dyn std::error::Error>> {
        // SAFETY: the Api owns an open handle and name is a C string.
        let symbol = unsafe { libc::dlsym(self.0, name.as_ptr()) };
        if symbol.is_null() {
            return Err(format!("libelogind is missing {}", name.to_string_lossy()).into());
        }
        Ok(symbol)
    }

    fn notify(&self, message: &CStr) -> Result<(), Box<dyn std::error::Error>> {
        let symbol = self.symbol(c"sd_notify")?;
        // SAFETY: symbol comes from libelogind's documented sd_notify ABI,
        // the library stays open and the input is a valid C string.
        let result = unsafe {
            std::mem::transmute::<*mut libc::c_void, Notify>(symbol)(0, message.as_ptr())
        };
        if result <= 0 {
            return Err(format!("sd_notify returned {result}").into());
        }
        Ok(())
    }

    fn watchdog(&self) -> Result<Option<u64>, Box<dyn std::error::Error>> {
        let symbol = self.symbol(c"sd_watchdog_enabled")?;
        let mut usec = 0;
        // SAFETY: symbol denotes the documented function and usec is writable.
        let result =
            unsafe { std::mem::transmute::<*mut libc::c_void, Watchdog>(symbol)(0, &mut usec) };
        match result {
            0 => Ok(None),
            1.. => Ok(Some(usec)),
            _ => Err(format!("sd_watchdog_enabled returned {result}").into()),
        }
    }
}

impl Drop for Api {
    fn drop(&mut self) {
        // SAFETY: this is the unique handle opened by Api::open.
        unsafe { libc::dlclose(self.0) };
    }
}

pub(super) fn ready() -> Result<(), Box<dyn std::error::Error>> {
    Api::open()?.notify(c"STATUS=accepting requests\nREADY=1")
}

pub(super) fn run(mode: &str) -> Result<(), Box<dyn std::error::Error>> {
    let api = Api::open()?;
    let launch_child = |mode| {
        Command::new("/proc/self/exe")
            .args(["sd-notify", mode])
            .spawn()
    };
    match mode {
        "foreign-ready" => {
            api.notify(c"READY=1")?;
            println!("RYNIT_SDNOTIFY_FOREIGN_READY_SENT");
            return Ok(());
        }
        "foreign-watchdog" => loop {
            api.notify(c"WATCHDOG=1")?;
            std::thread::sleep(Duration::from_millis(45));
        },
        _ => (),
    }
    if std::env::var_os("RYNIT_NOTIFY_FD").is_some()
        || std::env::var_os("RYNIT_WATCHDOG_USEC").is_some()
        || !std::env::var("NOTIFY_SOCKET")?.starts_with("@rynit-notify-")
    {
        return Err("unexpected compatibility environment".into());
    }
    let interval = api.watchdog()?;
    match (mode, interval) {
        ("reject", None) => {
            api.notify(c"READY=10\nWATCHDOG=1")?;
            let oversized =
                std::ffi::CString::new([b"READY=1\n".as_slice(), &[b'X'; 5000]].concat())?;
            api.notify(&oversized)?;
            if !launch_child("foreign-ready")?.wait()?.success() {
                return Err("the foreign sender did not send readiness".into());
            }
        }
        ("ready", None) => {
            println!("RYNIT_SDNOTIFY_CONSUMER pid={}", std::process::id());
            api.notify(c"STATUS=available\nREADY=1")?;
        }
        ("watchdog", Some(600_000)) => {
            println!("RYNIT_SDNOTIFY_WATCHDOG usec=600000");
            api.notify(c"STATUS=available\nREADY=1\nWATCHDOG=1")?;
            let mut child = launch_child("foreign-watchdog")?;
            while !Path::new("/run/rynit-sdnotify-stop").exists() {
                if child.try_wait()?.is_some() {
                    return Err("the foreign watchdog sender exited early".into());
                }
                api.notify(c"WATCHDOG=1")?;
                std::thread::sleep(Duration::from_millis(210));
            }
            println!(
                "RYNIT_SDNOTIFY_MAIN_HEARTBEAT_PAUSED foreign_pid={}",
                child.id()
            );
            // Wait for the foreign sender, which remains active until the
            // manager handles the missing trusted heartbeat.
            child.wait()?;
            return Err("the foreign watchdog sender exited before manager cleanup".into());
        }
        _ => return Err("unexpected watchdog announcement".into()),
    }
    loop {
        std::thread::park();
    }
}
