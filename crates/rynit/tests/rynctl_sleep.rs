use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "rynctl-sleep-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn install_fake_loginctl(dir: &Path) -> PathBuf {
    let script = dir.join("loginctl");
    fs::write(
        &script,
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$RYNIT_SLEEP_TEST_TRACE\"\nprintf 'fake-loginctl-output\\n'\nexit 47\n",
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    script
}

fn run_rynctl(dir: &Path, trace: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_rynctl"))
        .args(args)
        .env("PATH", dir)
        .env("RYNIT_SLEEP_TEST_TRACE", trace)
        .output()
        .unwrap()
}

#[test]
fn suspend_and_hibernate_forward_to_loginctl_and_preserve_exit_status() {
    let temp = TempDir::new();
    install_fake_loginctl(temp.path());
    let trace = temp.path().join("args");

    for operation in ["suspend", "hibernate"] {
        let output = run_rynctl(temp.path(), &trace, &[operation]);
        assert_eq!(output.status.code(), Some(47));
        assert_eq!(
            fs::read_to_string(&trace).unwrap(),
            format!("{operation}\n")
        );
        assert_eq!(output.stdout, b"fake-loginctl-output\n");
    }
}

#[test]
fn quiet_sleep_hides_loginctl_stdout_but_keeps_its_status() {
    let temp = TempDir::new();
    install_fake_loginctl(temp.path());
    let trace = temp.path().join("args");

    let output = run_rynctl(temp.path(), &trace, &["--quiet", "suspend"]);
    assert_eq!(output.status.code(), Some(47));
    assert!(output.stdout.is_empty());
    assert_eq!(fs::read_to_string(&trace).unwrap(), "suspend\n");
}

#[test]
fn unsupported_sleep_scope_and_unit_options_fail_before_loginctl() {
    let temp = TempDir::new();
    install_fake_loginctl(temp.path());
    let trace = temp.path().join("args");

    for args in [
        vec!["--user", "suspend"],
        vec!["--now", "suspend"],
        vec!["--no-block", "hibernate"],
        vec!["--json", "suspend"],
        vec!["suspend", "example.service"],
    ] {
        let output = run_rynctl(temp.path(), &trace, &args);
        assert_eq!(output.status.code(), Some(2), "args: {args:?}");
        assert!(!trace.exists(), "loginctl invoked for args: {args:?}");
    }
}
