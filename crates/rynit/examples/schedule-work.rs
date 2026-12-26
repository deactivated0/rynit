use std::fs::{self, File, OpenOptions};
use std::hint::black_box;
use std::io::{self, Seek, SeekFrom, Write};
use std::os::fd::BorrowedFd;
use std::path::Path;
use std::sync::mpsc;

fn main() -> io::Result<()> {
    if fs::read_to_string("/sys/class/dmi/id/product_name")?.trim() != "RynitLab" {
        return Err(io::Error::other(
            "the scheduler workload must run inside the Rynit VM",
        ));
    }
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["pressure"] => pressure(),
        ["drain-console"] => drain_console(),
        ["cpu", rounds] => {
            let rounds = rounds.parse::<u32>().map_err(io::Error::other)?;
            black_box(cpu(rounds));
            Ok(())
        }
        ["disk"] => disk("boot-work"),
        ["disk", name @ ("a" | "b" | "c")] => disk(name),
        _ => Err(io::Error::other("invalid scheduler workload command")),
    }
}

fn disk(name: &str) -> io::Result<()> {
    let mut file = storage(name)?;
    let data = vec![0x7b; 384 * 1024];
    for chunk in 0..10 {
        write_block(&mut file, &data, chunk)?;
    }
    Ok(())
}

fn cpu(rounds: u32) -> u64 {
    let mut value: u64 = black_box(0x0eed_7202_e5d3_bc4f);
    for _ in 0..rounds {
        value ^= value.rotate_left(21);
        value = value.wrapping_mul(0x27bb_2ee6_87b0_b0fd);
    }
    value
}

fn storage(name: &str) -> io::Result<File> {
    let root = Path::new("/var/lib/rynit/scheduler-load");
    fs::create_dir_all(root)?;
    OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(root.join(name))
}

fn write_block(file: &mut File, data: &[u8], index: u64) -> io::Result<()> {
    file.seek(SeekFrom::Start(index * data.len() as u64))?;
    file.write_all(data)?;
    file.sync_data()
}

fn pressure() -> io::Result<()> {
    let cmdline = fs::read_to_string("/proc/cmdline")?;
    let mode = cmdline
        .split_ascii_whitespace()
        .find_map(|arg| arg.strip_prefix("rynit.scheduler-pressure="))
        .unwrap_or("idle");
    if mode == "memory" {
        let baseline = memory_psi_some_total()?;
        fs::write(
            "/run/rynit/schedule-memory-psi-baseline",
            format!("{baseline}\n"),
        )?;
    }
    let (ready, first_round) = mpsc::channel();
    let workers = match mode {
        "idle" => 0,
        "cpu" => {
            let count = std::thread::available_parallelism()?.get().min(4);
            for worker in 0..count {
                let ready = ready.clone();
                std::thread::Builder::new()
                    .name(format!("cpu-{worker}"))
                    .spawn(move || {
                        black_box(cpu(500_000));
                        let _ = ready.send(Ok(()));
                        loop {
                            black_box(cpu(2_000_000));
                        }
                    })?;
            }
            count
        }
        "storage" => {
            let mut file = storage("background")?;
            std::thread::Builder::new()
                .name("fsync-load".into())
                .spawn(move || {
                    let data = vec![0xa1; 512 * 1024];
                    let start = write_block(&mut file, &data, 0);
                    let failed = start.is_err();
                    let _ = ready.send(start);
                    if failed {
                        return;
                    }
                    for block in (0..16).cycle() {
                        if let Err(err) = write_block(&mut file, &data, block) {
                            eprintln!(
                                "RYNIT_SCHEDULE_TEST_FAILED storage pressure stopped ({err})"
                            );
                            std::process::exit(1);
                        }
                    }
                })?;
            1
        }
        "memory" => {
            const PRESSURE_BYTES: usize = 512 * 1024 * 1024;
            let ready = ready.clone();
            std::thread::Builder::new()
                .name("memory-reclaim".into())
                .spawn(move || {
                    let mut pages = Vec::new();
                    if let Err(error) = pages.try_reserve_exact(PRESSURE_BYTES) {
                        let _ = ready.send(Err(io::Error::other(error)));
                        return;
                    }
                    // Notify the supervisor before page-touching the reserved
                    // range so the pressure overlaps the rest of startup.
                    // MemoryHigh/MemoryMax bound reclaim load and residency.
                    let _ = ready.send(Ok(()));
                    pages.resize(PRESSURE_BYTES, 0_u8);
                    loop {
                        for page in pages.chunks_mut(4096) {
                            page[0] = page[0].wrapping_add(1);
                        }
                        black_box(&pages);
                    }
                })?;
            1
        }
        _ => return Err(io::Error::other("invalid scheduling pressure mode")),
    };
    for _ in 0..workers {
        first_round.recv().map_err(io::Error::other)??;
    }
    println!("RYNIT_SCHEDULE_PRESSURE pressure={mode} workers={workers}");
    drain_console()?;
    let fd = std::env::var("RYNIT_NOTIFY_FD")
        .map_err(io::Error::other)?
        .parse()
        .map_err(io::Error::other)?;
    // SAFETY: the supervisor supplies the open datagram descriptor, and the
    // workload never closes it while the readiness message is sent.
    let socket = unsafe { BorrowedFd::borrow_raw(fd) };
    rustix::net::send(socket, b"READY=1", rustix::net::SendFlags::NOSIGNAL)?;
    loop {
        std::thread::park();
    }
}

fn memory_psi_some_total() -> io::Result<u64> {
    let pressure = fs::read_to_string("/proc/pressure/memory")?;
    let some = pressure
        .lines()
        .find(|line| line.starts_with("some "))
        .ok_or_else(|| io::Error::other("memory PSI some line is missing"))?;
    some.split_ascii_whitespace()
        .find_map(|field| field.strip_prefix("total="))
        .ok_or_else(|| io::Error::other("memory PSI total counter is missing"))?
        .parse()
        .map_err(io::Error::other)
}

fn drain_console() -> io::Result<()> {
    loop {
        // SAFETY: tcdrain only consumes a descriptor. This guarded guest
        // fixture uses the serial console as its standard output.
        if unsafe { libc::tcdrain(libc::STDOUT_FILENO) } == 0 {
            return Ok(());
        }
        let err = io::Error::last_os_error();
        if err.kind() != io::ErrorKind::Interrupted {
            return Err(err);
        }
    }
}
