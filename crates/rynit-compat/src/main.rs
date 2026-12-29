use std::os::unix::process::CommandExt;
use std::process::{Command, ExitCode};

const COMMANDS: &[&str] = &[
    "status",
    "start",
    "stop",
    "restart",
    "reload",
    "reload-or-restart",
    "enable",
    "disable",
    "reset-failed",
    "mask",
    "unmask",
    "is-active",
    "is-enabled",
    "is-failed",
    "is-system-running",
    "list-units",
    "list-unit-files",
    "list-dependencies",
    "list-sockets",
    "list-timers",
    "show",
    "cat",
    "edit",
    "daemon-reload",
    "daemon-reexec",
    "get-default",
    "set-default",
    "isolate",
    "rescue",
    "emergency",
    "reboot",
    "poweroff",
    "halt",
    "suspend",
    "hibernate",
    "exit",
];

fn translate(arguments: impl IntoIterator<Item = String>) -> Result<Vec<String>, String> {
    let mut argv = Vec::new();
    let mut cmd = None;
    let mut operands = Vec::new();
    let mut options = true;
    let mut arguments = arguments.into_iter();
    while let Some(arg) = arguments.next() {
        if arg == "--" && options {
            options = false;
        } else if options && arg.starts_with('-') {
            match arg.as_str() {
                "--user" | "--system" | "--all" | "-a" | "--failed" | "--no-pager"
                | "--no-block" | "--quiet" | "-q" | "--now" | "--full" | "--json" => argv.push(arg),
                "--output=json" | "-ojson" | "-o=json" => argv.push("--json".into()),
                "--output=table" | "-otable" | "-o=table" => {}
                "--output" | "-o" => {
                    let value = arguments
                        .next()
                        .ok_or_else(|| format!("{} requires a value", arg))?;
                    match value.as_str() {
                        "json" => argv.push("--json".into()),
                        // rynctl's default list rendering is its table form.
                        "table" => {}
                        _ => return Err(format!("unsupported systemctl output format {value}")),
                    }
                }
                "--type" | "--state" => {
                    let value = arguments
                        .next()
                        .filter(|value| !value.starts_with('-'))
                        .ok_or_else(|| format!("{arg} requires a value"))?;
                    argv.push(format!("{arg}={value}"));
                }
                option if option.starts_with("--output=") => {
                    return Err(format!("unsupported systemctl output format {}", &arg[9..]));
                }
                option if option.starts_with("--type=") || option.starts_with("--state=") => {
                    argv.push(arg)
                }
                _ => return Err(format!("unsupported systemctl option {arg}")),
            }
        } else if cmd.is_none() {
            if !COMMANDS.contains(&arg.as_str()) {
                return Err(format!("unsupported systemctl command {arg}"));
            }
            cmd = Some(arg);
        } else {
            operands.push(arg);
        }
    }
    argv.push(cmd.unwrap_or_else(|| "list-units".into()));
    if !operands.is_empty() {
        argv.push("--".into());
        argv.extend(operands);
    }
    Ok(argv)
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.len() == 1 && matches!(args[0].as_str(), "-h" | "--help" | "--version") {
        println!(
            "Rynit systemctl compatibility shim {}",
            env!("CARGO_PKG_VERSION")
        );
        if args[0] != "--version" {
            println!("Supported commands: {}", COMMANDS.join(", "));
        }
        return ExitCode::SUCCESS;
    }
    match translate(args) {
        Ok(argv) => {
            let error = Command::new("/usr/bin/rynctl").args(argv).exec();
            eprintln!("systemctl (Rynit): {error}");
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("systemctl (Rynit): {error}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{COMMANDS, translate};

    #[test]
    fn reload_commands_translate_to_native_operations() {
        assert_eq!(
            translate(["--user".to_owned(), "reload".into(), "nginx.service".into()]).unwrap(),
            ["--user", "reload", "--", "nginx.service"]
        );
        assert_eq!(
            translate(["reload-or-restart".to_owned(), "nginx".into()]).unwrap(),
            ["reload-or-restart", "--", "nginx"]
        );
    }

    #[test]
    fn options_after_the_command_preserve_systemctl_argument_order() {
        assert_eq!(
            translate(["enable".into(), "--now".into(), "nginx".into()]).unwrap(),
            ["--now", "enable", "--", "nginx"]
        );
        assert_eq!(
            translate([
                "status".into(),
                "nginx".into(),
                "--user".into(),
                "--json".into()
            ])
            .unwrap(),
            ["--user", "--json", "status", "--", "nginx"]
        );
    }

    #[test]
    fn compatibility_preserves_all_36_supported_commands() {
        let expected = [
            "status",
            "start",
            "stop",
            "restart",
            "reload",
            "reload-or-restart",
            "enable",
            "disable",
            "reset-failed",
            "mask",
            "unmask",
            "is-active",
            "is-enabled",
            "is-failed",
            "is-system-running",
            "list-units",
            "list-unit-files",
            "list-dependencies",
            "list-sockets",
            "list-timers",
            "show",
            "cat",
            "edit",
            "daemon-reload",
            "daemon-reexec",
            "get-default",
            "set-default",
            "isolate",
            "rescue",
            "emergency",
            "reboot",
            "poweroff",
            "halt",
            "suspend",
            "hibernate",
            "exit",
        ];
        assert_eq!(COMMANDS, expected.as_slice());
        for command in expected {
            assert_eq!(translate([command.to_owned()]).unwrap(), [command]);
        }
    }

    #[test]
    fn output_options_accept_json_forms_and_reject_unknown_formats() {
        for option in ["-o", "--output"] {
            assert_eq!(
                translate([
                    option.to_owned(),
                    "json".into(),
                    "status".into(),
                    "nginx".into()
                ])
                .unwrap(),
                ["--json", "status", "--", "nginx"]
            );
        }
        for option in ["--output=json", "-ojson", "-o=json"] {
            assert_eq!(
                translate([option.to_owned(), "show".into(), "nginx".into()]).unwrap(),
                ["--json", "show", "--", "nginx"]
            );
        }
        for option in ["--output=table", "-otable", "-o=table"] {
            assert_eq!(
                translate([option.to_owned(), "list-units".into()]).unwrap(),
                ["list-units"]
            );
        }
        assert_eq!(
            translate(["--output".into(), "table".into(), "list-units".into()]).unwrap(),
            ["list-units"]
        );
        assert!(
            translate(["--output".into(), "verbose".into()])
                .unwrap_err()
                .contains("unsupported systemctl output format verbose")
        );
    }

    #[test]
    fn common_enable_now_and_unit_filters_reach_rynctl() {
        assert_eq!(
            translate([
                "--user".into(),
                "enable".into(),
                "--now".into(),
                "nginx.service".into()
            ])
            .unwrap(),
            ["--user", "--now", "enable", "--", "nginx.service"]
        );
        assert_eq!(
            translate([
                "--type=service".into(),
                "--state=failed".into(),
                "list-units".into()
            ])
            .unwrap(),
            ["--type=service", "--state=failed", "list-units"]
        );
        assert_eq!(
            translate(["list-units", "--type", "service", "--state", "failed"].map(str::to_owned))
                .unwrap(),
            ["--type=service", "--state=failed", "list-units"]
        );
        for args in [["--type", "--all"], ["--state", "--quiet"]] {
            assert!(
                translate(args.map(str::to_owned))
                    .unwrap_err()
                    .contains("requires a value")
            );
        }
    }
}
