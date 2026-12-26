use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::Instant;

const TREE: &str = "/run/rynit-namespace-lab/read-only";

pub(super) fn run(mode: &str) -> io::Result<()> {
    let uid = rustix::process::geteuid().as_raw();
    if fs::read_to_string("/sys/class/dmi/id/product_name")?.trim() != "RynitLab"
        || uid != if mode == "root-ro" { 0 } else { 65200 }
    {
        return Err(io::Error::other(
            "namespace probe requires expected guest credentials",
        ));
    }
    let private = fs::read_link("/proc/self/ns/mnt")?
        != fs::read_link("/proc/1/ns/mnt").or_else(|_| {
            fs::read_to_string("/run/rynit-namespace-lab/manager-ns").map(|s| s.trim_end().into())
        })?;
    if private != (mode != "control") {
        return Err(io::Error::other("unexpected mount namespace identity"));
    }
    match mode {
        "control" => {
            fs::write(Path::new(TREE).join("control"), b"visible")?;
            fs::write(
                Path::new(TREE).join("nested/control"),
                b"visible nested mount",
            )?;
            for temp in ["/tmp", "/var/tmp"] {
                if !Path::new(temp).join("rynit-shared-namespace").is_file() {
                    return Err(io::Error::other("shared temporary file is missing"));
                }
            }
        }
        "sandbox" | "sandbox-again" => {
            if std::env::current_dir()? != Path::new("/tmp")
                || Path::new("rynit-shared-namespace").exists()
            {
                return Err(io::Error::other(
                    "working directory did not enter private tmpfs",
                ));
            }
            let marker = if mode == "sandbox" {
                "rynit-first-namespace"
            } else {
                "rynit-second-namespace"
            };
            for temp in ["/tmp", "/var/tmp"] {
                let dir = Path::new(temp);
                let limits = rustix::fs::statvfs(dir)?;
                let required =
                    rustix::fs::StatVfsMountFlags::NODEV | rustix::fs::StatVfsMountFlags::NOSUID;
                if limits.f_frsize.checked_mul(limits.f_blocks) != Some(64 * 1024 * 1024)
                    || limits.f_files != 16_384
                    || !limits.f_flag.contains(required)
                {
                    return Err(io::Error::other(
                        "unexpected private tmpfs capacity or flags",
                    ));
                }
                if fs::metadata(dir)?.mode() & 0o7777 != 0o1777
                    || dir.join("rynit-shared-namespace").exists()
                    || dir.join("rynit-first-namespace").exists()
                {
                    return Err(io::Error::other(
                        "temporary filesystem leaked across services",
                    ));
                }
                fs::write(dir.join(marker), b"private")?;
            }
            validate_read_only()?;
        }
        "root-ro" => {
            if std::env::current_dir()? != Path::new(TREE)
                || !fs::read_to_string("/proc/self/status")?
                    .lines()
                    .any(|line| line == "CapBnd:\t0000000000000000")
            {
                return Err(io::Error::other(
                    "unexpected root service working directory or capability bound",
                ));
            }
            validate_read_only()?;
            read_only(Path::new("relative"))?;
        }
        _ => return Err(io::Error::other("unknown namespace test mode")),
    }
    println!("RYNIT_NAMESPACE_PROBE {mode} uid={uid}");
    Ok(())
}

fn validate_read_only() -> io::Result<()> {
    if fs::read(Path::new(TREE).join("control"))? != b"visible"
        || fs::read(Path::new(TREE).join("nested/control"))? != b"visible nested mount"
    {
        return Err(io::Error::other(
            "read-only mount did not preserve existing content",
        ));
    }
    read_only(&Path::new(TREE).join("new"))?;
    read_only(&Path::new(TREE).join("nested/new"))
}

fn read_only(target: &Path) -> io::Result<()> {
    match fs::write(target, b"unexpected write") {
        Err(error) if error.raw_os_error() == Some(libc::EROFS) => Ok(()),
        result => Err(io::Error::other(format!(
            "expected EROFS at {}: {result:?}",
            target.display()
        ))),
    }
}

pub(super) fn latency() -> io::Result<()> {
    if fs::read_to_string("/sys/class/dmi/id/product_name")?.trim() != "RynitLab"
        || rustix::process::geteuid().as_raw() != 0
    {
        return Err(io::Error::other(
            "namespace latency probe requires the lab guest",
        ));
    }
    let units = [
        "namespace-timing-plain.service",
        "namespace-timing-isolated.service",
    ];
    let mut timings = [[0; 2]; 30];
    for pair in 0..=timings.len() {
        let order = if pair % 2 == 1 { [0, 1] } else { [1, 0] };
        for id in order {
            let unit = units[id];
            let start = Instant::now();
            let result = rynit::ipc::call(false, "start", unit)?;
            let elapsed = start.elapsed().as_nanos();
            if result.code != 0 {
                return Err(io::Error::other(result.body));
            }
            let reset = rynit::ipc::call(false, "stop", unit)?;
            if reset.code != 0 {
                return Err(io::Error::other(reset.body));
            }
            if pair != 0 {
                timings[pair - 1][id] = elapsed;
            }
        }
    }
    for (index, [plain, isolated]) in timings.into_iter().enumerate() {
        println!(
            "RYNIT_NAMESPACE_LATENCY pair={} plain_ns={plain} isolated_ns={isolated}",
            index + 1
        );
    }
    Ok(())
}
