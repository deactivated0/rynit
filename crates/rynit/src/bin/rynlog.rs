use rynit::{
    config, ipc,
    log_protocol::{Batch, Cursor, Entry},
    log_store,
};
use std::io::{self, Write};
use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Default)]
struct Options {
    user: bool,
    json: bool,
    follow: bool,
    unit: Option<String>,
    errors: bool,
    since: u128,
    boot: Option<usize>,
    disk_usage: bool,
    vacuum: Option<u64>,
    vacuum_time: Option<Duration>,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) if err.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("rynlog: {err}");
            2.into()
        }
    }
}

fn options() -> io::Result<Option<Options>> {
    let mut options = Options::default();
    let mut args = std::env::args().skip(1).peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--user" => options.user = true,
            "--json" => options.json = true,
            "-f" | "--follow" => options.follow = true,
            "--disk-usage" => options.disk_usage = true,
            "-b" | "--boot" => {
                let offset = if args.peek().is_some_and(|arg| arg.parse::<i32>().is_ok()) {
                    args.next()
                        .and_then(|value| value.parse::<i32>().ok())
                        .unwrap_or(0)
                } else {
                    0
                };
                if offset > 0 {
                    return Err(io::Error::other("use 0 or a negative boot offset"));
                }
                options.boot = Some(offset.unsigned_abs() as usize);
            }
            "-u" | "--unit" => {
                let name = config::unit_name(
                    &args
                        .next()
                        .ok_or_else(|| io::Error::other("-u requires a unit"))?,
                );
                if !config::valid_name(&name) {
                    return Err(io::Error::other("invalid unit name"));
                }
                options.unit = Some(name);
            }
            "-p" => {
                if args.next().as_deref() != Some("err") {
                    return Err(io::Error::other("-p currently accepts err"));
                }
                options.errors = true;
            }
            "--since" => {
                options.since = parse_since(
                    &args
                        .next()
                        .ok_or_else(|| io::Error::other("--since requires a time"))?,
                )?
            }
            "--help" | "-h" => {
                println!(
                    "Usage: rynlog [--user] [-u UNIT] [-f] [-b [OFFSET]] [-p err] [--since TIME] [--json] [--disk-usage | --vacuum-size=SIZE | --vacuum-time=AGE]"
                );
                return Ok(None);
            }
            opt if opt.starts_with("--vacuum-size=") => {
                options.vacuum = Some(log_store::size(&opt[14..])?)
            }
            opt if opt.starts_with("--vacuum-time=") => {
                options.vacuum_time = Some(log_store::duration(&opt[14..])?)
            }
            _ => return Err(io::Error::other(format!("unsupported option {arg}"))),
        }
    }
    if options.follow && options.boot.is_some_and(|boot| boot > 0) {
        return Err(io::Error::other("past boots cannot be followed"));
    }
    Ok(Some(options))
}

fn run() -> io::Result<()> {
    let Some(options) = options()? else {
        return Ok(());
    };
    let dir = log_store::path(options.user)?;
    if options.vacuum.is_some() && options.vacuum_time.is_some() {
        return Err(io::Error::other(
            "choose either --vacuum-size or --vacuum-time",
        ));
    }
    if let Some(age) = options.vacuum_time {
        let (removed, remaining) = log_store::vacuum_age(&dir, age)?;
        println!("Removed {removed} bytes; {remaining} bytes remain");
        return Ok(());
    }
    if let Some(limit) = options.vacuum {
        let (removed, remaining) = log_store::vacuum(&dir, limit)?;
        println!("Removed {removed} bytes; {remaining} bytes remain");
        return Ok(());
    }
    if options.disk_usage {
        println!("{} bytes of archived logs", log_store::disk_usage(&dir)?);
        return Ok(());
    }
    let current = log_store::boot_id()?;
    let snapshot = log_store::snapshot(&dir)?;
    let mut boots = vec![current.as_str()];
    for boot in snapshot.iter().rev().map(|reader| reader.boot.as_str()) {
        if !boots.contains(&boot) {
            boots.push(boot);
        }
    }
    let selection = options
        .boot
        .or(options.follow.then_some(0))
        .map(|offset| {
            boots.get(offset).map(|id| (*id).to_owned()).ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, "requested boot is unavailable")
            })
        })
        .transpose()?;
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    let mut formatted = String::new();
    let mut line = String::new();
    let mut cursor = Cursor::default();
    let mut archive_exists = false;
    let mut response_buffer = Vec::new();
    for mut reader in snapshot {
        if selection.as_ref().is_some_and(|boot| boot != &reader.boot) {
            continue;
        }
        loop {
            match reader.next(&mut line) {
                Ok(Some(entry)) => {
                    archive_exists = true;
                    if reader.boot == current {
                        cursor = Cursor {
                            epoch: reader.epoch,
                            seq: entry.seq,
                        };
                    }
                    options.output(&entry, &reader.boot, &mut formatted, &mut stdout)?;
                }
                Ok(None) => break,
                Err(err) => {
                    eprintln!("rynlog: {err}");
                    break;
                }
            }
        }
    }
    if selection.as_ref().is_some_and(|boot| boot != &current) {
        return stdout.flush();
    }
    let mut upper = None;
    loop {
        let command = if options.follow && upper.is_some_and(|limit| cursor.seq >= limit) {
            stdout.flush()?;
            "logs-wait"
        } else {
            "logs-fetch"
        };
        let response = match ipc::call_into(
            options.user,
            command,
            &cursor.request(),
            &mut response_buffer,
        ) {
            Ok((0, body)) => body,
            Ok((_, body)) => return Err(io::Error::other(body.trim().to_owned())),
            Err(err)
                if !options.follow
                    && archive_exists
                    && matches!(
                        err.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                    ) =>
            {
                return stdout.flush();
            }
            Err(err) => return Err(err),
        };
        let batch = Batch::parse(response, cursor)?;
        if batch.lost > 0 {
            eprintln!(
                "rynlog: {} live log records are no longer retained",
                batch.lost
            );
        }
        if cursor.epoch != batch.epoch {
            cursor = Cursor {
                epoch: batch.epoch,
                seq: 0,
            };
        }
        let limit = if options.follow {
            batch.available
        } else {
            *upper.get_or_insert(batch.available)
        };
        upper = Some(limit);
        cursor.seq += batch.lost;
        for record in batch.records.lines() {
            let entry = Entry::parse(record)?;
            if entry.seq > limit {
                break;
            }
            options.output(&entry, &current, &mut formatted, &mut stdout)?;
            cursor.seq = entry.seq;
        }
        if !options.follow && cursor.seq >= limit {
            return stdout.flush();
        }
    }
}

impl Options {
    fn output(
        &self,
        entry: &Entry<'_>,
        boot: &str,
        buffer: &mut String,
        output: &mut impl Write,
    ) -> io::Result<()> {
        if self.unit.as_deref().is_none_or(|unit| entry.unit == unit)
            && (!self.errors || entry.priority == "err")
            && entry.timestamp_ms >= self.since
        {
            buffer.clear();
            entry.render(buffer, boot, self.json);
            output.write_all(buffer.as_bytes())?;
        }
        Ok(())
    }
}

fn parse_since(text: &str) -> io::Result<u128> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_millis();
    parse_since_at(text, now)
}

fn parse_since_at(text: &str, now: u128) -> io::Result<u128> {
    if text == "today" {
        // The system manager records wall time as Unix milliseconds. Resolve
        // the start of the caller's local day, including timezone changes.
        let seconds = libc::time_t::try_from(now / 1_000)
            .map_err(|_| io::Error::other("current time is outside the local calendar range"))?;
        // SAFETY: localtime_r writes a tm value into our initialized storage.
        unsafe {
            let mut local: libc::tm = std::mem::zeroed();
            if libc::localtime_r(&seconds, &mut local).is_null() {
                return Err(io::Error::last_os_error());
            }
            local.tm_hour = 0;
            local.tm_min = 0;
            local.tm_sec = 0;
            local.tm_isdst = -1;
            let midnight = libc::mktime(&mut local);
            if midnight == -1 {
                return Err(io::Error::other(
                    "local midnight is outside the calendar range",
                ));
            }
            return u128::try_from(midnight)
                .ok()
                .and_then(|seconds| seconds.checked_mul(1_000))
                .ok_or_else(|| {
                    io::Error::other("local midnight is outside the log timestamp range")
                });
        }
    }
    let mut words = text.split_ascii_whitespace();
    if let (Some(amount), Some(scale), Some("ago"), None) =
        (words.next(), words.next(), words.next(), words.next())
        && let Ok(amount) = amount.parse::<u128>()
    {
        let millis = match scale {
            "second" | "seconds" => 1_000,
            "minute" | "minutes" => 60_000,
            "hour" | "hours" => 3_600_000,
            "day" | "days" => 86_400_000,
            _ => 0,
        };
        if millis > 0 {
            return Ok(now.saturating_sub(amount.saturating_mul(millis)));
        }
    }
    Err(io::Error::other(
        "expected today or a relative time such as '1 hour ago'",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW_MS: u128 = 1_700_000_000_000;

    #[test]
    fn parses_documented_relative_times_without_allocating_a_word_list() {
        assert_eq!(
            parse_since_at("1 hour ago", NOW_MS).unwrap(),
            NOW_MS - 3_600_000
        );
        assert_eq!(
            parse_since_at("2 days ago", NOW_MS).unwrap(),
            NOW_MS - 172_800_000
        );
        assert_eq!(
            parse_since_at("90 seconds ago", NOW_MS).unwrap(),
            NOW_MS - 90_000
        );
        assert_eq!(parse_since_at("1 day ago", 10).unwrap(), 0);
    }

    #[test]
    fn today_resolves_local_midnight_and_rejects_unrepresentable_time() {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis();
        let since = parse_since_at("today", now).unwrap();
        let seconds = libc::time_t::try_from(now / 1_000).unwrap();
        // SAFETY: localtime_r writes to initialized storage and mktime accepts it.
        let expected = unsafe {
            let mut local: libc::tm = std::mem::zeroed();
            assert!(!libc::localtime_r(&seconds, &mut local).is_null());
            local.tm_hour = 0;
            local.tm_min = 0;
            local.tm_sec = 0;
            local.tm_isdst = -1;
            libc::mktime(&mut local)
        };
        assert_ne!(expected, -1);
        assert_eq!(since, u128::try_from(expected).unwrap() * 1_000);
        assert!(parse_since_at("today", u128::MAX).is_err());
    }

    #[test]
    fn rejects_malformed_or_unsupported_relative_times() {
        for value in [
            "hour ago",
            "-1 hour ago",
            "1 hour after",
            "1 fortnight ago",
            "1 hourss ago",
        ] {
            assert!(parse_since_at(value, NOW_MS).is_err(), "accepted {value:?}");
        }
    }
}
