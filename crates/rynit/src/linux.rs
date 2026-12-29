use rustix::event::epoll::{self, EventData, EventFlags};
use rustix::fd::{AsFd, FromRawFd, OwnedFd};
use rustix::time::{Itimerspec, TimerfdTimerFlags, Timespec, timerfd_settime};
use std::io::{self, BufRead, BufReader, Read};
use std::mem::MaybeUninit;
use std::path::Path;

pub const SIGNALS: &[i32] = &[
    libc::SIGCHLD,
    libc::SIGTERM,
    libc::SIGINT,
    libc::SIGHUP,
    libc::SIGPWR,
    libc::SIGWINCH,
    #[cfg(feature = "pgo-dump")]
    libc::SIGUSR2,
];
const SIGNAL_BATCH: usize = 8;
/// Bound the shutdown mount-list buffer before any unmount operation begins.
const MAX_SHUTDOWN_MOUNTINFO_BYTES: u64 = 4 * 1024 * 1024;

pub fn signal_fd() -> io::Result<OwnedFd> {
    // SAFETY: the signal set is initialized before use. The manager is single
    // threaded and runs every registered signal through this signalfd.
    unsafe {
        let mut mask = std::mem::zeroed();
        libc::sigemptyset(&mut mask);
        for &signal in SIGNALS {
            libc::sigaddset(&mut mask, signal);
        }
        if libc::sigprocmask(libc::SIG_BLOCK, &mask, std::ptr::null_mut()) == -1 {
            return Err(io::Error::last_os_error());
        }
        let fd = libc::signalfd(-1, &mask, libc::SFD_CLOEXEC | libc::SFD_NONBLOCK);
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(OwnedFd::from_raw_fd(fd))
    }
}

pub fn wait_signals(
    fd: rustix::fd::BorrowedFd<'_>,
) -> rustix::io::Result<impl Iterator<Item = u32> + use<>> {
    const SIZE: usize = std::mem::size_of::<libc::signalfd_siginfo>();
    let mut buffer = [MaybeUninit::uninit(); SIZE * SIGNAL_BATCH];
    let (bytes, _) = rustix::io::read(fd, &mut buffer[..])?;
    let (signals, count) = decode_signal_batch(bytes);
    Ok(signals.into_iter().take(count))
}

fn decode_signal_batch(bytes: &[u8]) -> ([u32; SIGNAL_BATCH], usize) {
    const SIZE: usize = std::mem::size_of::<libc::signalfd_siginfo>();
    let count = (bytes.len() / SIZE).min(SIGNAL_BATCH);
    let mut signals = [0; SIGNAL_BATCH];
    for (index, signal) in signals[..count].iter_mut().enumerate() {
        let offset = index * SIZE;
        *signal = u32::from_ne_bytes([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ]);
    }
    (signals, count)
}

pub fn watch(epoll: impl AsFd, fd: impl AsFd, token: u64, flags: EventFlags) -> io::Result<()> {
    epoll::add(epoll, fd, EventData::new_u64(token), flags)?;
    Ok(())
}

pub fn arm_timer(fd: impl AsFd, deadline_ns: Option<u64>) -> io::Result<()> {
    // timerfd treats zero as disarmed. A real deadline at monotonic zero is
    // already expired, so one nanosecond preserves immediate expiration.
    let value = deadline_ns.map(|ns| ns.max(1)).unwrap_or(0);
    timerfd_settime(
        fd,
        TimerfdTimerFlags::ABSTIME,
        &Itimerspec {
            it_interval: Timespec::default(),
            it_value: Timespec {
                tv_sec: (value / 1_000_000_000) as i64,
                tv_nsec: (value % 1_000_000_000) as _,
            },
        },
    )?;
    Ok(())
}

fn early_mount_bit(path: &str, filesystem: &str) -> u8 {
    match (path, filesystem) {
        ("/dev", "devtmpfs") => 1 << 0,
        ("/proc", "proc") => 1 << 1,
        ("/sys", "sysfs") => 1 << 2,
        ("/run", "tmpfs") => 1 << 3,
        ("/dev/pts", "devpts") => 1 << 4,
        ("/dev/shm", "tmpfs") => 1 << 5,
        ("/sys/fs/cgroup", "cgroup2") => 1 << 6,
        _ => 0,
    }
}

fn add_early_mounts(present: u8, line: &str) -> u8 {
    let Some((left, right)) = line.split_once(" - ") else {
        return present;
    };
    match (
        left.split_ascii_whitespace().nth(4),
        right.split_ascii_whitespace().next(),
    ) {
        (Some(path), Some(filesystem)) => present | early_mount_bit(path, filesystem),
        _ => present,
    }
}

#[cfg(test)]
fn early_mount_presence(mountinfo: &str) -> u8 {
    let mut present = 0;
    for line in mountinfo.lines() {
        present = add_early_mounts(present, line);
        if present == 0x7f {
            break;
        }
    }
    present
}

fn early_mount_presence_from_reader(mut reader: impl BufRead) -> io::Result<u8> {
    // Startup needs only these seven API mounts. Scan one entry at a time and
    // stop as soon as all are visible instead of retaining the full mount list.
    let mut present = 0;
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            return Ok(present);
        }
        present = add_early_mounts(present, &line);
        if present == 0x7f {
            return Ok(present);
        }
    }
}

fn read_bounded_mountinfo(reader: impl Read, limit: u64) -> io::Result<String> {
    let mut contents = String::new();
    reader
        .take(limit.saturating_add(1))
        .read_to_string(&mut contents)?;
    if contents.len() as u64 > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "mountinfo exceeds the shutdown scan limit",
        ));
    }
    Ok(contents)
}

fn shutdown_mount_path(line: &str) -> Option<&str> {
    let path = line.split_ascii_whitespace().nth(4)?;
    let is_api_mount = ["/dev", "/proc", "/run", "/sys"].iter().any(|api| {
        path == *api
            || path
                .strip_prefix(api)
                .is_some_and(|suffix| suffix.starts_with('/'))
    });
    (path != "/" && !is_api_mount).then_some(path)
}

fn shutdown_mount_paths(contents: &str) -> io::Result<(Vec<(&str, usize)>, usize)> {
    // Count only paths that will actually be considered for unmount. A
    // newline-dense 4 MiB mountinfo file must not cause a much larger vector
    // reservation based on its line count.
    let mut count = 0;
    let mut max_path_len = 0;
    for line in contents.lines() {
        if let Some(path) = shutdown_mount_path(line) {
            count += 1;
            max_path_len = max_path_len.max(path.len());
        }
    }

    let mut mounts = Vec::new();
    mounts.try_reserve_exact(count).map_err(io::Error::other)?;
    for line in contents.lines() {
        if let Some(path) = shutdown_mount_path(line) {
            mounts.push((path, path.matches('/').count()));
        }
    }
    mounts.sort_unstable_by_key(|(_, depth)| std::cmp::Reverse(*depth));
    Ok((mounts, max_path_len))
}

fn decode_mount_path(encoded: &str, output: &mut Vec<u8>) -> io::Result<()> {
    output.clear();
    output
        .try_reserve_exact(encoded.len())
        .map_err(io::Error::other)?;
    let mut bytes = encoded.as_bytes().iter().copied();
    while let Some(byte) = bytes.next() {
        if byte == b'\\' {
            let digits = [bytes.next(), bytes.next(), bytes.next()];
            if let [
                Some(a @ b'0'..=b'3'),
                Some(b @ b'0'..=b'7'),
                Some(c @ b'0'..=b'7'),
            ] = digits
            {
                output.push((a - b'0') * 64 + (b - b'0') * 8 + c - b'0');
            } else {
                return Err(io::Error::other("invalid mountinfo escape"));
            }
        } else {
            output.push(byte);
        }
    }
    Ok(())
}

pub fn early_mounts() -> io::Result<()> {
    use rustix::mount::{MountFlags as M, mount};
    let read_mountinfo = || {
        std::fs::File::open("/proc/self/mountinfo")
            .and_then(|file| early_mount_presence_from_reader(BufReader::new(file)))
            .unwrap_or_default()
    };
    let mut mounted = read_mountinfo();
    for (device, dir, kind, flags, data) in [
        ("devtmpfs", "/dev", "devtmpfs", M::NOSUID, c"mode=0755"),
        (
            "proc",
            "/proc",
            "proc",
            M::NOSUID | M::NODEV | M::NOEXEC,
            c"",
        ),
        (
            "sysfs",
            "/sys",
            "sysfs",
            M::NOSUID | M::NODEV | M::NOEXEC,
            c"",
        ),
        ("tmpfs", "/run", "tmpfs", M::NOSUID | M::NODEV, c"mode=0755"),
        (
            "devpts",
            "/dev/pts",
            "devpts",
            M::NOSUID | M::NOEXEC,
            c"gid=5,mode=0620,ptmxmode=0666",
        ),
        (
            "tmpfs",
            "/dev/shm",
            "tmpfs",
            M::NOSUID | M::NODEV,
            c"mode=1777",
        ),
        (
            "cgroup2",
            "/sys/fs/cgroup",
            "cgroup2",
            M::NOSUID | M::NODEV | M::NOEXEC,
            c"",
        ),
    ] {
        if mounted & early_mount_bit(dir, kind) != 0 {
            continue;
        }
        std::fs::create_dir_all(Path::new(dir))?;
        match mount(device, dir, kind, flags, data) {
            // Mounting an ancestor can hide later targets. Mounting proc can
            // also make mountinfo available for the first time.
            Ok(()) if matches!(dir, "/dev" | "/proc" | "/sys") => mounted = read_mountinfo(),
            Ok(()) => {}
            Err(err) if dir == "/sys/fs/cgroup" => eprintln!("rynit: cgroups unavailable: {err}"),
            Err(err) => return Err(io::Error::other(format!("mount {dir}: {err}"))),
        }
    }
    Ok(())
}

pub fn peek_child() -> io::Result<Option<rustix::process::Pid>> {
    // SAFETY: `info` has libc's exact `siginfo_t` layout and is initialized
    // before the call. `WEXITED` limits results to exited children;
    // `WNOHANG` makes the call nonblocking, and `WNOWAIT` keeps the selected
    // child waitable so the reaper can kill its remaining process-group or
    // cgroup descendants before a targeted wait reaps the leader. Linux
    // leaves `si_pid` zero when `WNOHANG` reports no event; `Pid::from_raw`
    // maps that to `None`. The manager is single-threaded, so another Rynit
    // path cannot reap this child between the peek and the targeted wait.
    unsafe {
        let mut info: libc::siginfo_t = std::mem::zeroed();
        if libc::waitid(
            libc::P_ALL,
            0,
            &mut info,
            libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
        ) != 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(rustix::process::Pid::from_raw(info.si_pid()))
    }
}

/// Leave the API filesystems mounted for late shutdown messages and reboot.
pub fn unmount_for_shutdown() -> io::Result<()> {
    use rustix::mount::{MountFlags, UnmountFlags, mount_remount, unmount};
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let contents = read_bounded_mountinfo(
        std::fs::File::open("/proc/self/mountinfo")?,
        MAX_SHUTDOWN_MOUNTINFO_BYTES,
    )?;
    let (mounts, max_path_len) = shutdown_mount_paths(&contents)?;
    let mut decoded_path = Vec::new();
    decoded_path
        .try_reserve_exact(max_path_len)
        .map_err(io::Error::other)?;
    for (encoded, _) in mounts {
        decode_mount_path(encoded, &mut decoded_path)?;
        let target = Path::new(OsStr::from_bytes(&decoded_path));
        if let Err(err) = unmount(target, UnmountFlags::empty()) {
            eprintln!("rynit: unmount {}: {err}", target.display());
        }
    }
    mount_remount("/", MountFlags::RDONLY, c"")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        arm_timer, decode_mount_path, decode_signal_batch, early_mount_bit, early_mount_presence,
        early_mount_presence_from_reader, read_bounded_mountinfo, shutdown_mount_paths,
    };
    use rustix::time::{
        ClockId, TimerfdClockId, TimerfdFlags, clock_gettime, timerfd_create, timerfd_gettime,
    };
    use std::io::{self, BufReader, Cursor, Read};

    struct ErrorAfterData(Cursor<Vec<u8>>);

    impl Read for ErrorAfterData {
        fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
            let count = self.0.read(output)?;
            if count == 0 {
                return Err(io::Error::other("read past supplied mountinfo"));
            }
            Ok(count)
        }
    }

    #[test]
    fn early_mount_presence_matches_each_mountpoint_and_filesystem() {
        let records = [
            "1 0 0:1 / /dev rw shared:1 - devtmpfs devtmpfs rw",
            "2 0 0:2 / /proc rw - proc proc rw",
            "3 0 0:3 / /sys rw - sysfs sysfs rw",
            "4 0 0:4 / /run rw - tmpfs tmpfs rw",
            "5 1 0:5 / /dev/pts rw - devpts devpts rw",
            "6 1 0:6 / /dev/shm rw - tmpfs tmpfs rw",
            "7 3 0:7 / /sys/fs/cgroup rw - cgroup2 cgroup2 rw",
        ];
        let pairs = [
            ("/dev", "devtmpfs"),
            ("/proc", "proc"),
            ("/sys", "sysfs"),
            ("/run", "tmpfs"),
            ("/dev/pts", "devpts"),
            ("/dev/shm", "tmpfs"),
            ("/sys/fs/cgroup", "cgroup2"),
        ];
        let mut text = String::from("invalid record\n9 0 0:9 / /dev rw - tmpfs tmpfs rw\n");
        assert_eq!(early_mount_presence(&text), 0);
        for (index, record) in records.iter().enumerate() {
            text.push_str(record);
            text.push('\n');
            let presence = early_mount_presence(&text);
            for (entry, &(path, filesystem)) in pairs.iter().enumerate() {
                assert_eq!(
                    presence & early_mount_bit(path, filesystem) != 0,
                    entry <= index
                );
            }
        }
        assert_eq!(early_mount_presence(&text), 0x7f);
        assert_eq!(early_mount_bit("/dev", "tmpfs"), 0);
        assert_eq!(early_mount_bit("/run/elsewhere", "tmpfs"), 0);
        // A new ancestor can hide children, so each refreshed snapshot must
        // compute presence from scratch instead of retaining previous bits.
        assert_eq!(
            early_mount_presence(records[0]),
            early_mount_bit("/dev", "devtmpfs")
        );
    }

    #[test]
    fn early_mount_reader_stops_when_every_api_mount_is_present() {
        let mountinfo = concat!(
            "1 0 0:1 / /dev rw - devtmpfs devtmpfs rw\n",
            "2 0 0:2 / /proc rw - proc proc rw\n",
            "3 0 0:3 / /sys rw - sysfs sysfs rw\n",
            "4 0 0:4 / /run rw - tmpfs tmpfs rw\n",
            "5 1 0:5 / /dev/pts rw - devpts devpts rw\n",
            "6 1 0:6 / /dev/shm rw - tmpfs tmpfs rw\n",
            "7 3 0:7 / /sys/fs/cgroup rw - cgroup2 cgroup2 rw\n",
        );
        let reader = BufReader::new(ErrorAfterData(Cursor::new(mountinfo.as_bytes().to_vec())));

        assert_eq!(early_mount_presence_from_reader(reader).unwrap(), 0x7f);
    }

    #[test]
    fn early_mount_reader_reports_io_errors_before_all_mounts_are_found() {
        let reader = BufReader::new(ErrorAfterData(Cursor::new(b"invalid record\n".to_vec())));
        assert_eq!(
            early_mount_presence_from_reader(reader)
                .unwrap_err()
                .to_string(),
            "read past supplied mountinfo"
        );
    }

    #[test]
    fn shutdown_mountinfo_reader_enforces_its_byte_limit() {
        assert_eq!(
            read_bounded_mountinfo(Cursor::new(b"mountinfo"), 9).unwrap(),
            "mountinfo"
        );
        let error = read_bounded_mountinfo(Cursor::new(b"mountinfo!"), 9).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(
            error.to_string(),
            "mountinfo exceeds the shutdown scan limit"
        );
    }

    #[test]
    fn shutdown_mount_paths_exclude_api_mounts_and_sort_deepest_first() {
        let mountinfo = concat!(
            "1 0 0:1 / / rw - ext4 root rw\n",
            "2 0 0:2 / /dev rw - devtmpfs devtmpfs rw\n",
            "3 0 0:3 / /dev/pts rw - devpts devpts rw\n",
            "4 0 0:4 / /devtools rw - tmpfs tmpfs rw\n",
            "5 0 0:5 / /run/user/1 rw - tmpfs tmpfs rw\n",
            "6 0 0:6 / /var/lib/app rw - ext4 /dev/vda rw\n",
            "7 0 0:7 / /var/lib/app/cache rw - ext4 /dev/vda rw\n",
            "8 0 0:8 / /boot rw - vfat /dev/vda rw\n",
        );

        let (mounts, max_path_len) = shutdown_mount_paths(mountinfo).unwrap();
        let paths = mounts.iter().map(|(path, _)| *path).collect::<Vec<_>>();

        assert_eq!(paths[0], "/var/lib/app/cache");
        assert_eq!(paths[1], "/var/lib/app");
        assert_eq!(paths.len(), 4);
        assert!(paths.contains(&"/devtools"));
        assert_eq!(max_path_len, "/var/lib/app/cache".len());
        assert!(mounts.windows(2).all(|pair| pair[0].1 >= pair[1].1));
    }

    #[test]
    fn shutdown_mount_paths_reserve_only_for_retained_paths() {
        let mountinfo = "\n".repeat(100_000);

        let (mounts, max_path_len) = shutdown_mount_paths(&mountinfo).unwrap();

        assert!(mounts.is_empty());
        assert_eq!(mounts.capacity(), 0);
        assert_eq!(max_path_len, 0);
    }

    #[test]
    fn shutdown_mount_path_decoder_reuses_reserved_bytes_and_rejects_bad_escapes() {
        let mut decoded = Vec::new();
        decode_mount_path("/mnt/a\\040b\\134c", &mut decoded).unwrap();
        let capacity = decoded.capacity();
        assert_eq!(decoded, b"/mnt/a b\\c");

        decode_mount_path("/mnt/x", &mut decoded).unwrap();
        assert_eq!(decoded, b"/mnt/x");
        assert_eq!(decoded.capacity(), capacity);
        assert!(decode_mount_path("/mnt/bad\\04", &mut decoded).is_err());
    }

    #[test]
    fn absolute_timer_handles_future_expired_zero_and_disarm() {
        let timer = timerfd_create(
            TimerfdClockId::Monotonic,
            TimerfdFlags::CLOEXEC | TimerfdFlags::NONBLOCK,
        )
        .unwrap();
        let now = clock_gettime(ClockId::Monotonic);
        let now_ns = now.tv_sec as u64 * 1_000_000_000 + now.tv_nsec as u64;
        arm_timer(&timer, Some(now_ns + 3_600_000_000_000)).unwrap();
        let remaining = timerfd_gettime(&timer).unwrap().it_value;
        assert!(remaining.tv_sec > 0 && remaining.tv_sec <= 3600);

        arm_timer(&timer, None).unwrap();
        let remaining = timerfd_gettime(&timer).unwrap().it_value;
        assert_eq!((remaining.tv_sec, remaining.tv_nsec), (0, 0));
        let mut counter = [0u8; 8];
        assert_eq!(
            rustix::io::read(&timer, &mut counter[..]),
            Err(rustix::io::Errno::AGAIN)
        );

        arm_timer(&timer, Some(0)).unwrap();
        assert_eq!(rustix::io::read(&timer, &mut counter[..]).unwrap(), 8);
        assert!(u64::from_ne_bytes(counter) >= 1);
        arm_timer(&timer, Some(now_ns.saturating_sub(1))).unwrap();
        assert_eq!(rustix::io::read(&timer, &mut counter[..]).unwrap(), 8);
    }

    #[test]
    fn signal_batch_decodes_only_complete_records() {
        let size = std::mem::size_of::<libc::signalfd_siginfo>();
        let mut bytes = vec![0; size * 2 + 3];
        bytes[..4].copy_from_slice(&(libc::SIGCHLD as u32).to_ne_bytes());
        bytes[size..size + 4].copy_from_slice(&(libc::SIGTERM as u32).to_ne_bytes());

        let (signals, count) = decode_signal_batch(&bytes);

        assert_eq!(count, 2);
        assert_eq!(
            &signals[..count],
            &[libc::SIGCHLD as u32, libc::SIGTERM as u32]
        );
    }
}
