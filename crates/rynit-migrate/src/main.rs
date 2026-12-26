use rustix::fs::{CWD, RenameFlags, renameat_with};
use rynit::config::{Graph, Unit, valid_name};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_UNIT: u64 = 16 * 1024;
const MAX_UNITS: usize = 4096;
const NOTIFY_ADAPTER: &str = "/usr/lib/rynit/compat/rynit-sd-notify";
const DEFAULT_OUTPUT: &str = "/etc/rynit/migrated";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("rynit-migrate: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> io::Result<()> {
    let mut args = std::env::args().skip(1);
    let format = args.next().unwrap_or_else(|| "--help".into());
    let mut input = PathBuf::from(match format.as_str() {
        "dinit" => "/etc/dinit.d",
        "systemd" => "/etc/systemd/system",
        "--help" | "-h" => {
            println!(
                "Usage: rynctl migrate dinit|systemd [--source DIRECTORY] [--dry-run|--output NEW_DIRECTORY]\nWithout --dry-run or --output, units are staged in {DEFAULT_OUTPUT}."
            );
            return Ok(());
        }
        _ => return Err(io::Error::other("expected dinit or systemd input format")),
    });
    let mut output = None;
    let mut dry_run = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--dry-run" => dry_run = true,
            "--source" => {
                input = args
                    .next()
                    .map(PathBuf::from)
                    .ok_or_else(|| io::Error::other("--source requires a directory"))?
            }
            "--output" => {
                output = Some(
                    args.next()
                        .map(PathBuf::from)
                        .ok_or_else(|| io::Error::other("--output requires a new directory"))?,
                )
            }
            _ => return Err(io::Error::other(format!("unsupported option {arg}"))),
        }
    }
    let output = select_output(dry_run, output)?;
    if let Some(path) = &output {
        ensure_output_is_new(path)?;
    }
    let entries = fs::read_dir(input)?
        .take(MAX_UNITS + 1)
        .collect::<io::Result<Vec<_>>>()?;
    if entries.len() > MAX_UNITS {
        return Err(io::Error::other("input directory exceeds the unit limit"));
    }
    let mut units = BTreeMap::new();
    let mut found_errors = false;
    for entry in entries {
        let path = entry.path();
        let candidate = read_unit(&path).and_then(|text| {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or_else(|| io::Error::other("non-UTF-8 filename"))?;
            let (name, body) = if format == "dinit" {
                dinit_from(name, &text, &path)?
            } else {
                (name.into(), systemd(name, &text)?)
            };
            let unit = Unit::parse(&name, &body, path.clone())?;
            Ok((name, body, unit))
        });
        match candidate {
            Ok((name, body, unit)) => {
                println!("{} -> {name}", path.display());
                if format == "systemd" && unit.kind == rynit::config::Kind::Notify {
                    eprintln!(
                        "{name} uses the rynit-compat notification adapter (0.1.0-3 or newer). Review the supported notification fields before installation."
                    );
                }
                if units.insert(name, (body, unit)).is_some() {
                    return Err(io::Error::other("duplicate translated unit"));
                }
            }
            Err(err) => {
                eprintln!("{}: {err}", path.display());
                found_errors = true;
            }
        }
    }
    if found_errors {
        return Err(io::Error::other(
            "input contains units requiring manual migration",
        ));
    }
    if units.is_empty() {
        return Err(io::Error::other("no units found"));
    }
    let names: BTreeSet<_> = units.keys().map(String::as_str).collect();
    for (name, (_, unit)) in &units {
        for dep in unit.requires.iter().chain(&unit.wants).chain(&unit.after) {
            if !names.contains(dep.as_str()) {
                return Err(io::Error::other(format!(
                    "{name}: dependency {dep} is outside the source set"
                )));
            }
        }
    }
    Graph::compile(units.values().map(|(_, unit)| unit.clone()).collect())?;
    eprintln!(
        "Review activation and restart limits before installation. Migration does not preserve source-specific restart-budget settings; Rynit defaults to six retries, a stable 60s reset, and exponential backoff capped at 900s. Native units can set RestartLimitBurst, RestartResetSec, and RestartMaxDelaySec."
    );
    if let Some(output) = output {
        if output == Path::new(DEFAULT_OUTPUT) {
            ensure_default_output_parent()?;
        }
        publish(&output, &units)?;
        println!("Staged native units in {}", output.display());
    }
    Ok(())
}

fn select_output(dry_run: bool, output: Option<PathBuf>) -> io::Result<Option<PathBuf>> {
    match (dry_run, output) {
        (true, Some(_)) => Err(io::Error::other("choose --dry-run or --output")),
        (true, None) => Ok(None),
        (false, output) => Ok(Some(output.unwrap_or_else(|| DEFAULT_OUTPUT.into()))),
    }
}

fn ensure_output_is_new(output: &Path) -> io::Result<()> {
    match fs::symlink_metadata(output) {
        Ok(_) => Err(io::Error::other(format!(
            "migration output already exists: {}; choose a new --output directory",
            output.display()
        ))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn ensure_default_output_parent() -> io::Result<()> {
    let etc = Path::new("/etc");
    validate_trusted_directory(etc)?;
    let parent = Path::new("/etc/rynit");
    let created = match fs::DirBuilder::new().mode(0o755).create(parent) {
        Ok(()) => true,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => false,
        Err(error) => return Err(error),
    };
    validate_trusted_directory(parent)?;
    if created {
        File::open(etc)?.sync_all()?;
    }
    Ok(())
}

fn validate_trusted_directory(path: &Path) -> io::Result<()> {
    validate_owned_directory(path, 0)
}

fn validate_owned_directory(path: &Path, owner: u32) -> io::Result<()> {
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() || metadata.uid() != owner || metadata.mode() & 0o022 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "unsafe migration configuration directory {}",
                path.display()
            ),
        ));
    }
    Ok(())
}

fn publish(output: &Path, units: &BTreeMap<String, (String, Unit)>) -> io::Result<()> {
    let filename = output
        .file_name()
        .ok_or_else(|| io::Error::other("output must name a new directory"))?;
    let parent = output
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let mut staging_name = filename.to_os_string();
    staging_name.push(format!(".rynit-staging-{}-{nonce:x}", std::process::id()));
    let staging = parent.join(staging_name);
    fs::DirBuilder::new().mode(0o700).create(&staging)?;

    let result = (|| {
        for (name, (body, _)) in units {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(staging.join(name))?;
            file.write_all(body.as_bytes())?;
            file.sync_all()?;
        }
        File::open(&staging)?.sync_all()?;
        // Publish the complete directory in one operation and refuse to
        // replace any existing configuration, including an empty directory.
        renameat_with(CWD, &staging, CWD, output, RenameFlags::NOREPLACE)
            .map_err(io::Error::from)?;
        File::open(parent)?.sync_all()
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

fn read_unit(path: &Path) -> io::Result<String> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.len() > MAX_UNIT {
        return Err(io::Error::other(
            "expected a regular unit file under 16 KiB; aliases and drop-ins require review",
        ));
    }
    let mut body = String::new();
    file.take(MAX_UNIT + 1).read_to_string(&mut body)?;
    if body.len() as u64 > MAX_UNIT {
        return Err(io::Error::other("unit exceeds size limit"));
    }
    Ok(body)
}

#[cfg(test)]
fn dinit(name: &str, input: &str) -> io::Result<(String, String)> {
    dinit_from(name, input, Path::new("/etc/dinit.d").join(name).as_path())
}

fn dinit_from(name: &str, input: &str, source_path: &Path) -> io::Result<(String, String)> {
    let mut unit = String::from("[Unit]\n");
    let mut service = String::new();
    let mut service_type = None;
    let mut seen = BTreeSet::new();
    for line in config_lines(input) {
        let (key, value) = directive(line, true)?;
        if value.contains(['$', '\\', '"', '\'', '#', '%']) {
            return Err(io::Error::other(format!(
                "review expansion, quotes or inline comments in {key}"
            )));
        }
        if !matches!(key, "depends-on" | "waits-for" | "after") && !seen.insert(key) {
            return Err(io::Error::other(format!("duplicate directive {key}")));
        }
        match key {
            "type" => service_type = Some(value),
            "command" => service.push_str(&format!("ExecStart={value}\n")),
            "pid-file" if value.starts_with('/') => service.push_str(&format!("PIDFile={value}\n")),
            "pid-file" => {
                return Err(io::Error::other(
                    "relative Dinit pid-file requires manual migration",
                ));
            }
            "working-dir" => {
                let directory = resolve_dinit_path(source_path, value, true)?;
                service.push_str(&format!("WorkingDirectory={}\n", directory.display()));
            }
            "run-as" => {
                if value.bytes().all(|byte| byte.is_ascii_digit()) {
                    return Err(io::Error::other(
                        "numeric Dinit run-as has inherited-group semantics that Rynit cannot preserve",
                    ));
                }
                service.push_str(&format!("User={value}\n"));
            }
            "env-file" => {
                let path = resolve_dinit_path(source_path, value, false)?;
                validate_dinit_environment_file(&path)?;
                let path = path
                    .to_str()
                    .ok_or_else(|| io::Error::other("Dinit env-file path is not UTF-8"))?;
                service.push_str(&format!("EnvironmentFile={}\n", unit_argument(path)));
            }
            "start-timeout" => service.push_str(&format!("TimeoutStartSec={value}s\n")),
            "stop-timeout" => service.push_str(&format!("TimeoutStopSec={value}s\n")),
            "restart" => {
                let policy = match value {
                    "yes" | "true" => "always",
                    "no" | "false" => "no",
                    "on-failure" => "on-failure",
                    _ => return Err(io::Error::other("unsupported Dinit restart policy")),
                };
                service.push_str(&format!("Restart={policy}\n"));
            }
            "restart-delay" => {
                let delay = dinit_restart_delay_ms(value)?;
                service.push_str(&format!("RestartSec={delay}ms\n"));
            }
            "depends-on" | "waits-for" | "after" => {
                let key = match key {
                    "depends-on" => "Requires",
                    "waits-for" => "Wants",
                    _ => "After",
                };
                unit.push_str(&format!("{key}={}\n", dinit_name(value)?));
            }
            _ => {
                return Err(io::Error::other(format!(
                    "unsupported Dinit directive {key}"
                )));
            }
        }
    }
    let kind = match service_type {
        Some("process") => "exec",
        Some("scripted") => "oneshot",
        Some("bgprocess") => "forking",
        _ => {
            return Err(io::Error::other(
                "Dinit migration supports explicit process, scripted and bgprocess services",
            ));
        }
    };
    if matches!(kind, "exec" | "forking") {
        if !seen.contains("restart") {
            // Dinit defaults process and bgprocess services to automatic restart.
            service.push_str("Restart=always\n");
        }
        if !seen.contains("restart-delay") {
            service.push_str("RestartSec=200ms\n");
        }
    }
    unit.push_str(&format!(
        "[Service]\nType={kind}\nNoNewPrivileges=no\n{service}"
    ));
    Ok((dinit_name(name)?, unit))
}

fn resolve_dinit_path(source_path: &Path, value: &str, directory: bool) -> io::Result<PathBuf> {
    let path = Path::new(value);
    let path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        source_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(path)
    };
    let resolved = fs::canonicalize(path)?;
    let metadata = fs::metadata(&resolved)?;
    let resolved_text = resolved
        .to_str()
        .ok_or_else(|| io::Error::other("Dinit path is not UTF-8"))?;
    if resolved_text.bytes().any(|byte| byte.is_ascii_control()) {
        return Err(io::Error::other(
            "Dinit path contains a control character unsupported by native unit syntax",
        ));
    }
    if directory && !metadata.is_dir() {
        return Err(io::Error::other("Dinit working-dir is not a directory"));
    }
    if !directory && !metadata.is_file() {
        return Err(io::Error::other("Dinit env-file is not a regular file"));
    }
    Ok(resolved)
}

fn validate_dinit_environment_file(path: &Path) -> io::Result<()> {
    const MAX_ENVIRONMENT_FILE_BYTES: u64 = 64 * 1024;
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file()
        || metadata.uid() != rustix::process::geteuid().as_raw()
        || metadata.mode() & 0o022 != 0
        || metadata.len() > MAX_ENVIRONMENT_FILE_BYTES
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Dinit env-file is not a bounded, manager-owned, non-writable regular file",
        ));
    }
    let mut contents = String::new();
    file.take(MAX_ENVIRONMENT_FILE_BYTES + 1)
        .read_to_string(&mut contents)?;
    if contents.len() as u64 > MAX_ENVIRONMENT_FILE_BYTES {
        return Err(io::Error::other("Dinit env-file grew beyond 64 KiB"));
    }
    for (index, line) in contents.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('!') {
            return Err(io::Error::other(format!(
                "Dinit env-file line {} uses !clear/!unset/!import, which needs manual migration",
                index + 1
            )));
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(io::Error::other(format!(
                "Dinit env-file line {} is not a simple assignment",
                index + 1
            )));
        };
        if !migration_environment_key(key.trim())
            || matches!(
                key.trim(),
                "RYNIT_NOTIFY_FD" | "RYNIT_LISTEN_FDS" | "RYNIT_WATCHDOG_USEC"
            )
            || value.trim() != value
            || value.contains(['\\', '\'', '"'])
        {
            return Err(io::Error::other(format!(
                "Dinit env-file line {} uses syntax or a reserved name that needs manual migration",
                index + 1
            )));
        }
    }
    Ok(())
}

fn migration_environment_key(key: &str) -> bool {
    let mut bytes = key.bytes();
    bytes
        .next()
        .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn unit_argument(value: &str) -> String {
    if value
        .bytes()
        .any(|byte| byte.is_ascii_whitespace() || byte == b'"' || byte == b'\\')
    {
        format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        value.to_owned()
    }
}

fn dinit_restart_delay_ms(value: &str) -> io::Result<u64> {
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || (value.contains('.') && fraction.is_empty())
        || !fraction.bytes().all(|byte| byte.is_ascii_digit())
        || fraction
            .as_bytes()
            .get(3..)
            .is_some_and(|digits| digits.iter().any(|&d| d != b'0'))
    {
        return Err(io::Error::other(
            "Dinit restart-delay must be a decimal number of seconds representable in milliseconds",
        ));
    }
    let seconds = whole
        .parse::<u64>()
        .map_err(|_| io::Error::other("Dinit restart-delay is too large"))?;
    let fractional = fraction
        .bytes()
        .take(3)
        .fold(0_u64, |value, digit| value * 10 + u64::from(digit - b'0'));
    let scale = match fraction.len().min(3) {
        0 => 1_000,
        1 => 100,
        2 => 10,
        _ => 1,
    };
    seconds
        .checked_mul(1_000)
        .and_then(|whole_ms| whole_ms.checked_add(fractional * scale))
        .filter(|delay| (1..=900_000).contains(delay))
        .ok_or_else(|| io::Error::other("Dinit restart-delay must be between 1ms and 900s"))
}

fn dinit_name(name: &str) -> io::Result<String> {
    let name = format!("{name}.service");
    if !valid_name(&name) || name.contains('@') {
        return Err(io::Error::other("unsupported Dinit name or template"));
    }
    Ok(name)
}

fn systemd(name: &str, input: &str) -> io::Result<String> {
    if !valid_name(name)
        || name.contains('@')
        || ![".service", ".target", ".socket", ".timer", ".path"]
            .iter()
            .any(|suffix| name.ends_with(suffix))
    {
        return Err(io::Error::other(
            "systemd migration supports service, target, socket, timer and path units without templates",
        ));
    }
    let mut section = "";
    let mut dependencies = BTreeSet::new();
    let mut ordered = BTreeSet::new();
    let mut kind = None;
    let mut retained = false;
    let mut remain_after_exit = None;
    let mut notify_access = None;
    let mut watchdog = None;
    let mut command = None;
    let mut stop_commands = Vec::new();
    let mut explicit_privileges = false;
    let mut output = String::new();
    for line in config_lines(input) {
        if line.starts_with('[') {
            let allowed = line == "[Unit]"
                || matches!(
                    (name.rsplit('.').next(), line),
                    (Some("service"), "[Service]")
                        | (Some("socket"), "[Socket]")
                        | (Some("timer"), "[Timer]")
                        | (Some("path"), "[Path]")
                );
            if !allowed {
                return Err(io::Error::other(format!(
                    "section {line} is not valid for {name}"
                )));
            }
            section = line;
            output.push_str(&format!("{line}\n"));
            continue;
        }
        let (key, value) = directive(line, false)?;
        let unexpanded = if section == "[Service]" && key == "ExecStop" {
            value.replace("${MAINPID}", "").replace("$MAINPID", "")
        } else {
            value.to_owned()
        };
        if unexpanded.contains(['$', '\\', '%']) {
            return Err(io::Error::other(format!(
                "review substitutions or escapes in {key}"
            )));
        }
        match (section, key) {
            ("[Unit]", "Requires" | "Wants") => dependencies.extend(value.split_ascii_whitespace()),
            ("[Unit]", "After") => ordered.extend(value.split_ascii_whitespace()),
            ("[Unit]", "ConditionPathExists") => {}
            ("[Unit]", "Description") => {}
            ("[Timer]", "OnCalendar") if !value.ends_with(" UTC") => {
                return Err(io::Error::other(
                    "OnCalendar needs explicit UTC to preserve wall-clock time",
                ));
            }
            (
                "[Timer]",
                "OnBootSec" | "OnActiveSec" | "OnUnitActiveSec" | "OnCalendar" | "Persistent"
                | "Unit",
            )
            | (
                "[Path]",
                "Unit" | "PathExists" | "PathExistsGlob" | "PathChanged" | "PathModified"
                | "DirectoryNotEmpty",
            ) => {}
            ("[Service]", "Type") => kind = Some(value),
            ("[Service]", "NotifyAccess") if value == "main" && notify_access.is_none() => {
                notify_access = Some(value);
                continue;
            }
            ("[Service]", "WatchdogSec") if watchdog.is_none() => {
                watchdog = Some(value);
                continue;
            }
            ("[Service]", "ExecStartPre" | "ExecStartPost" | "ExecStopPost") => {}
            ("[Service]", "ExecStop") => {
                if stop_commands.len() == 16 || !value.starts_with('/') {
                    return Err(io::Error::other(
                        "ExecStop migration requires at most 16 plain absolute executable commands",
                    ));
                }
                stop_commands.push(value);
                continue;
            }
            ("[Service]", "ExecStart") if command.is_none() => {
                command = Some(value);
                continue;
            }
            ("[Service]", "RemainAfterExit")
                if matches!(value, "yes" | "no") && remain_after_exit.is_none() =>
            {
                retained = value == "yes";
                remain_after_exit = Some(value);
                continue;
            }
            ("[Service]", "NoNewPrivileges") => explicit_privileges = true,
            ("[Service]", "Delegate") if matches!(value, "yes" | "no") => {}
            (
                "[Socket]",
                "ListenStream" | "ListenDatagram" | "Accept" | "Service" | "SocketMode" | "Backlog",
            ) if name.ends_with(".socket") => {}
            (
                "[Service]",
                "Environment"
                | "EnvironmentFile"
                | "WorkingDirectory"
                | "User"
                | "Group"
                | "SupplementaryGroups"
                | "TimeoutStartSec"
                | "TimeoutStopSec"
                | "Restart"
                | "RestartSec"
                | "TasksMax"
                | "PIDFile",
            ) => {}
            _ => {
                return Err(io::Error::other(format!(
                    "unsupported systemd directive {section} {key}"
                )));
            }
        }
        output.push_str(&format!("{key}={value}\n"));
    }
    if !dependencies.is_subset(&ordered) && !name.ends_with(".target") {
        return Err(io::Error::other(
            "service dependencies require explicit After ordering for safe conversion",
        ));
    }
    if name.ends_with(".socket") {
        if kind.is_some()
            || retained
            || remain_after_exit.is_some()
            || notify_access.is_some()
            || watchdog.is_some()
            || command.is_some()
            || !stop_commands.is_empty()
            || explicit_privileges
        {
            return Err(io::Error::other(
                "service directives cannot be migrated into a socket unit",
            ));
        }
    } else if name.ends_with(".service") {
        if !matches!(
            kind,
            Some("simple" | "exec" | "forking" | "notify" | "oneshot")
        ) {
            return Err(io::Error::other(
                "systemd migration supports Type=simple, Type=exec, Type=notify with main-process notification, Type=forking with PIDFile, and Type=oneshot",
            ));
        }
        if retained && kind != Some("oneshot") {
            return Err(io::Error::other(
                "RemainAfterExit is supported only for migrated oneshots",
            ));
        }
        if kind != Some("notify") && (notify_access.is_some() || watchdog.is_some()) {
            return Err(io::Error::other(
                "notification and watchdog migration require Type=notify",
            ));
        }
        output.push_str("[Service]\n");
        if !explicit_privileges {
            output.push_str("NoNewPrivileges=no\n");
        }
        if let Some(interval) = watchdog.filter(|value| !matches!(*value, "0" | "0s" | "0ms")) {
            output.push_str(&format!("WatchdogSec={interval}\n"));
        }
        if let Some(command) = command {
            if kind == Some("notify") {
                if !command.starts_with('/') {
                    return Err(io::Error::other(
                        "migrated notification services require a plain absolute executable path",
                    ));
                }
                output.push_str(&format!("ExecStart={NOTIFY_ADAPTER} -- {command}\n"));
            } else {
                output.push_str(&format!("ExecStart={command}\n"));
            }
        }
        if let Some(value) = remain_after_exit {
            output.push_str(&format!("RemainAfterExit={value}\n"));
        }
        for command in stop_commands {
            output.push_str(&format!("ExecStop={command}\n"));
        }
    } else if notify_access.is_some() || watchdog.is_some() || command.is_some() {
        return Err(io::Error::other(
            "service directives require a service unit",
        ));
    }
    Ok(output)
}

fn config_lines(input: &str) -> impl Iterator<Item = &str> {
    input
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with(['#', ';']))
}

fn directive(line: &str, colon: bool) -> io::Result<(&str, &str)> {
    let pos = line
        .find(|ch| ch == '=' || colon && ch == ':')
        .ok_or_else(|| {
            io::Error::other(format!("unsupported section or malformed directive {line}"))
        })?;
    Ok((line[..pos].trim(), line[pos + 1..].trim()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rynit::config::Kind;
    use rynit::config::Restart;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn migration_commands_default_to_a_loaded_staging_directory() {
        assert_eq!(select_output(true, None).unwrap(), None);
        assert_eq!(
            select_output(false, None).unwrap(),
            Some(PathBuf::from("/etc/rynit/migrated"))
        );
        let explicit = PathBuf::from("/var/tmp/rynit-import");
        assert_eq!(
            select_output(false, Some(explicit.clone())).unwrap(),
            Some(explicit)
        );
        assert!(select_output(true, Some(PathBuf::from("./units"))).is_err());
    }

    #[test]
    fn migration_output_must_be_new_and_trusted_directories_cannot_be_symlinks() {
        let root = std::env::temp_dir().join(format!(
            "rynit-migrate-paths-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let trusted = root.join("trusted");
        fs::create_dir(&trusted).unwrap();
        fs::set_permissions(&trusted, fs::Permissions::from_mode(0o700)).unwrap();
        let link = root.join("link");
        std::os::unix::fs::symlink(&trusted, &link).unwrap();
        let owner = rustix::process::geteuid().as_raw();
        assert!(validate_owned_directory(&trusted, owner).is_ok());
        assert!(validate_owned_directory(&link, owner).is_err());
        assert!(ensure_output_is_new(&root.join("new-output")).is_ok());
        assert!(ensure_output_is_new(&trusted).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn dinit_migration_preserves_process_restart_defaults_and_delays() {
        let (name, body) = dinit("daemon", "type=process\ncommand=/usr/bin/daemon\n").unwrap();
        assert!(body.contains("Restart=always\n"));
        assert!(body.contains("RestartSec=200ms\n"));
        let unit = Unit::parse(&name, &body, PathBuf::new()).unwrap();
        assert_eq!(unit.restart, Restart::Always);
        assert_eq!(unit.restart_delay_ms, 200);

        let (name, body) = dinit(
            "daemon",
            "type=bgprocess\ncommand=/usr/bin/daemon\npid-file=/run/daemon.pid\n",
        )
        .unwrap();
        assert!(body.contains("Type=forking\n"));
        assert!(body.contains("PIDFile=/run/daemon.pid\n"));
        assert!(body.contains("Restart=always\n"));
        assert!(body.contains("RestartSec=200ms\n"));
        let unit = Unit::parse(&name, &body, PathBuf::new()).unwrap();
        assert_eq!(unit.kind, Kind::Forking);
        assert_eq!(unit.pid_file.as_deref(), Some(Path::new("/run/daemon.pid")));
        assert_eq!(unit.restart, Restart::Always);
        assert_eq!(unit.restart_delay_ms, 200);

        let (name, body) = dinit(
            "daemon",
            "type=bgprocess\ncommand=/usr/bin/daemon\npid-file=/run/daemon.pid\nrestart=no\nrestart-delay=0.3750\n",
        )
        .unwrap();
        assert!(body.contains("Restart=no\n"));
        assert!(body.contains("RestartSec=375ms\n"));
        let unit = Unit::parse(&name, &body, PathBuf::new()).unwrap();
        assert_eq!(unit.restart, Restart::Never);
        assert_eq!(unit.restart_delay_ms, 375);

        let (_, body) = dinit(
            "daemon",
            "type=process\ncommand=/usr/bin/daemon\nrestart=yes\n",
        )
        .unwrap();
        assert!(body.contains("Restart=always\n"));

        assert!(
            dinit(
                "daemon",
                "type=process\ncommand=/usr/bin/daemon\nrestart-delay=0.0001\n",
            )
            .is_err()
        );
    }

    #[test]
    fn dinit_migration_preserves_named_credentials_and_resolves_paths() {
        let root = std::env::temp_dir().join(format!(
            "rynit dinit-migrate-paths-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        let environment = root.join("daemon.env");
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&environment)
            .unwrap();
        file.write_all(b"MODE=worker\nEMPTY=\n# retained comment\n")
            .unwrap();
        file.sync_all().unwrap();

        let uid = rustix::process::geteuid().as_raw();
        let passwd = fs::read_to_string("/etc/passwd").unwrap();
        let user = passwd
            .lines()
            .find_map(|line| {
                let fields: Vec<_> = line.split(':').collect();
                (fields.len() >= 3 && fields[2].parse::<u32>().ok() == Some(uid)).then(|| fields[0])
            })
            .expect("effective user has a passwd record");
        let source = root.join("daemon");
        let definition = format!(
            "type=process\ncommand=/usr/bin/daemon\nworking-dir=.\nrun-as={user}\nenv-file=daemon.env\n"
        );
        let (name, body) = dinit_from("daemon", &definition, &source).unwrap();
        assert!(body.contains(&format!("WorkingDirectory={}\n", root.display())));
        assert!(body.contains(&format!("User={user}\n")));
        assert!(body.contains(&format!("EnvironmentFile=\"{}\"\n", environment.display())));
        let unit = Unit::parse(&name, &body, source).unwrap();
        assert_eq!(unit.directory.as_deref(), Some(root.as_path()));
        assert_eq!(unit.environment_files[0].path, environment);
        assert_eq!(unit.uid, Some(uid));

        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn dinit_migration_refuses_environment_and_identity_semantics_it_cannot_preserve() {
        assert!(
            dinit(
                "daemon",
                "type=process\ncommand=/usr/bin/daemon\nrun-as=1234\n"
            )
            .unwrap_err()
            .to_string()
            .contains("inherited-group semantics")
        );

        let root = std::env::temp_dir().join(format!(
            "rynit-dinit-migrate-env-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        let environment = root.join("daemon.env");
        fs::write(&environment, "!clear\nMODE=worker\n").unwrap();
        fs::set_permissions(&environment, fs::Permissions::from_mode(0o600)).unwrap();
        let error = dinit_from(
            "daemon",
            "type=process\ncommand=/usr/bin/daemon\nenv-file=daemon.env\n",
            &root.join("daemon"),
        )
        .unwrap_err();
        assert!(error.to_string().contains("!clear/!unset/!import"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn migration_output_is_published_as_one_new_directory_without_overwrite() {
        let root = std::env::temp_dir().join(format!(
            "rynit-migrate-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        let output = root.join("native");
        let (name, body) = dinit(
            "daemon",
            "type=process\ncommand=/usr/bin/daemon --foreground\n",
        )
        .unwrap();
        let unit = Unit::parse(&name, &body, PathBuf::from("/source/daemon")).unwrap();
        let mut units = BTreeMap::new();
        units.insert(name.clone(), (body.clone(), unit));

        publish(&output, &units).unwrap();
        assert_eq!(fs::read_to_string(output.join(&name)).unwrap(), body);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);

        assert!(publish(&output, &units).is_err());
        assert_eq!(fs::read_to_string(output.join(&name)).unwrap(), body);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn systemd_migration_preserves_restart_conditions() {
        for (policy, expected) in [
            ("no", Restart::Never),
            ("on-failure", Restart::Failure),
            ("always", Restart::Always),
            ("on-success", Restart::Success),
            ("on-abnormal", Restart::Abnormal),
            ("on-abort", Restart::Abort),
            ("on-watchdog", Restart::Watchdog),
        ] {
            let body =
                format!("[Service]\nType=exec\nExecStart=/usr/bin/daemon\nRestart={policy}\n");
            let migrated = systemd("daemon.service", &body).unwrap();
            let unit = Unit::parse("daemon.service", &migrated, PathBuf::new()).unwrap();
            assert_eq!(unit.restart, expected, "policy {policy}");
        }
    }

    #[test]
    fn systemd_migration_preserves_restart_delay_and_exponential_base() {
        let migrated = systemd(
            "daemon.service",
            "[Service]\nType=exec\nExecStart=/usr/bin/daemon\nRestart=on-failure\nRestartSec=2s\n",
        )
        .unwrap();
        assert!(migrated.contains("RestartSec=2s\n"));
        let unit = Unit::parse("daemon.service", &migrated, PathBuf::new()).unwrap();
        assert_eq!(unit.restart, Restart::Failure);
        assert_eq!(unit.restart_delay_ms, 2_000);
    }

    #[test]
    fn systemd_migration_preserves_environment_file_order_and_optional_prefix() {
        let migrated = systemd(
            "daemon.service",
            "[Service]\nType=exec\nExecStart=/usr/bin/daemon\nEnvironmentFile=/etc/default/daemon\nEnvironmentFile=-/run/daemon.env\n",
        )
        .unwrap();
        assert!(migrated.contains("EnvironmentFile=/etc/default/daemon\n"));
        assert!(migrated.contains("EnvironmentFile=-/run/daemon.env\n"));
        assert!(
            migrated.find("EnvironmentFile=/etc/default/daemon")
                < migrated.find("EnvironmentFile=-/run/daemon.env")
        );
    }

    #[test]
    fn systemd_migration_preserves_named_service_credentials() {
        let migrated = systemd(
            "daemon.service",
            "[Service]\nType=exec\nExecStart=/usr/bin/daemon\nUser=worker\nGroup=workers\nSupplementaryGroups=audio render\n",
        )
        .unwrap();
        assert!(migrated.contains("User=worker\n"));
        assert!(migrated.contains("Group=workers\n"));
        assert!(migrated.contains("SupplementaryGroups=audio render\n"));
    }

    #[test]
    fn systemd_migration_preserves_bounded_cgroup_delegation() {
        let migrated = systemd(
            "worker.service",
            "[Service]\nType=exec\nExecStart=/usr/bin/worker\nUser=1234\nGroup=5678\nDelegate=yes\n",
        )
        .unwrap();
        let unit = Unit::parse("worker.service", &migrated, PathBuf::new()).unwrap();
        assert!(unit.delegate);
        assert!(migrated.contains("Delegate=yes\n"));
        assert!(
            systemd(
                "worker.service",
                "[Service]\nType=exec\nExecStart=/usr/bin/worker\nDelegate=cpu\n",
            )
            .is_err()
        );
    }

    #[test]
    fn systemd_migration_preserves_path_condition_order_and_negation() {
        let migrated = systemd(
            "daemon.service",
            "[Unit]\nConditionPathExists=/etc/daemon.conf\nConditionPathExists=!/run/disabled\n[Service]\nType=exec\nExecStart=/usr/bin/daemon\n",
        )
        .unwrap();
        assert!(migrated.contains("ConditionPathExists=/etc/daemon.conf\n"));
        assert!(migrated.contains("ConditionPathExists=!/run/disabled\n"));
        assert!(
            migrated.find("ConditionPathExists=/etc/daemon.conf")
                < migrated.find("ConditionPathExists=!/run/disabled")
        );
    }

    #[test]
    fn migration_preserves_main_process_notification_and_watchdog() {
        let name = "daemon.service";
        let unit = systemd(name, "[Service]\nExecStart=/usr/bin/daemon --foreground\nWatchdogSec=600ms\nType=notify\nNotifyAccess=main\n").unwrap();
        let unit = Unit::parse(name, &unit, PathBuf::new()).unwrap();
        assert_eq!(unit.kind, Kind::Notify);
        assert_eq!(unit.watchdog_ms, Some(600));
        assert_eq!(
            unit.command,
            [NOTIFY_ADAPTER, "--", "/usr/bin/daemon", "--foreground"]
        );

        for script in [
            "Type=notify\nNotifyAccess=all\nExecStart=/usr/bin/daemon",
            "Type=notify-reload\nExecStart=/usr/bin/daemon",
            "Type=notify\nExecStart=-/usr/bin/daemon",
            "Type=exec\nWatchdogSec=2s\nExecStart=/usr/bin/daemon",
        ] {
            assert!(systemd(name, &format!("[Service]\n{script}")).is_err());
        }
    }

    #[test]
    fn systemd_migration_preserves_repeated_exec_start_pre_commands() {
        let name = "daemon.service";
        let body = systemd(
            name,
            "[Service]\nType=exec\nExecStartPre=/usr/bin/install -d /run/example\nExecStartPre=/usr/bin/test -w /run/example\nExecStart=/usr/bin/daemon --foreground\n",
        )
        .unwrap();
        let unit = Unit::parse(name, &body, PathBuf::new()).unwrap();
        assert_eq!(
            unit.start_pre,
            [
                vec!["/usr/bin/install", "-d", "/run/example"],
                vec!["/usr/bin/test", "-w", "/run/example"]
            ]
        );
        for unsupported in [
            "[Service]\nType=exec\nExecStartPre=-/usr/bin/true\nExecStart=/usr/bin/daemon",
            "[Service]\nType=exec\nExecStartPre=relative-command\nExecStart=/usr/bin/daemon",
        ] {
            assert!(
                systemd(name, unsupported)
                    .and_then(|body| Unit::parse(name, &body, PathBuf::new()).map(|_| body))
                    .is_err()
            );
        }
    }

    #[test]
    fn systemd_migration_preserves_simple_and_exec_readiness_types() {
        for (service_type, expected_kind) in [("simple", Kind::Simple), ("exec", Kind::Exec)] {
            let name = "daemon.service";
            let body = systemd(
                name,
                &format!(
                    "[Service]\nType={service_type}\nExecStart=/usr/bin/daemon --foreground\n"
                ),
            )
            .unwrap();
            let unit = Unit::parse(name, &body, PathBuf::new()).unwrap();
            assert_eq!(unit.kind, expected_kind, "Type={service_type}");
        }
    }

    #[test]
    fn systemd_migration_preserves_stream_accept_socket_units() {
        let migrated = systemd(
            "echo.socket",
            "[Unit]\nDescription=Per-connection echo\nAfter=network.target\n[Socket]\nService=echo.service\nListenStream=unix:echo\nAccept=yes\nSocketMode=0660\nBacklog=32\n",
        )
        .unwrap();
        assert!(migrated.contains("[Socket]\n"));
        assert!(migrated.contains("ListenStream=unix:echo\n"));
        assert!(migrated.contains("Service=echo.service\n"));
        assert!(migrated.contains("Accept=yes\n"));
        assert!(migrated.contains("SocketMode=0660\n"));
        assert!(migrated.contains("Backlog=32\n"));
        let socket = Unit::parse("echo.socket", &migrated, PathBuf::new()).unwrap();
        let service = Unit::parse(
            "echo.service",
            "[Service]\nType=exec\nExecStart=/bin/cat\n",
            PathBuf::new(),
        )
        .unwrap();
        let graph = Graph::compile(vec![socket, service]).unwrap();
        let id = graph.lookup("echo.socket").unwrap();
        assert!(matches!(
            &graph.units[id].activation.as_ref().unwrap().trigger,
            rynit::config::Trigger::Socket(spec) if spec.accept && spec.backlog == 32
        ));

        for unsupported in [
            "[Socket]\nListenFIFO=/run/echo\n",
            "[Socket]\nListenDatagram=unix:echo\nAccept=yes\n",
        ] {
            assert!(
                systemd("echo.socket", unsupported)
                    .and_then(|body| Unit::parse("echo.socket", &body, PathBuf::new()))
                    .is_err()
            );
        }
        assert!(systemd("echo.socket", "[Service]\nType=exec\nExecStart=/bin/cat\n").is_err());
    }

    #[test]
    fn systemd_migration_preserves_repeated_exec_stop_post_commands() {
        let name = "daemon.service";
        let body = systemd(
            name,
            "[Service]\nType=exec\nExecStart=/usr/bin/daemon\nExecStopPost=/usr/bin/rm -f /run/example.pid\nExecStopPost=/usr/bin/rmdir /run/example\n",
        )
        .unwrap();
        let unit = Unit::parse(name, &body, PathBuf::new()).unwrap();
        assert_eq!(
            unit.stop_post,
            [
                vec!["/usr/bin/rm", "-f", "/run/example.pid"],
                vec!["/usr/bin/rmdir", "/run/example"]
            ]
        );
    }

    #[test]
    fn systemd_migration_preserves_exec_stop_and_oneshot_retention() {
        let name = "daemon.service";
        let body = systemd(
            name,
            "[Service]\nType=exec\nExecStart=/usr/bin/daemon\nExecStop=/usr/bin/kill -TERM ${MAINPID}\nExecStop=/usr/bin/rm -f /run/daemon.pid\n",
        )
        .unwrap();
        let unit = Unit::parse(name, &body, PathBuf::new()).unwrap();
        assert_eq!(
            unit.stop_command,
            [
                vec!["/usr/bin/kill", "-TERM", "${MAINPID}"],
                vec!["/usr/bin/rm", "-f", "/run/daemon.pid"]
            ]
        );

        let retained = systemd(
            "task.service",
            "[Service]\nType=oneshot\nExecStart=/usr/bin/true\nRemainAfterExit=yes\n",
        )
        .unwrap();
        assert!(retained.contains("RemainAfterExit=yes\n"));
        let oneshot = systemd(
            "task.service",
            "[Service]\nType=oneshot\nExecStart=/usr/bin/true\n",
        )
        .unwrap();
        assert!(!oneshot.contains("RemainAfterExit"));

        for unsupported in [
            "ExecStop=relative-command",
            "ExecStop=-/usr/bin/true",
            "ExecStop=/usr/bin/echo $UNSUPPORTED",
        ] {
            assert!(
                systemd(
                    name,
                    &format!("[Service]\nType=exec\nExecStart=/usr/bin/daemon\n{unsupported}\n")
                )
                .is_err()
            );
        }
    }

    #[test]
    fn systemd_migration_preserves_repeated_exec_start_post_commands() {
        let name = "daemon.service";
        let body = systemd(
            name,
            "[Service]\nType=exec\nExecStart=/usr/bin/daemon\nExecStartPost=/usr/bin/test -S /run/daemon.sock\nExecStartPost=/usr/bin/echo ready\n",
        )
        .unwrap();
        let unit = Unit::parse(name, &body, PathBuf::new()).unwrap();
        assert_eq!(
            unit.start_post,
            [
                vec!["/usr/bin/test", "-S", "/run/daemon.sock"],
                vec!["/usr/bin/echo", "ready"]
            ]
        );
    }

    #[test]
    fn migration_preserves_explicit_pid_file_handoff() {
        let (name, body) = dinit(
            "daemon",
            "type = bgprocess\ncommand = /usr/bin/daemon\npid-file = /var/run/example.pid\n",
        )
        .unwrap();
        let native = Unit::parse(&name, &body, PathBuf::new()).unwrap();
        assert_eq!(native.kind, Kind::Forking);
        assert_eq!(
            native.pid_file.as_deref(),
            Some(Path::new("/run/example.pid"))
        );

        let body = systemd(
            "daemon.service",
            "[Service]\nType=forking\nExecStart=/usr/bin/daemon\nPIDFile=example.pid\n",
        )
        .unwrap();
        let native = Unit::parse("daemon.service", &body, PathBuf::new()).unwrap();
        assert_eq!(native.kind, Kind::Forking);
        assert_eq!(
            native.pid_file.as_deref(),
            Some(Path::new("/run/example.pid"))
        );
    }

    #[test]
    fn migration_rejects_implicit_or_ambiguous_pid_files() {
        assert!(
            dinit(
                "daemon",
                "type=bgprocess\ncommand=/bin/true\npid-file=relative"
            )
            .is_err()
        );
        let body = systemd(
            "daemon.service",
            "[Service]\nType=forking\nExecStart=/bin/true",
        )
        .unwrap();
        assert!(Unit::parse("daemon.service", &body, PathBuf::new()).is_err());
        let body = systemd(
            "daemon.service",
            "[Service]\nType=forking\nPIDFile=/tmp/daemon.pid\nExecStart=/bin/true",
        )
        .unwrap();
        assert!(Unit::parse("daemon.service", &body, PathBuf::new()).is_err());
    }
    #[test]
    fn watcher_migration_validates_sections_clocks_and_targets() {
        let parse = |name: &str, text: &str| {
            let body = systemd(name, text)?;
            Unit::parse(name, &body, PathBuf::new())
        };
        let service = parse(
            "job.service",
            "[Service]\nType=exec\nExecStart=/usr/bin/true",
        )
        .unwrap();
        let timer = parse(
            "job.timer",
            "[Timer]\nOnCalendar=*-*-* 03:00:00 UTC\nPersistent=yes",
        )
        .unwrap();
        let path = parse(
            "input.path",
            "[Path]\nPathExists=/run/a\nPathModified=/run/b\nUnit=job.service",
        )
        .unwrap();
        Graph::compile(vec![service, timer, path]).unwrap();
        for (name, text) in [
            ("x.timer", "[Timer]\nOnCalendar=*-*-* 03:00:00"),
            ("x.timer", "[Timer]\nOnActiveSec=1s\nRandomizedDelaySec=4s"),
            ("x.path", "[Timer]\nOnActiveSec=1s"),
            ("x.path", "[Path]\nPathExists=relative"),
            ("x.target", "[Service]\nType=exec"),
        ] {
            assert!(parse(name, text).is_err(), "{text}");
        }
    }
}
