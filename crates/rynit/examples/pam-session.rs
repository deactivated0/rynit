use std::ffi::{CStr, c_char, c_int, c_void};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::ptr::{null_mut, slice_from_raw_parts};

const PAM_TTY: c_int = 3;
const PAM_CONV_ERR: c_int = 19;

#[repr(C)]
struct Message {
    style: c_int,
    text: *const c_char,
}

#[repr(C)]
struct Response {
    text: *mut c_char,
    code: c_int,
}

#[repr(C)]
struct Conversation {
    // SAFETY: PAM may call this C ABI callback only while the conversation
    // value supplied to `pam_start` remains alive. The implementation checks
    // the count and null pointers before reading the message array.
    receive: unsafe extern "C" fn(
        c_int,
        *const *const Message,
        *mut *mut Response,
        *mut c_void,
    ) -> c_int,
    data: *mut c_void,
}

#[link(name = "pam")]
// SAFETY: These declarations match Linux-PAM's C API. Callers keep input C
// strings and conversation state alive, initialize output slots, use a live
// handle until `pam_end`, and read returned strings only for their documented
// lifetime.
unsafe extern "C" {
    fn pam_start(
        service: *const c_char,
        user: *const c_char,
        conv: *const Conversation,
        out: *mut *mut c_void,
    ) -> c_int;
    fn pam_set_item(handle: *mut c_void, key: c_int, value: *const c_void) -> c_int;
    fn pam_acct_mgmt(handle: *mut c_void, flags: c_int) -> c_int;
    fn pam_open_session(handle: *mut c_void, flags: c_int) -> c_int;
    fn pam_getenv(handle: *mut c_void, name: *const c_char) -> *const c_char;
    fn pam_close_session(handle: *mut c_void, flags: c_int) -> c_int;
    fn pam_end(handle: *mut c_void, status: c_int) -> c_int;
    fn pam_strerror(handle: *mut c_void, status: c_int) -> *const c_char;
}

/// # Safety
/// `messages` must point to `count` valid message pointers and `reply` must
/// point to writable storage for one response pointer for the duration of the
/// call. PAM owns both regions and keeps them live during the callback.
unsafe extern "C" fn acknowledge(
    count: c_int,
    messages: *const *const Message,
    reply: *mut *mut Response,
    _: *mut c_void,
) -> c_int {
    if !(1..=32).contains(&count) || messages.is_null() || reply.is_null() {
        return PAM_CONV_ERR;
    }
    // SAFETY: PAM supplies count initialized message pointers and space for
    // one result pointer. Only informational and error messages are accepted.
    unsafe {
        let messages = &*slice_from_raw_parts(messages, count as usize);
        if messages.iter().any(
            |&message| !matches!(message.as_ref(), Some(message) if matches!(message.style, 3 | 4)),
        ) {
            return PAM_CONV_ERR;
        }
        let saved = libc::calloc(count as usize, std::mem::size_of::<Response>());
        if saved.is_null() {
            return PAM_CONV_ERR;
        }
        *reply = saved.cast();
    }
    0
}

fn check(handle: *mut c_void, status: c_int, operation: &str) -> io::Result<()> {
    if status == 0 {
        return Ok(());
    }
    // SAFETY: libpam returns a static NUL-terminated string for this status.
    let error = unsafe { CStr::from_ptr(pam_strerror(handle, status)) };
    Err(io::Error::other(format!(
        "{operation}: {}",
        error.to_string_lossy()
    )))
}

fn main() -> io::Result<()> {
    let mut arguments = std::env::args().skip(1);
    let uid: u32 = arguments
        .next()
        .and_then(|arg| arg.parse().ok())
        .filter(|&uid| uid > 0)
        .ok_or_else(|| io::Error::other("a nonroot session UID is required"))?;
    let gid: u32 = arguments
        .next()
        .and_then(|arg| arg.parse().ok())
        .ok_or_else(|| io::Error::other("a session GID is required"))?;
    let mut handle = null_mut();
    let conversation = Conversation {
        receive: acknowledge,
        data: null_mut(),
    };
    // SAFETY: the conversation and static strings live until pam_end. Once
    // PAM starts, this process owns the handle and closes it once.
    unsafe {
        let status = pam_start(
            c"login".as_ptr(),
            c"rynsession".as_ptr(),
            &conversation,
            &mut handle,
        );
        check(handle, status, "pam_start")?;
        let mut opened = false;
        let result = (|| {
            check(
                handle,
                pam_set_item(handle, PAM_TTY, c"ttyS0".as_ptr().cast()),
                "pam_set_item",
            )?;
            check(handle, pam_acct_mgmt(handle, 0), "pam_acct_mgmt")?;
            check(handle, pam_open_session(handle, 0), "pam_open_session")?;
            opened = true;
            let get = |name: &CStr| -> io::Result<&str> {
                let value = pam_getenv(handle, name.as_ptr());
                if value.is_null() {
                    return Err(io::Error::other(format!(
                        "PAM omitted {}",
                        name.to_string_lossy()
                    )));
                }
                CStr::from_ptr(value).to_str().map_err(io::Error::other)
            };
            let session = get(c"XDG_SESSION_ID")?;
            let runtime = get(c"XDG_RUNTIME_DIR")?;
            let metadata = Path::new(runtime).symlink_metadata()?;
            if runtime != format!("/run/user/{uid}")
                || !metadata.is_dir()
                || metadata.uid() != uid
                || metadata.mode() & 0o777 != 0o700
            {
                return Err(io::Error::other("invalid login runtime directory"));
            }
            let query = Command::new("/usr/bin/loginctl")
                .args(["show-session", "--property=Name", "--value", session])
                .uid(uid)
                .gid(gid)
                .output()?;
            if !query.status.success() || query.stdout != b"rynsession\n" {
                return Err(io::Error::other(
                    "the test user could not read its registered PAM session",
                ));
            }
            println!("RYNIT_SESSION_PAM_READY session={session} uid={uid} runtime={runtime}");
            Ok(())
        })();
        let close = if opened {
            pam_close_session(handle, 0)
        } else {
            0
        };
        let close_result = check(handle, close, "pam_close_session");
        let end = pam_end(handle, close);
        result
            .and(close_result)
            .and(check(null_mut(), end, "pam_end"))
    }
}
