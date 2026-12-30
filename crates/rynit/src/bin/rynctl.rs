use rynit::{config::unit_name, ipc};
use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::os::unix::process::CommandExt;
use std::process::{Command, ExitCode, Stdio};

#[derive(Default)]
struct Options {
    user: bool,
    quiet: bool,
    json: bool,
    nowait: bool,
    now: bool,
    all: bool,
    failed: bool,
    redact: bool,
    unit_type: Option<String>,
    state: Option<String>,
    argv: Vec<String>,
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code.into(),
        Err(err) => {
            eprintln!("rynctl: {err}");
            1.into()
        }
    }
}

fn usage() {
    println!(
        "Usage: rynctl [--system|--user] [OPTIONS] COMMAND [UNIT]\n\
        Commands: status, start, stop, restart, reload, reload-or-restart, reset-failed, is-active, is-failed, is-enabled,\n\
                  is-system-running, list-units, list-unit-files, list-dependencies, list-timers, list-sockets,\n\
                  show, cat, edit, daemon-reload, daemon-reexec, get-default, set-default, enable, disable, mask,
                  unmask, isolate, rescue, emergency, reboot, poweroff, halt, suspend, hibernate, exit\n\
        Optional helper commands (when installed): migrate, gaming\n\
        Options: --all, --failed, --type[=]service|target|timer|path|socket|mount|automount|swap|crypt, --state[=]STATE, --quiet,\n\
                 --no-block (start/stop/restart), --now (enable/disable), --json (status/show/list), --redact (cat), --no-pager, --full"
    );
}

fn parse_options<S: Into<OsString>>(
    arguments: impl IntoIterator<Item = S>,
) -> Result<Options, String> {
    let mut options = Options::default();
    let mut scan = true;
    let mut arguments = arguments.into_iter().map(|arg| {
        arg.into()
            .into_string()
            .map_err(|_| "arguments must be valid UTF-8".to_owned())
    });
    while let Some(arg) = arguments.next().transpose()? {
        if scan && arg == "--" {
            scan = false;
            continue;
        }
        if !scan || !arg.starts_with('-') {
            options.argv.push(arg);
            continue;
        }
        match arg.as_str() {
            "--help" | "-h" => return Err("help requested".into()),
            "--version" => return Err("version requested".into()),
            "--user" => options.user = true,
            "--system" => options.user = false,
            "--quiet" | "-q" => options.quiet = true,
            "--json" => options.json = true,
            "--redact" => options.redact = true,
            "--no-block" => options.nowait = true,
            "--now" => options.now = true,
            "--all" | "-a" => options.all = true,
            "--failed" => options.failed = true,
            "--no-pager" | "--full" => {}
            "--type" | "--state" => {
                let option = arg;
                let value = arguments
                    .next()
                    .transpose()?
                    .filter(|value| !value.starts_with('-'))
                    .ok_or_else(|| format!("{option} requires a value"))?;
                if option == "--type" {
                    options.unit_type = Some(value);
                } else {
                    options.state = Some(value);
                }
            }
            opt if opt.starts_with("--type=") => {
                options.unit_type = opt.strip_prefix("--type=").map(str::to_owned)
            }
            opt if opt.starts_with("--state=") => {
                options.state = opt.strip_prefix("--state=").map(str::to_owned)
            }
            _ => return Err(format!("unsupported option {arg}")),
        }
    }
    Ok(options)
}

fn run() -> io::Result<u8> {
    let mut arguments = std::env::args_os().skip(1);
    let first = arguments.next();
    let helper = match first.as_deref().and_then(|arg| arg.to_str()) {
        Some("migrate") => Some("rynit-migrate"),
        Some("gaming") => Some("rynit-gaming"),
        _ => None,
    };
    if let Some(helper) = helper {
        let error = Command::new(format!("/usr/lib/rynit/{helper}"))
            .args(arguments)
            .exec();
        return Err(io::Error::other(format!(
            "{helper} optional package: {error}"
        )));
    }
    let options = match parse_options(first.into_iter().chain(arguments)) {
        Ok(options) => options,
        Err(error) if error == "help requested" => {
            usage();
            return Ok(0);
        }
        Err(error) if error == "version requested" => {
            println!("rynctl {}", env!("CARGO_PKG_VERSION"));
            return Ok(0);
        }
        Err(error) => {
            eprintln!("rynctl: {error}");
            return Ok(2);
        }
    };
    let mut args = options.argv.iter().map(String::as_str);
    let command = args.next().unwrap_or("status");
    let name = args.next().map(unit_name);
    if args.next().is_some() {
        eprintln!("rynctl: expected one unit name");
        return Ok(2);
    }
    if options.redact && command != "cat" {
        eprintln!("rynctl: --redact is available only for cat");
        return Ok(2);
    }
    let default_target = match command {
        "rescue" => Some("rescue.target"),
        "emergency" => Some("emergency.target"),
        _ => None,
    };
    let arg = default_target.or(name.as_deref()).unwrap_or("");
    if command == "edit" {
        let Some(name) = name.as_deref() else {
            eprintln!("rynctl: edit requires one unit name");
            return Ok(2);
        };
        return edit_unit(&options, name);
    }
    if matches!(command, "suspend" | "hibernate") {
        if !sleep_request_allowed(&options, name.is_some()) {
            eprintln!("rynctl: {command} accepts only system-scope sleep requests");
            return Ok(2);
        }
        let mut loginctl = loginctl_sleep_command(command)?;
        if options.quiet {
            loginctl.stdout(Stdio::null());
        }
        return Err(loginctl.exec());
    }
    if options.now && !matches!(command, "enable" | "disable") {
        eprintln!("rynctl: --now is available for enable and disable");
        return Ok(2);
    }
    if matches!(command, "list-units" | "list-unit-files") && name.is_none() {
        return list(&options, command == "list-unit-files");
    }
    if matches!(command, "list-timers" | "list-sockets") && name.is_none() {
        return list_activation(&options, command);
    }
    let operation = match (command, name.is_some()) {
        ("status", false) if options.json => "summary-json",
        ("status", true) if options.json => "show-json",
        ("status", false) => "summary",
        (
            "status" | "cat" | "is-active" | "is-failed" | "is-enabled" | "reset-failed" | "enable"
            | "disable" | "mask" | "unmask" | "set-default",
            true,
        ) => command,
        ("reset-failed", false) => command,
        ("start", true) if options.nowait => "start-nowait",
        ("stop", true) if options.nowait => "stop-nowait",
        ("restart", true) if options.nowait => "restart-nowait",
        ("reload", true) if options.nowait => "reload-nowait",
        ("reload", true) => "reload",
        ("reload-or-restart", true) if options.nowait => "reload-or-restart-nowait",
        ("reload-or-restart", true) => "reload-or-restart",
        ("start" | "stop" | "restart", true) => command,
        ("isolate", true) => "isolate",
        ("rescue" | "emergency", false) => "isolate",
        ("show", true) if options.json => "show-json",
        ("show", true) => "show",
        ("list-dependencies", _) => "dependencies",
        (
            "daemon-reload" | "daemon-reexec" | "get-default" | "reboot" | "poweroff" | "halt"
            | "exit",
            false,
        ) => command,
        ("is-system-running", false) => "system-state",
        _ => {
            eprintln!("rynctl: unsupported command or arguments ({command})");
            return Ok(2);
        }
    };
    if options.json
        && !matches!(
            operation,
            "show-json" | "summary-json" | "list" | "list-files"
        )
    {
        eprintln!("rynctl: --json is available for status, show and list commands");
        return Ok(2);
    }
    let default;
    let arg = if operation == "dependencies" && name.is_none() {
        default = ipc::call(options.user, "get-default", "")?.body;
        default.trim()
    } else {
        arg
    };
    let mut response = ipc::call(options.user, operation, arg)?;
    if response.code == 0 && options.now {
        let action = match (command, options.nowait) {
            ("enable", false) => "start",
            ("enable", true) => "start-nowait",
            ("disable", false) => "stop",
            _ => "stop-nowait",
        };
        response = ipc::call(options.user, action, arg)?;
    }
    let body = if options.redact && command == "cat" && response.code == 0 {
        match rynit::config::try_redact_inline_environment(&response.body) {
            Ok(body) => body,
            Err(error) => {
                eprintln!("rynctl: could not safely redact unit output: {error}");
                return Ok(1);
            }
        }
    } else {
        response.body
    };
    if !options.quiet {
        if response.code == 0
            || matches!(
                command,
                "status" | "is-active" | "is-failed" | "is-enabled" | "is-system-running"
            ) && response.code < 4
        {
            io::stdout().write_all(body.as_bytes())?;
        } else {
            io::stderr().write_all(body.as_bytes())?;
        }
    }
    Ok(response.code)
}

fn edit_unit(options: &Options, unit: &str) -> io::Result<u8> {
    let unit = unit_name(unit);
    if !rynit::config::valid_name(&unit) {
        eprintln!("rynctl: invalid unit name");
        return Ok(2);
    }
    let response = ipc::call(options.user, "cat", &unit)?;
    if response.code != 0 {
        io::stderr().write_all(response.body.as_bytes())?;
        return Ok(response.code);
    }
    let Some((_, contents)) = response.body.split_once('\n') else {
        return Err(io::Error::other("manager returned malformed unit contents"));
    };
    let directory = if options.user {
        rynit::manager::user_config()?
    } else {
        "/etc/rynit/system".into()
    };
    fs::create_dir_all(&directory)?;
    let owner = rustix::process::geteuid().as_raw();
    let metadata = fs::symlink_metadata(&directory)?;
    if !metadata.is_dir() || metadata.uid() != owner || metadata.mode() & 0o022 != 0 {
        return Err(io::Error::other("unsafe unit edit directory"));
    }
    let path = directory.join(&unit);
    match OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(if options.user { 0o600 } else { 0o644 })
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(&path)
    {
        Ok(mut file) => {
            file.write_all(contents.as_bytes())?;
            file.sync_all()?;
            File::open(&directory)?.sync_all()?;
        }
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            let metadata = fs::symlink_metadata(&path)?;
            if !metadata.is_file() || metadata.uid() != owner || metadata.mode() & 0o022 != 0 {
                return Err(io::Error::other("unsafe unit edit file"));
            }
        }
        Err(error) => return Err(error),
    }

    let editor = std::env::var("VISUAL")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            std::env::var("EDITOR")
                .ok()
                .filter(|value| !value.trim().is_empty())
        })
        .unwrap_or_else(|| "vi".into());
    let mut command = parse_editor(&editor)?;
    let executable = command.remove(0);
    let status = Command::new(executable).args(command).arg(&path).status()?;
    if !status.success() {
        return Ok(status.code().unwrap_or(1).clamp(1, 255) as u8);
    }
    let metadata = fs::symlink_metadata(&path)?;
    if !metadata.is_file() || metadata.uid() != owner || metadata.mode() & 0o022 != 0 {
        return Err(io::Error::other("editor replaced unit with an unsafe file"));
    }
    let reload = ipc::call(options.user, "daemon-reload", "")?;
    if reload.code != 0 {
        io::stderr().write_all(reload.body.as_bytes())?;
        return Ok(reload.code);
    }
    if !options.quiet {
        println!("Edited {} and reloaded unit configuration.", path.display());
    }
    Ok(0)
}

fn parse_editor(editor: &str) -> io::Result<Vec<String>> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    let mut escaped = false;
    let mut active = false;
    for character in editor.chars() {
        if escaped {
            word.push(character);
            escaped = false;
            active = true;
        } else if character == '\\' && quote != Some('\'') {
            escaped = true;
            active = true;
        } else if matches!(character, '\'' | '"') {
            if quote == Some(character) {
                quote = None;
            } else if quote.is_none() {
                quote = Some(character);
            } else {
                word.push(character);
            }
            active = true;
        } else if character.is_whitespace() && quote.is_none() {
            if active {
                words.push(std::mem::take(&mut word));
                active = false;
            }
        } else {
            word.push(character);
            active = true;
        }
    }
    if escaped || quote.is_some() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "EDITOR contains an unfinished quote or escape",
        ));
    }
    if active {
        words.push(word);
    }
    if words.is_empty() || words[0].is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "EDITOR does not name an executable",
        ));
    }
    Ok(words)
}

fn list(options: &Options, files: bool) -> io::Result<u8> {
    if options.unit_type.as_deref().is_some_and(|s| {
        !matches!(
            s,
            "service"
                | "target"
                | "timer"
                | "path"
                | "socket"
                | "mount"
                | "automount"
                | "swap"
                | "crypt"
        )
    }) {
        eprintln!("rynctl: invalid unit type");
        return Ok(2);
    }
    let mut out = String::new();
    if options.json {
        out.push('[');
    }
    let mut first = true;
    let mut cursor = 0;
    loop {
        let res = ipc::call(
            options.user,
            if files { "list-files" } else { "list" },
            &cursor.to_string(),
        )?;
        if res.code != 0 {
            return Err(io::Error::other(res.body));
        }
        let count = res.body.lines().count();
        for line in res.body.lines() {
            let mut values = line.splitn(3, '\t');
            let (Some(unit), Some(state), Some(description)) =
                (values.next(), values.next(), values.next())
            else {
                return Err(io::Error::other("invalid listing response"));
            };
            let kind = unit.rsplit_once('.').map_or("", |(_, kind)| kind);
            if (!files
                && !options.all
                && !options.failed
                && options.state.is_none()
                && state == "inactive")
                || (options.failed && state != "failed")
                || options.state.as_deref().is_some_and(|s| s != state)
                || options.unit_type.as_deref().is_some_and(|s| s != kind)
            {
                continue;
            }
            if options.json {
                if !first {
                    out.push(',');
                }
                out.push_str("{\"unit\":");
                ipc::json_string(&mut out, unit);
                out.push_str(",\"state\":");
                ipc::json_string(&mut out, state);
                out.push_str(",\"description\":");
                ipc::json_string(&mut out, description);
                out.push('}');
                first = false;
            } else {
                let _ = writeln!(out, "{unit:<32} {state:<10} {description}");
            }
        }
        if count < 96 {
            break;
        }
        cursor += count;
    }
    if options.json {
        out.push_str("]\n");
    }
    if !options.quiet {
        print!("{out}");
    }
    Ok(0)
}

fn list_activation(options: &Options, command: &str) -> io::Result<u8> {
    let sockets = command == "list-sockets";
    let kind = if sockets { "socket" } else { "timer" };
    let mut cursor = 0;
    let mut out = String::new();
    if options.json {
        out.push('[');
    }
    let mut first = true;
    loop {
        let response = ipc::call(options.user, command, &cursor.to_string())?;
        if response.code != 0 {
            return Err(io::Error::other(response.body));
        }
        let mut rows = response.body.lines();
        let invalid = || io::Error::other("invalid activation listing response");
        let next: usize = rows
            .next()
            .and_then(|cursor| cursor.parse().ok())
            .ok_or_else(invalid)?;
        for row in rows {
            let fields: Vec<_> = row.split('\t').collect();
            let [unit, state, target, detail] = fields.as_slice() else {
                return Err(invalid());
            };
            if (!options.all && !options.failed && options.state.is_none() && *state == "inactive")
                || (options.failed && *state != "failed")
                || options
                    .state
                    .as_deref()
                    .is_some_and(|filter| filter != *state)
                || options
                    .unit_type
                    .as_deref()
                    .is_some_and(|filter| filter != kind)
            {
                continue;
            }
            let remaining = if sockets || *detail == "-" {
                None
            } else {
                Some(detail.parse::<u64>().map_err(io::Error::other)?)
            };
            if options.json {
                if !first {
                    out.push(',');
                }
                first = false;
                out.push_str("{\"unit\":");
                ipc::json_string(&mut out, unit);
                out.push_str(",\"state\":");
                ipc::json_string(&mut out, state);
                out.push_str(",\"activates\":");
                ipc::json_string(&mut out, target);
                if sockets {
                    out.push_str(",\"listen\":");
                    ipc::json_string(&mut out, detail);
                    out.push('}');
                } else {
                    let next_ms = remaining.map_or("null".into(), |ms| ms.to_string());
                    let _ = write!(out, ",\"next_ms\":{next_ms}}}");
                }
            } else if sockets {
                let _ = writeln!(out, "{unit:<28} {state:<10} {detail} {target}");
            } else {
                let next_ms = remaining.map_or("-".into(), |ms| format!("{ms}ms"));
                let _ = writeln!(out, "{unit:<28} {state:<10} {next_ms:>12} {target}");
            }
        }
        if next == 0 {
            break;
        }
        if next != cursor + 96 || next > 4096 {
            return Err(invalid());
        }
        cursor = next;
    }
    if options.json {
        out.push_str("]\n");
    }
    if !options.quiet {
        print!("{out}");
    }
    Ok(0)
}

fn sleep_request_allowed(options: &Options, has_unit: bool) -> bool {
    !options.user
        && !has_unit
        && !options.json
        && !options.nowait
        && !options.now
        && !options.all
        && !options.failed
        && options.unit_type.is_none()
        && options.state.is_none()
}

fn loginctl_sleep_command(operation: &str) -> io::Result<Command> {
    if !matches!(operation, "suspend" | "hibernate") {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "unsupported login-manager sleep operation",
        ));
    }
    let mut command = Command::new("loginctl");
    command.arg(operation);
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::{
        Options, loginctl_sleep_command, parse_editor, parse_options, sleep_request_allowed,
    };
    use std::ffi::OsStr;

    #[test]
    fn sleep_commands_delegate_to_elogind_loginctl() {
        for operation in ["suspend", "hibernate"] {
            let command = loginctl_sleep_command(operation).unwrap();
            assert_eq!(command.get_program(), OsStr::new("loginctl"));
            assert_eq!(
                command.get_args().collect::<Vec<_>>(),
                [OsStr::new(operation)]
            );
        }
    }

    #[test]
    fn sleep_commands_reject_unknown_operations() {
        assert!(loginctl_sleep_command("poweroff").is_err());
    }

    #[test]
    fn familiar_options_work_before_and_after_the_command() {
        let options = parse_options(
            ["--user", "enable", "--now", "nginx.service"]
                .into_iter()
                .map(str::to_owned),
        )
        .unwrap();
        assert!(options.user);
        assert!(options.now);
        assert_eq!(options.argv, ["enable", "nginx.service"]);

        let options = parse_options(
            ["start", "--no-block", "--quiet", "nginx"]
                .into_iter()
                .map(str::to_owned),
        )
        .unwrap();
        assert!(options.nowait);
        assert!(options.quiet);
        assert_eq!(options.argv, ["start", "nginx"]);

        let options =
            parse_options(["cat", "--redact", "worker.service"].map(str::to_owned)).unwrap();
        assert!(options.redact);
        assert_eq!(options.argv, ["cat", "worker.service"]);
    }

    #[test]
    fn option_terminator_preserves_following_arguments() {
        let options = parse_options(["show", "--", "--unknown"].map(str::to_owned)).unwrap();
        assert_eq!(options.argv, ["show", "--unknown"]);
        assert!(parse_options(["start", "--not-supported"].map(str::to_owned)).is_err());
    }

    #[test]
    fn type_and_state_filters_accept_separate_or_equals_values() {
        for arguments in [
            vec!["--type=service", "--state", "failed"],
            vec!["--type", "service", "--state=failed"],
        ] {
            let options = parse_options(arguments.into_iter().map(str::to_owned)).unwrap();
            assert_eq!(options.unit_type.as_deref(), Some("service"));
            assert_eq!(options.state.as_deref(), Some("failed"));
        }
        assert!(parse_options(["--type"].map(str::to_owned)).is_err());
        assert!(parse_options(["--state", "--quiet"].map(str::to_owned)).is_err());
    }

    #[test]
    fn non_utf8_arguments_return_an_error() {
        use std::os::unix::ffi::OsStringExt;
        let invalid = std::ffi::OsString::from_vec(vec![0xff]);
        for arguments in [
            vec![invalid.clone()],
            vec!["start".into(), invalid.clone()],
            vec!["--type".into(), invalid],
        ] {
            assert!(
                matches!(parse_options(arguments), Err(error) if error == "arguments must be valid UTF-8")
            );
        }
    }

    #[test]
    fn editor_arguments_support_quotes_and_reject_incomplete_input() {
        assert_eq!(
            parse_editor("code --wait 'file with spaces'").unwrap(),
            ["code", "--wait", "file with spaces"]
        );
        assert_eq!(
            parse_editor("editor a\\ b \"two words\"").unwrap(),
            ["editor", "a b", "two words"]
        );
        assert!(parse_editor("editor 'unfinished").is_err());
        assert!(parse_editor("editor trailing\\").is_err());
        assert!(parse_editor("  ").is_err());
    }

    #[test]
    fn sleep_requests_reject_user_scope_and_unrelated_unit_options() {
        let valid = Options::default();
        assert!(sleep_request_allowed(&valid, false));
        assert!(!sleep_request_allowed(&valid, true));

        let invalid = [
            Options {
                user: true,
                ..Options::default()
            },
            Options {
                now: true,
                ..Options::default()
            },
            Options {
                nowait: true,
                ..Options::default()
            },
            Options {
                json: true,
                ..Options::default()
            },
            Options {
                all: true,
                ..Options::default()
            },
            Options {
                failed: true,
                ..Options::default()
            },
            Options {
                unit_type: Some("service".into()),
                ..Options::default()
            },
            Options {
                state: Some("active".into()),
                ..Options::default()
            },
        ];
        assert!(
            invalid
                .iter()
                .all(|options| !sleep_request_allowed(options, false))
        );
    }
}
