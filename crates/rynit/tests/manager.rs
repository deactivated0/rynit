use rustix::net::{self, RecvFlags, SendFlags, SocketAddrUnix, SocketFlags};
use std::fs;
use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[path = "../examples/fixture/socket.rs"]
mod socket_fixture;

struct Session {
    root: PathBuf,
    child: Child,
}

impl Session {
    fn new() -> io::Result<Self> {
        Self::start(false)
    }

    fn start(learn: bool) -> io::Result<Self> {
        Self::with_args(if learn { &["--learn"] } else { &[] })
    }

    fn with_args(args: &[&str]) -> io::Result<Self> {
        Self::with_env(args, &[])
    }

    fn with_env(args: &[&str], env: &[(&str, &str)]) -> io::Result<Self> {
        Self::with_setup(args, env, |_| Ok(()))
    }

    fn with_setup(
        args: &[&str],
        env: &[(&str, &str)],
        setup: impl FnOnce(&Path) -> io::Result<()>,
    ) -> io::Result<Self> {
        Self::with_setup_and_nofile_limit(args, env, None, setup)
    }

    fn with_setup_and_nofile_limit(
        args: &[&str],
        env: &[(&str, &str)],
        nofile_limit: Option<u64>,
        setup: impl FnOnce(&Path) -> io::Result<()>,
    ) -> io::Result<Self> {
        static NEXT_SESSION: AtomicU64 = AtomicU64::new(0);
        let id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let sequence = NEXT_SESSION.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let root = std::env::temp_dir().join(format!("ryn-{pid:x}-{id:x}-{sequence:x}"));
        fs::DirBuilder::new().mode(0o700).create(&root)?;
        fs::create_dir(root.join("unit"))?;
        write(&root, "default.target", "[Unit]\nRequires=base.service\n");
        write(
            &root,
            "base.service",
            "[Service]\nType=oneshot\nExecStart=/usr/bin/true\n",
        );
        write(
            &root,
            "long.service",
            "[Service]\nExecStart=/usr/bin/sleep 30\nTimeoutStopSec=1s\n",
        );
        setup(&root)?;
        let mut command = Command::new(env!("CARGO_BIN_EXE_rynit"));
        if let Some(limit) = nofile_limit {
            // SAFETY: the pre-exec closure only sets a fixed resource limit
            // with a stack value before the new manager starts.
            unsafe {
                command.pre_exec(move || {
                    let limit = libc::rlimit {
                        rlim_cur: limit,
                        rlim_max: limit,
                    };
                    if libc::setrlimit(libc::RLIMIT_NOFILE, &limit) != 0 {
                        return Err(io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
        }
        if let Ok(mode) = std::env::var("RYNIT_TEST_LAUNCH") {
            command.args(["--launch", &mode]);
        }
        let child = command
            .args(args)
            .args(["--user", "--config"])
            .arg(root.join("unit"))
            .env("XDG_RUNTIME_DIR", &root)
            .env("XDG_STATE_HOME", root.join("state"))
            .envs(env.iter().copied())
            .stdin(Stdio::null())
            .spawn()?;
        let session = Self { root, child };
        let end = Instant::now() + Duration::from_secs(8);
        loop {
            if session
                .ctl(&["is-active", "default.target"])
                .status
                .success()
            {
                break;
            }
            if Instant::now() >= end {
                return Err(io::Error::other("user manager did not reach readiness"));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(session)
    }

    fn ctl(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_rynctl"))
            .arg("--user")
            .args(args)
            .env("XDG_RUNTIME_DIR", &self.root)
            .output()
            .unwrap()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.ctl(&["exit"]);
        let until = Instant::now() + Duration::from_secs(2);
        while self.child.try_wait().unwrap().is_none() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn write(root: &Path, unit: &str, content: &str) {
    fs::write(root.join("unit").join(unit), content).unwrap();
}

fn restart_count(session: &Session, unit: &str) -> u32 {
    let output = session.ctl(&["show", unit]);
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix("NRestarts=")?.parse().ok())
        .expect("show output contains NRestarts")
}

fn process_fd_count(pid: u32) -> usize {
    fs::read_dir(format!("/proc/{pid}/fd")).unwrap().count()
}

fn process_cpu_ticks(pid: u32) -> u64 {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    let fields = stat.rsplit_once(')').unwrap().1;
    let mut fields = fields.split_whitespace();
    for _ in 0..11 {
        fields.next().unwrap();
    }
    let user: u64 = fields.next().unwrap().parse().unwrap();
    let system: u64 = fields.next().unwrap().parse().unwrap();
    user + system
}

#[test]
fn idle_manager_does_not_busy_poll_the_event_loop() {
    let session = Session::new().unwrap();
    let pid = session.child.id();
    let before = process_cpu_ticks(pid);
    std::thread::sleep(Duration::from_secs(1));
    let consumed = process_cpu_ticks(pid).saturating_sub(before);
    assert!(
        consumed <= 2,
        "idle manager consumed {consumed} CPU ticks in one second"
    );
}

#[test]
fn status_json_reports_manager_summary_and_per_unit_properties() {
    let session = Session::new().unwrap();

    let summary = session.ctl(&["status", "--json"]);
    assert!(summary.status.success(), "{summary:?}");
    let summary = String::from_utf8(summary.stdout).unwrap();
    assert!(
        summary.starts_with('{') && summary.ends_with("}\n"),
        "{summary}"
    );
    for field in [
        "\"default_target\":\"default.target\"",
        "\"system_state\":\"running\"",
        "\"unit_count\":",
        "\"running_process_count\":",
    ] {
        assert!(summary.contains(field), "missing {field} from {summary}");
    }

    let unit = session.ctl(&["status", "--json", "default.target"]);
    assert!(unit.status.success(), "{unit:?}");
    let unit = String::from_utf8(unit.stdout).unwrap();
    assert!(unit.starts_with('{') && unit.ends_with("}\n"), "{unit}");
    assert!(unit.contains("\"Id\":\"default.target\""), "{unit}");
    assert!(unit.contains("\"ActiveState\":\"active\""), "{unit}");
}

#[test]
fn service_cpu_affinity_is_applied_before_exec() {
    let available = rustix::thread::sched_getaffinity(None).unwrap();
    let cpu = (0..rustix::thread::CpuSet::MAX_CPU)
        .find(|cpu| available.is_set(*cpu))
        .expect("the test process has at least one allowed CPU");
    let session = Session::new().unwrap();
    write(
        &session.root,
        "affinity.service",
        &format!("[Service]\nExecStart=/usr/bin/sleep 30\nCPUAffinity={cpu}\n"),
    );
    let reloaded = session.ctl(&["daemon-reload"]);
    assert!(reloaded.status.success(), "{reloaded:?}");

    let started = session.ctl(&["start", "affinity.service"]);
    assert!(started.status.success(), "{started:?}");
    let properties = String::from_utf8(session.ctl(&["show", "affinity.service"]).stdout).unwrap();
    let pid = properties
        .lines()
        .find_map(|line| line.strip_prefix("MainPID="))
        .expect("service has a main PID")
        .parse::<u32>()
        .unwrap();
    let status = fs::read_to_string(format!("/proc/{pid}/status")).unwrap();
    let allowed = status
        .lines()
        .find_map(|line| line.strip_prefix("Cpus_allowed_list:\t"))
        .expect("proc status includes the effective CPU mask");
    assert_eq!(allowed, cpu.to_string());

    let stopped = session.ctl(&["stop", "affinity.service"]);
    assert!(stopped.status.success(), "{stopped:?}");
}

#[test]
fn dependency_listing_includes_its_marker_within_the_byte_limit() {
    const CHAIN_UNITS: usize = 1_024;
    const OUTPUT_LIMIT: usize = 55 * 1024;
    // Keep the shared eight-second manager startup deadline separate from
    // this test's large-graph listing and truncation behavior.
    let session = Session::new().unwrap();
    for index in 0..CHAIN_UNITS {
        let definition = if index + 1 < CHAIN_UNITS {
            format!("[Unit]\nRequires=chain-{:04}.target\n", index + 1)
        } else {
            "[Unit]\n".to_owned()
        };
        write(
            &session.root,
            &format!("chain-{index:04}.target"),
            &definition,
        );
    }
    write(
        &session.root,
        "chain-root.target",
        "[Unit]\nRequires=chain-0000.target\n",
    );

    let reload = session.ctl(&["daemon-reload"]);
    assert!(reload.status.success(), "{reload:?}");
    let result = session.ctl(&["list-dependencies", "chain-root.target"]);
    assert!(result.status.success(), "{result:?}");
    let body = String::from_utf8(result.stdout).unwrap();
    assert!(body.len() <= OUTPUT_LIMIT, "{} bytes", body.len());
    assert!(body.ends_with("… listing limited\n"), "{body:?}");
}

#[test]
fn shipped_default_target_keeps_persistent_logging_opt_in() {
    let session = Session::with_setup(&[], &[], |root| {
        write(
            root,
            "default.target",
            include_str!("../../../services/system/default.target"),
        );
        write(
            root,
            "rynlogd.service",
            include_str!("../../../services/system/rynlogd.service"),
        );
        for name in ["local-fs", "hostname", "loopback"] {
            write(
                root,
                &format!("{name}.service"),
                "[Service]\nType=oneshot\nExecStart=/usr/bin/true\n",
            );
        }
        Ok(())
    })
    .unwrap();

    let status = session.ctl(&["status", "--json", "rynlogd.service"]);
    assert!(status.status.success(), "{status:?}");
    let status = String::from_utf8(status.stdout).unwrap();
    assert!(status.contains("\"Id\":\"rynlogd.service\""), "{status}");
    assert!(
        status.contains("\"ActiveState\":\"inactive\""),
        "persistent logger was started by default.target: {status}"
    );
    assert!(
        !session.root.join("state/rynit/log").exists(),
        "default.target created a persistent log archive"
    );
}

#[test]
fn status_and_properties_hide_inline_environment_values_and_cat_can_redact_them() {
    let session = Session::with_setup(&[], &[], |root| {
        write(
            root,
            "secret.service",
            "[Service]\nExecStart=/usr/bin/sleep 30\nEnvironment=RYNIT_TEST_TOKEN=unit-secret-value\n",
        );
        Ok(())
    })
    .unwrap();
    assert!(session.ctl(&["start", "secret.service"]).status.success());

    for args in [
        vec!["show", "secret.service"],
        vec!["show", "--json", "secret.service"],
        vec!["status", "secret.service"],
        vec!["status", "--json", "secret.service"],
    ] {
        let output = session.ctl(&args);
        assert!(output.status.success(), "{output:?}");
        let output = String::from_utf8(output.stdout).unwrap();
        assert!(
            !output.contains("unit-secret-value"),
            "diagnostic exposed the service environment: {output}"
        );
    }

    let plain = session.ctl(&["cat", "secret.service"]);
    assert!(plain.status.success(), "{plain:?}");
    let plain = String::from_utf8(plain.stdout).unwrap();
    assert!(plain.contains("RYNIT_TEST_TOKEN=unit-secret-value"));

    let redacted = session.ctl(&["cat", "--redact", "secret.service"]);
    assert!(redacted.status.success(), "{redacted:?}");
    let redacted = String::from_utf8(redacted.stdout).unwrap();
    assert!(
        redacted.contains("RYNIT_TEST_TOKEN=[REDACTED]"),
        "{redacted}"
    );
    assert!(!redacted.contains("unit-secret-value"), "{redacted}");
    assert!(session.ctl(&["stop", "secret.service"]).status.success());
}

#[test]
fn shutdown_stops_a_dependency_chain_in_reverse_order() {
    let mut session = Session::with_setup(&[], &[], |root| {
        let stop_log = root.join("stop-order");
        write(root, "default.target", "[Unit]\nRequires=c.service\n");
        for (name, dependency) in [
            ("a", None),
            ("b", Some("a.service")),
            ("c", Some("b.service")),
        ] {
            let requires = dependency.map_or_else(String::new, |unit| {
                format!("Requires={unit}\nAfter={unit}\n")
            });
            write(
                root,
                &format!("{name}.service"),
                &format!(
                    "[Unit]\n{requires}[Service]\nExecStart=/usr/bin/sleep 30\nExecStop=/usr/bin/sh -c 'echo {name} >> {}'\nTimeoutStopSec=2s\n",
                    stop_log.display()
                ),
            );
        }
        Ok(())
    })
    .unwrap();

    let exit = session.ctl(&["exit"]);
    assert!(exit.status.success(), "{exit:?}");
    let until = Instant::now() + Duration::from_secs(5);
    let status = loop {
        if let Some(status) = session.child.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < until, "manager did not finish shutdown");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(status.success(), "{status}");
    let stopped = fs::read_to_string(session.root.join("stop-order")).unwrap();
    assert_eq!(stopped.lines().collect::<Vec<_>>(), ["c", "b", "a"]);
}

#[test]
fn shutdown_waits_for_all_active_dependents_before_stopping_shared_dependencies() {
    let mut session = Session::with_setup(&[], &[], |root| {
        let stop_log = root.join("stop-order");
        write(root, "default.target", "[Unit]\nRequires=top.service\n");
        for (name, dependencies) in [
            ("base", ""),
            ("left", "Requires=base.service\nAfter=base.service\n"),
            ("right", "Requires=base.service\nAfter=base.service\n"),
            (
                "top",
                "Requires=left.service right.service\nAfter=left.service right.service\n",
            ),
        ] {
            write(
                root,
                &format!("{name}.service"),
                &format!(
                    "[Unit]\n{dependencies}[Service]\nExecStart=/usr/bin/sleep 30\nExecStop=/usr/bin/sh -c 'echo {name} >> {}'\nTimeoutStopSec=2s\n",
                    stop_log.display()
                ),
            );
        }
        Ok(())
    })
    .unwrap();

    let exit = session.ctl(&["exit"]);
    assert!(exit.status.success(), "{exit:?}");
    let until = Instant::now() + Duration::from_secs(5);
    let status = loop {
        if let Some(status) = session.child.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < until, "manager did not finish shutdown");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(status.success(), "{status}");
    let stopped = fs::read_to_string(session.root.join("stop-order")).unwrap();
    let order = stopped.lines().collect::<Vec<_>>();
    assert_eq!(order.first(), Some(&"top"));
    assert_eq!(order.last(), Some(&"base"));
    let mut middle = order[1..order.len() - 1].to_vec();
    middle.sort_unstable();
    assert_eq!(middle, ["left", "right"]);
}

#[test]
fn dependency_loss_propagates_through_a_diamond_without_repeated_stops() {
    let session = Session::with_setup(&[], &[], |root| {
        write(root, "root.service", "[Service]\nExecStart=/usr/bin/sleep 30\n");
        for (name, requirements) in [
            ("left", "Requires=root.service\nAfter=root.service\n"),
            ("right", "Requires=root.service\nAfter=root.service\n"),
            (
                "top",
                "Requires=left.service right.service\nAfter=left.service right.service\n",
            ),
        ] {
            write(
                root,
                &format!("{name}.service"),
                &format!(
                    "[Unit]\n{requirements}[Service]\nExecStart=/usr/bin/sleep 30\nTimeoutStopSec=1s\n"
                ),
            );
        }
        Ok(())
    })
    .unwrap();

    let start = session.ctl(&["start", "top"]);
    assert!(start.status.success(), "{start:?}");
    for unit in ["root", "left", "right", "top"] {
        assert!(
            session.ctl(&["is-active", unit]).status.success(),
            "{unit} did not reach active state"
        );
    }

    let stop = session.ctl(&["stop", "root"]);
    assert!(stop.status.success(), "{stop:?}");
    for unit in ["left", "right", "top"] {
        wait_for_failure(&session, unit);
        assert!(
            session.ctl(&["is-failed", unit]).status.success(),
            "{unit} was not failed after its required unit stopped"
        );
    }
    let summary = session.ctl(&["status", "--json"]);
    assert!(summary.status.success(), "{summary:?}");
}

#[test]
fn nested_socket_dependency_loss_preserves_outer_pending_dependents() {
    let session = Session::with_setup(&[], &[], |root| {
        write(root, "root.service", "[Service]\nExecStart=/usr/bin/sleep 30\n");
        write(
            root,
            "a-branch.service",
            "[Unit]\nRequires=root.service\nAfter=root.service\n[Service]\nExecStart=/usr/bin/sleep 30\n",
        );
        write(
            root,
            "a-top.service",
            "[Unit]\nRequires=a-branch.service\nAfter=a-branch.service\n[Service]\nExecStart=/usr/bin/sleep 30\n",
        );
        write(
            root,
            "z-socket.socket",
            "[Unit]\nRequires=root.service\nAfter=root.service\n[Socket]\nListenStream=unix:nested-loss.sock\n",
        );
        write(root, "z-socket.service", &fixture_service());
        write(
            root,
            "z-top.service",
            "[Unit]\nRequires=z-socket.service\nAfter=z-socket.service\n[Service]\nExecStart=/usr/bin/sleep 30\n",
        );
        Ok(())
    })
    .unwrap();

    let socket_start = session.ctl(&["start", "z-socket.socket"]);
    assert!(socket_start.status.success(), "{socket_start:?}");
    let path = session.root.join("rynit/sockets/nested-loss.sock");
    assert_eq!(
        socket_fixture::client("unix", path.to_str().unwrap()).unwrap(),
        "z-socket.socket"
    );
    let left_start = session.ctl(&["start", "a-top"]);
    assert!(left_start.status.success(), "{left_start:?}");
    let right_start = session.ctl(&["start", "z-top"]);
    assert!(right_start.status.success(), "{right_start:?}");

    let stop = session.ctl(&["stop", "root"]);
    assert!(stop.status.success(), "{stop:?}");
    for unit in ["a-top", "z-top"] {
        wait_for_failure(&session, unit);
        assert!(
            session.ctl(&["is-failed", unit]).status.success(),
            "{unit} was not failed after its required unit stopped"
        );
    }
}

fn wait_for_restarts(session: &Session, unit: &str) {
    let end = Instant::now() + Duration::from_secs(4);
    while Instant::now() < end {
        if restart_count(session, unit) > 0 {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("{unit} did not restart");
}

fn wait_for_failure(session: &Session, unit: &str) {
    let end = Instant::now() + Duration::from_secs(4);
    while Instant::now() < end {
        if session.ctl(&["is-failed", unit]).status.success() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("{unit} did not enter the failed state before timeout");
}

#[test]
fn restart_conditions_distinguish_success_failure_signal_and_watchdog() {
    let session = Session::new().unwrap();
    write(
        &session.root,
        "success-policy.service",
        "[Service]\nExecStart=/usr/bin/sleep 0.05\nRestart=on-success\n",
    );
    write(
        &session.root,
        "failure-policy.service",
        "[Service]\nExecStart=/usr/bin/sleep 0.05\nRestart=on-failure\n",
    );
    write(
        &session.root,
        "abnormal-policy.service",
        "[Service]\nExecStart=/usr/bin/sh -c 'sleep 0.05; kill -TERM $$'\nRestart=on-abnormal\n",
    );
    write(
        &session.root,
        "abort-policy.service",
        "[Service]\nExecStart=/usr/bin/sh -c 'sleep 0.05; kill -TERM $$'\nRestart=on-abort\n",
    );
    write(
        &session.root,
        "watchdog-policy.service",
        "[Service]\nType=notify\nExecStart=/usr/bin/python3 -c 'import os,socket,time; s=socket.socket(fileno=int(os.environ[\"RYNIT_NOTIFY_FD\"])); s.send(b\"READY=1\"); time.sleep(30)'\nWatchdogSec=500ms\nRestart=on-watchdog\n",
    );
    let reload = session.ctl(&["daemon-reload"]);
    assert!(reload.status.success(), "{reload:?}");

    for unit in [
        "success-policy",
        "failure-policy",
        "abnormal-policy",
        "abort-policy",
        "watchdog-policy",
    ] {
        let start = session.ctl(&["start", unit]);
        assert!(start.status.success(), "{unit}: {start:?}");
    }

    for unit in [
        "success-policy",
        "abnormal-policy",
        "abort-policy",
        "watchdog-policy",
    ] {
        wait_for_restarts(&session, unit);
        let stop = session.ctl(&["stop", unit]);
        assert!(stop.status.success(), "{unit}: {stop:?}");
    }
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(restart_count(&session, "failure-policy"), 0);
    assert!(session.ctl(&["stop", "failure-policy"]).status.success());
}

#[test]
fn watchdog_refresh_extends_deadline_until_heartbeats_stop() {
    let session = Session::new().unwrap();
    let marker = session.root.join("heartbeats-complete");
    let release = session.root.join("stop-heartbeats");
    let unit = r#"[Service]
Type=notify
ExecStart=/usr/bin/python3 -c 'import os,socket,time; root=os.environ["XDG_RUNTIME_DIR"]; s=socket.socket(fileno=int(os.environ["RYNIT_NOTIFY_FD"])); s.send(b"READY=1"); [(time.sleep(0.1),s.send(b"WATCHDOG=1")) for _ in range(35)]; open(os.path.join(root,"heartbeats-complete"),"w").close(); [(time.sleep(0.1),s.send(b"WATCHDOG=1")) for _ in iter(lambda: os.path.exists(os.path.join(root,"stop-heartbeats")), True)]; time.sleep(30)'
WatchdogSec=3s
"#;
    write(&session.root, "heartbeat.service", unit);
    assert!(session.ctl(&["daemon-reload"]).status.success());
    assert!(session.ctl(&["start", "heartbeat"]).status.success());

    let end = Instant::now() + Duration::from_secs(15);
    while !marker.exists() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(marker.exists(), "service did not complete its heartbeats");
    assert!(session.ctl(&["is-active", "heartbeat"]).status.success());
    fs::write(release, b"").unwrap();
    let end = Instant::now() + Duration::from_secs(8);
    while Instant::now() < end {
        if session.ctl(&["is-failed", "heartbeat"]).status.success() {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("heartbeat service did not fail after heartbeats stopped");
}

#[test]
fn restart_storm_stops_at_budget_and_manager_remains_responsive() {
    let session = Session::new().unwrap();
    write(
        &session.root,
        "failed-a.service",
        "[Service]\nType=simple\nExecStart=/usr/bin/false\nRestart=on-failure\nRestartSec=1ms\n",
    );
    write(
        &session.root,
        "failed-b.service",
        "[Service]\nType=oneshot\nExecStart=/usr/bin/false\n",
    );
    write(
        &session.root,
        "restart-storm.service",
        "[Service]\nType=simple\nExecStart=/usr/bin/false\nRestart=on-failure\nRestartSec=1ms\n",
    );
    let reload = session.ctl(&["daemon-reload"]);
    assert!(reload.status.success(), "{reload:?}");

    let _ = session.ctl(&["start", "failed-a"]);
    wait_for_failure(&session, "failed-a");
    assert_eq!(restart_count(&session, "failed-a"), 6);
    let reset_one = session.ctl(&["reset-failed", "failed-a"]);
    assert!(reset_one.status.success(), "{reset_one:?}");
    assert!(!session.ctl(&["is-failed", "failed-a"]).status.success());
    assert_eq!(restart_count(&session, "failed-a"), 0);

    let _ = session.ctl(&["start", "failed-b"]);
    wait_for_failure(&session, "failed-b");
    let start = session.ctl(&["start", "restart-storm"]);
    assert!(start.status.success(), "{start:?}");
    wait_for_failure(&session, "restart-storm");
    assert_eq!(restart_count(&session, "restart-storm"), 6);

    let summary = session.ctl(&["status", "--json"]);
    assert!(summary.status.success(), "{summary:?}");
    let summary = String::from_utf8(summary.stdout).unwrap();
    assert!(
        summary.starts_with('{') && summary.ends_with("}\n") && summary.contains("\"unit_count\":"),
        "manager returned an invalid status after restart storm: {summary}"
    );

    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(restart_count(&session, "restart-storm"), 6);
    let reset = session.ctl(&["reset-failed"]);
    assert!(reset.status.success(), "{reset:?}");
    for unit in ["failed-a", "failed-b", "restart-storm"] {
        assert!(
            !session.ctl(&["is-failed", unit]).status.success(),
            "{unit} remained failed after reset-failed"
        );
    }
    assert_eq!(restart_count(&session, "restart-storm"), 0);
}

#[test]
fn restart_budget_resets_after_a_stable_run() {
    let session = Session::new().unwrap();
    write(
        &session.root,
        "stable-restart.service",
        "[Service]\nType=simple\nExecStart=/usr/bin/sleep 0.2\n\
         Restart=always\nRestartSec=1ms\nRestartLimitBurst=1\n\
         RestartResetSec=1ms\nTimeoutStopSec=1s\n",
    );
    let reload = session.ctl(&["daemon-reload"]);
    assert!(reload.status.success(), "{reload:?}");
    let start = session.ctl(&["start", "stable-restart"]);
    assert!(start.status.success(), "{start:?}");

    let end = Instant::now() + Duration::from_secs(8);
    loop {
        let active = session.ctl(&["is-active", "stable-restart"]);
        if active.status.success() && restart_count(&session, "stable-restart") >= 2 {
            break;
        }
        assert!(
            Instant::now() < end,
            "stable restart budget did not recover: stdout={} stderr={}",
            String::from_utf8_lossy(&active.stdout),
            String::from_utf8_lossy(&active.stderr)
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let stop = session.ctl(&["stop", "stable-restart"]);
    assert!(stop.status.success(), "{stop:?}");
}

#[test]
fn default_async_launch_reports_exec_failure_and_preserves_rapid_oneshot_success() {
    let session = Session::new().unwrap();
    write(
        &session.root,
        "bad.service",
        "[Service]\nType=exec\nExecStart=/run/rynit-tests-nonexistent/daemon\n",
    );
    write(
        &session.root,
        "dependent.service",
        "[Unit]\nRequires=bad.service\n[Service]\nType=oneshot\nExecStart=/usr/bin/true\n",
    );
    write(
        &session.root,
        "quick.service",
        "[Service]\nType=oneshot\nExecStart=/usr/bin/true\n",
    );
    let reloaded = session.ctl(&["daemon-reload"]);
    assert!(reloaded.status.success(), "{reloaded:?}");
    assert!(!session.ctl(&["start", "dependent"]).status.success());
    let result = session.ctl(&["show", "bad"]);
    assert!(
        String::from_utf8(result.stdout)
            .unwrap()
            .contains("Result=spawn: No such file or directory")
    );
    for _ in 0..24 {
        let started = session.ctl(&["restart", "quick"]);
        assert!(
            started.status.success(),
            "{}",
            String::from_utf8_lossy(&started.stderr)
        );
    }
}

#[test]
fn waiting_jobs_keep_dependency_counts_across_reload_and_release_soft_failures() {
    // The FIFO gate blocks one launch slot while this test checks that an
    // independent soft dependency can fail. Set two slots explicitly because
    // a one-CPU affinity otherwise makes the default scheduler serialize them.
    let session = Session::with_args(&["--jobs", "2"]).unwrap();
    let gate = session.root.join("release");
    let output = session.root.join("after-ready");
    assert!(
        Command::new("mkfifo")
            .arg(&gate)
            .status()
            .unwrap()
            .success()
    );
    // Linux opens a FIFO read/write without waiting for the service reader.
    let mut release = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&gate)
        .unwrap();
    write(
        &session.root,
        "gate.service",
        &format!(
            "[Service]\nType=oneshot\nExecStart=/usr/bin/sh -c 'read -r signal < {}'\n",
            gate.display(),
        ),
    );
    write(
        &session.root,
        "soft.service",
        "[Service]\nType=oneshot\nExecStart=/usr/bin/false\n",
    );
    write(
        &session.root,
        "after.service",
        &format!(
            "[Unit]\nRequires=gate.service\nWants=soft.service\n[Service]\nType=oneshot\nExecStart=/usr/bin/touch {}\n",
            output.display(),
        ),
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    assert!(
        session
            .ctl(&["--no-block", "start", "after"])
            .status
            .success()
    );
    wait_for_failure(&session, "soft");

    write(
        &session.root,
        "aaa.target",
        "[Unit]\nDescription=New index\n",
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    let blocked = session.ctl(&["show", "after"]);
    assert!(String::from_utf8_lossy(&blocked.stdout).contains("ActiveState=waiting"));
    assert!(!output.exists());

    use std::io::Write;
    release.write_all(b"ready\n").unwrap();
    let end = Instant::now() + Duration::from_secs(4);
    while !output.exists() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(output.exists());
}

#[test]
fn oneshot_default_readiness_and_exec_stop_ordering_are_systemd_compatible() {
    let session = Session::new().unwrap();
    let events = session.root.join("lifecycle-events");
    let dependent = session.root.join("oneshot-dependent-ran");
    write(
        &session.root,
        "short.service",
        "[Service]\nType=oneshot\nExecStart=/usr/bin/true\n",
    );
    write(
        &session.root,
        "short-dependent.service",
        &format!(
            "[Unit]\nRequires=short.service\nAfter=short.service\n[Service]\nType=oneshot\nExecStart=/usr/bin/touch {}\n",
            dependent.display()
        ),
    );
    write(
        &session.root,
        "retained.service",
        &format!(
            "[Service]\nType=oneshot\nRemainAfterExit=yes\nExecStart=/usr/bin/sh -c 'echo retained-start >> {}'\nExecStop=/usr/bin/sh -c 'echo retained-stop >> {}'\n",
            events.display(),
            events.display()
        ),
    );
    write(
        &session.root,
        "hooked.service",
        &format!(
            "[Service]\nExecStart=/usr/bin/sh -c 'trap \"echo main-stop >> {}\" TERM; while :; do sleep 0.02; done'\nExecStop=/usr/bin/sh -c 'echo $MAINPID hook-one >> {}'\nExecStop=/usr/bin/sh -c 'echo hook-two >> {}'\nTimeoutStopSec=2s\n",
            events.display(),
            events.display(),
            events.display()
        ),
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());

    let start = session.ctl(&["start", "short"]);
    assert!(start.status.success(), "{start:?}");
    assert!(
        !session.ctl(&["is-active", "short"]).status.success(),
        "a successful default oneshot must become inactive"
    );
    let start = session.ctl(&["start", "short-dependent"]);
    assert!(start.status.success(), "{start:?}");
    assert!(
        dependent.exists(),
        "a completed oneshot dependency must succeed"
    );

    let start = session.ctl(&["start", "retained"]);
    assert!(start.status.success(), "{start:?}");
    assert!(session.ctl(&["is-active", "retained"]).status.success());
    let stop = session.ctl(&["stop", "retained"]);
    assert!(stop.status.success(), "{stop:?}");
    assert!(!session.ctl(&["is-active", "retained"]).status.success());

    let start = session.ctl(&["start", "hooked"]);
    assert!(start.status.success(), "{start:?}");
    let stop = session.ctl(&["stop", "hooked"]);
    assert!(stop.status.success(), "{stop:?}");
    let observed = fs::read_to_string(&events).unwrap();
    let lines = observed.lines().collect::<Vec<_>>();
    assert_eq!(lines[0], "retained-start");
    assert_eq!(lines[1], "retained-stop");
    let main_pid = lines[2]
        .split_ascii_whitespace()
        .next()
        .expect("ExecStop should receive MAINPID")
        .parse::<u32>()
        .expect("MAINPID should be numeric");
    assert!(main_pid > 1);
    assert_eq!(&lines[2..], [lines[2], "hook-two", "main-stop"]);
}

#[test]
fn exec_stop_failures_and_timeouts_do_not_leave_the_main_process_running() {
    let session = Session::new().unwrap();
    write(
        &session.root,
        "stop-fails.service",
        "[Service]\nExecStart=/usr/bin/sleep 30\nExecStop=/usr/bin/false\nTimeoutStopSec=1s\n",
    );
    write(
        &session.root,
        "stop-times-out.service",
        "[Service]\nExecStart=/usr/bin/sleep 30\nExecStop=/usr/bin/sleep 5\nTimeoutStopSec=100ms\n",
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());

    assert!(session.ctl(&["start", "stop-fails"]).status.success());
    let failed_stop = session.ctl(&["stop", "stop-fails"]);
    assert!(!failed_stop.status.success(), "{failed_stop:?}");
    assert_eq!(
        session.ctl(&["is-active", "stop-fails"]).status.code(),
        Some(3)
    );
    assert!(session.ctl(&["is-failed", "stop-fails"]).status.success());
    assert!(
        String::from_utf8_lossy(&session.ctl(&["show", "stop-fails"]).stdout)
            .contains("ExecStop exited with status 1")
    );
    assert!(
        session
            .ctl(&["reset-failed", "stop-fails"])
            .status
            .success()
    );

    assert!(session.ctl(&["start", "stop-times-out"]).status.success());
    let before = Instant::now();
    let timed_out = session.ctl(&["stop", "stop-times-out"]);
    assert!(!timed_out.status.success(), "{timed_out:?}");
    assert!(before.elapsed() < Duration::from_secs(2));
    assert_eq!(
        session.ctl(&["is-active", "stop-times-out"]).status.code(),
        Some(3)
    );
    assert!(
        session
            .ctl(&["is-failed", "stop-times-out"])
            .status
            .success()
    );
    assert!(
        String::from_utf8_lossy(&session.ctl(&["show", "stop-times-out"]).stdout)
            .contains("ExecStop timed out")
    );
}

#[test]
fn simple_and_exec_types_have_distinct_exec_failure_semantics() {
    let session = Session::with_args(&["--launch", "async"]).unwrap();
    let exec_marker = session.root.join("exec-dependent-ran");
    write(
        &session.root,
        "simple.service",
        "[Service]\nType=simple\nExecStart=/run/rynit-tests-nonexistent/simple-daemon\n",
    );
    write(
        &session.root,
        "exec.service",
        "[Service]\nType=exec\nExecStart=/run/rynit-tests-nonexistent/exec-daemon\n",
    );
    write(
        &session.root,
        "exec-dependent.service",
        &format!(
            "[Unit]\nRequires=exec.service\nAfter=exec.service\n[Service]\nType=oneshot\nExecStart=/usr/bin/touch {}\n",
            exec_marker.display()
        ),
    );
    let reloaded = session.ctl(&["daemon-reload"]);
    assert!(reloaded.status.success(), "{reloaded:?}");

    let simple_start = session.ctl(&["start", "simple"]);
    assert!(simple_start.status.success(), "{simple_start:?}");
    assert!(
        String::from_utf8(session.ctl(&["show", "simple"]).stdout)
            .unwrap()
            .contains("Type=simple")
    );

    let exec_start = session.ctl(&["start", "exec-dependent"]);
    assert!(!exec_start.status.success(), "{exec_start:?}");
    assert!(
        String::from_utf8(session.ctl(&["show", "exec"]).stdout)
            .unwrap()
            .contains("Type=exec")
    );
    assert!(
        !exec_marker.exists(),
        "Type=exec must hold dependents until exec succeeds"
    );
}

#[test]
fn reaper_drains_multiple_batches_and_kills_orphaned_descendants() {
    const DESCENDANTS: usize = 80;
    let session = Session::new().unwrap();
    let pid_file = session.root.join("orphan-children.pid");
    write(
        &session.root,
        "orphaned.service",
        &format!(
            "[Service]\nType=oneshot\nExecStart=/usr/bin/sh -c 'i=0; while [ \"$i\" -lt {DESCENDANTS} ]; do /usr/bin/sleep 30 & echo $!; i=$((i + 1)); done > {}'\n",
            pid_file.display(),
        ),
    );
    let reload = session.ctl(&["daemon-reload"]);
    assert!(reload.status.success(), "{reload:?}");
    let start = session.ctl(&["start", "orphaned"]);
    assert!(start.status.success(), "{start:?}");

    let children: Vec<u32> = fs::read_to_string(&pid_file)
        .unwrap()
        .lines()
        .map(|line| line.parse().unwrap())
        .collect();
    assert_eq!(children.len(), DESCENDANTS);
    let until = Instant::now() + Duration::from_secs(2);
    while Instant::now() < until
        && children
            .iter()
            .any(|child| PathBuf::from(format!("/proc/{child}")).exists())
    {
        std::thread::sleep(Duration::from_millis(10));
    }
    let survivors: Vec<_> = children
        .iter()
        .filter(|child| PathBuf::from(format!("/proc/{child}")).exists())
        .collect();
    assert!(
        survivors.is_empty(),
        "orphaned service descendants survived leader reaping: {survivors:?}"
    );
}

#[test]
fn user_enable_now_persists_units_and_accepts_explicit_session_targets() {
    let mut session = Session::with_args(&["--target", "default.target"]).unwrap();
    let marker = session.root.join("enabled-at-session-start");
    write(
        &session.root,
        "persistent.service",
        &format!(
            "[Service]\nType=oneshot\nExecStart=/usr/bin/touch {}\n",
            marker.display()
        ),
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());

    let enabled = session.ctl(&["enable", "--now", "persistent.service"]);
    assert!(
        enabled.status.success(),
        "{}",
        String::from_utf8_lossy(&enabled.stderr)
    );
    assert!(marker.exists());
    assert!(
        session
            .ctl(&["is-enabled", "persistent.service"])
            .status
            .success()
    );
    let properties =
        String::from_utf8_lossy(&session.ctl(&["show", "persistent.service"]).stdout).into_owned();
    let observed = properties
        .lines()
        .find_map(|line| line.strip_prefix("ObservedRuntimeUSec="))
        .and_then(|value| value.parse::<u64>().ok())
        .expect("completed oneshot should report observed child runtime");
    assert!(observed > 0);
    let saved = fs::read_to_string(session.root.join("state/rynit/boot.conf")).unwrap();
    assert!(
        saved
            .lines()
            .any(|line| line == "enable persistent.service")
    );

    assert!(session.ctl(&["exit"]).status.success());
    let until = Instant::now() + Duration::from_secs(2);
    while session.child.try_wait().unwrap().is_none() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(session.child.try_wait().unwrap().is_some());
    fs::remove_file(&marker).unwrap();
    session.child = Command::new(env!("CARGO_BIN_EXE_rynit"))
        .args(["--user", "--target", "default.target", "--config"])
        .arg(session.root.join("unit"))
        .env("XDG_RUNTIME_DIR", &session.root)
        .env("XDG_STATE_HOME", session.root.join("state"))
        .stdin(Stdio::null())
        .spawn()
        .unwrap();
    let until = Instant::now() + Duration::from_secs(3);
    while !marker.exists() && Instant::now() < until {
        if session.child.try_wait().unwrap().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        marker.exists(),
        "enabled service did not run on the next session start"
    );

    let disabled = session.ctl(&["disable", "--now", "persistent.service"]);
    assert!(
        disabled.status.success(),
        "{}",
        String::from_utf8_lossy(&disabled.stderr)
    );
    assert_eq!(
        session
            .ctl(&["is-enabled", "persistent.service"])
            .status
            .code(),
        Some(1)
    );
}

#[test]
fn reload_signals_the_main_pid_and_reload_or_restart_starts_inactive_units() {
    let session = Session::new().unwrap();
    let marker = session.root.join("reload-events");
    let script = session.root.join("reloadable");
    fs::write(
        &script,
        format!(
            "#!/usr/bin/bash\ntrap 'echo reload >> {}' HUP\nwhile :; do /usr/bin/sleep 0.05; done\n",
            marker.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
    write(
        &session.root,
        "reloadable.service",
        &format!(
            "[Service]\nExecStart={}\nTimeoutStopSec=1s\n",
            script.display()
        ),
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    assert!(!session.ctl(&["reload", "reloadable"]).status.success());

    assert!(session.ctl(&["start", "reloadable"]).status.success());
    let main_pid = |session: &Session| {
        String::from_utf8(session.ctl(&["show", "reloadable"]).stdout)
            .unwrap()
            .lines()
            .find_map(|line| line.strip_prefix("MainPID="))
            .unwrap()
            .parse::<u32>()
            .unwrap()
    };
    let pid = main_pid(&session);
    let reloaded = session.ctl(&["reload", "reloadable"]);
    assert!(reloaded.status.success(), "{reloaded:?}");
    wait_lines(&marker, 1);
    assert_eq!(main_pid(&session), pid);

    let reload_or_restart = session.ctl(&["reload-or-restart", "reloadable"]);
    assert!(reload_or_restart.status.success(), "{reload_or_restart:?}");
    let restarted_pid = main_pid(&session);
    assert_ne!(restarted_pid, pid);
    assert_eq!(lines(&marker), 1);

    assert!(session.ctl(&["stop", "reloadable"]).status.success());
    assert_eq!(
        session.ctl(&["is-active", "reloadable"]).status.code(),
        Some(3)
    );
    let started = session.ctl(&["reload-or-restart", "reloadable"]);
    assert!(started.status.success(), "{started:?}");
    assert!(main_pid(&session) != restarted_pid);
    assert!(session.ctl(&["stop", "reloadable"]).status.success());
}

#[test]
fn exec_reload_runs_with_main_pid_and_reload_or_restart_prefers_the_hook() {
    let session = Session::new().unwrap();
    let events = session.root.join("exec-reload-events");
    let service = session.root.join("exec-reload-service");
    let reload = session.root.join("exec-reload-command");
    fs::write(
        &service,
        format!(
            "#!/usr/bin/bash\ntrap 'echo hup >> {}' HUP\necho started >> {}\nwhile :; do /usr/bin/sleep 0.05; done\n",
            events.display(),
            events.display()
        ),
    )
    .unwrap();
    fs::write(
        &reload,
        format!(
            "#!/usr/bin/bash\nprintf '%s %s\\n' \"$MAINPID\" \"$RYNIT_MAINPID\" >> {}\nkill -HUP \"$MAINPID\"\n",
            events.display()
        ),
    )
    .unwrap();
    for script in [&service, &reload] {
        fs::set_permissions(script, fs::Permissions::from_mode(0o700)).unwrap();
    }
    write(
        &session.root,
        "exec-reloadable.service",
        &format!(
            "[Service]\nExecStart={}\nExecReload={}\nTimeoutStopSec=1s\n",
            service.display(),
            reload.display()
        ),
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    assert!(session.ctl(&["start", "exec-reloadable"]).status.success());
    let main_pid = String::from_utf8(session.ctl(&["show", "exec-reloadable"]).stdout)
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix("MainPID="))
        .unwrap()
        .to_owned();

    let result = session.ctl(&["reload", "exec-reloadable"]);
    assert!(result.status.success(), "{result:?}");
    let reload_record = format!("{main_pid} {main_pid}");
    let contents = fs::read_to_string(&events).unwrap();
    assert_eq!(
        contents
            .lines()
            .filter(|line| *line == reload_record)
            .count(),
        1
    );
    assert_eq!(
        String::from_utf8(session.ctl(&["show", "exec-reloadable"]).stdout)
            .unwrap()
            .lines()
            .find_map(|line| line.strip_prefix("MainPID=")),
        Some(main_pid.as_str())
    );

    let result = session.ctl(&["reload-or-restart", "exec-reloadable"]);
    assert!(result.status.success(), "{result:?}");
    let contents = fs::read_to_string(&events).unwrap();
    assert_eq!(
        contents
            .lines()
            .filter(|line| *line == reload_record)
            .count(),
        2
    );
    assert!(session.ctl(&["stop", "exec-reloadable"]).status.success());
}

#[test]
fn exec_reload_reports_failure_and_enforces_the_service_deadline() {
    let mut session = Session::new().unwrap();
    // This case checks a nonzero exit status, not the timeout path. Keep enough
    // deadline for process launch on slow or contended guests; the next case
    // separately verifies that a short service deadline is enforced. Preserve
    // the captured rynctl output if this hook still reaches its deadline.
    write(
        &session.root,
        "failed-reload.service",
        "[Service]\nExecStart=/usr/bin/sleep 30\nExecReload=/usr/bin/false\nTimeoutStartSec=500ms\nTimeoutStopSec=1s\n",
    );
    write(
        &session.root,
        "timed-reload.service",
        "[Service]\nExecStart=/usr/bin/sleep 30\nExecReload=/usr/bin/sleep 5\nTimeoutStartSec=100ms\nTimeoutStopSec=1s\n",
    );
    let result = session.ctl(&["daemon-reload"]);
    assert!(result.status.success(), "{result:?}");

    let result = session.ctl(&["start", "failed-reload"]);
    assert!(result.status.success(), "{result:?}");
    let failed = session.ctl(&["reload", "failed-reload"]);
    assert_eq!(failed.status.code(), Some(1), "{failed:?}");
    assert!(
        String::from_utf8_lossy(&failed.stderr).contains("ExecReload exited with status 1"),
        "{failed:?}"
    );
    let result = session.ctl(&["is-active", "failed-reload"]);
    assert!(result.status.success(), "{result:?}");
    let result = session.ctl(&["stop", "failed-reload"]);
    assert!(result.status.success(), "{result:?}");

    let result = session.ctl(&["start", "timed-reload"]);
    assert!(result.status.success(), "{result:?}");
    let started = Instant::now();
    let timed_out = session.ctl(&["reload", "timed-reload"]);
    assert_eq!(timed_out.status.code(), Some(1), "{timed_out:?}");
    assert!(
        String::from_utf8_lossy(&timed_out.stderr).contains("ExecReload timed out"),
        "{timed_out:?}"
    );
    assert!(started.elapsed() < Duration::from_secs(2));
    let result = session.ctl(&["is-active", "timed-reload"]);
    assert!(
        result.status.success(),
        "{result:?}; manager exit status: {:?}",
        session.child.try_wait().unwrap()
    );
    let result = session.ctl(&["stop", "timed-reload"]);
    assert!(result.status.success(), "{result:?}");
}

#[test]
fn per_service_output_discard_keeps_stdout_stderr_and_hooks_out_of_logs() {
    let session = Session::new().unwrap();
    for (name, policy) in [("discard", "CaptureOutput=no\n"), ("capture", "")] {
        write(
            &session.root,
            &format!("{name}.service"),
            &format!(
                "[Service]\nType=oneshot\n{policy}\
                 ExecStartPre=/usr/bin/echo {name}-hook\n\
                 ExecStart=/usr/bin/bash -c 'echo {name}-stdout; echo {name}-stderr >&2'\n\
                 ExecStopPost=/usr/bin/echo {name}-stop\n"
            ),
        );
    }
    let reload = session.ctl(&["daemon-reload"]);
    assert!(reload.status.success(), "{reload:?}");
    for name in ["discard", "capture"] {
        let started = session.ctl(&["start", name]);
        assert!(started.status.success(), "{started:?}");
    }
    let logs = Command::new(env!("CARGO_BIN_EXE_rynlog"))
        .args(["--user", "--json"])
        .env("XDG_RUNTIME_DIR", &session.root)
        .env("XDG_STATE_HOME", session.root.join("state"))
        .env_remove("HOME")
        .output()
        .unwrap();
    assert!(logs.status.success(), "{logs:?}");
    let output = String::from_utf8(logs.stdout).unwrap();
    for marker in ["hook", "stdout", "stderr", "stop"] {
        assert!(output.contains(&format!("capture-{marker}")), "{output}");
        assert!(!output.contains(&format!("discard-{marker}")), "{output}");
    }
    assert!(!session.root.join("state/rynit/log").exists());
}

#[test]
fn non_notifying_user_service_does_not_inherit_native_notification_environment() {
    let session = Session::with_env(
        &[],
        &[("RYNIT_NOTIFY_FD", "99"), ("RYNIT_WATCHDOG_USEC", "123456")],
    )
    .unwrap();
    write(
        &session.root,
        "environment.service",
        "[Service]\nType=oneshot\n\
         ExecStart=/usr/bin/bash -c '[[ -z ${RYNIT_NOTIFY_FD+x}${RYNIT_WATCHDOG_USEC+x} && $EXPECTED == service-test ]]'\n\
         Environment=EXPECTED=service-test\n",
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    assert!(
        session
            .ctl(&["start", "environment.service"])
            .status
            .success()
    );
}

#[test]
fn service_launch_applies_resource_limits_and_no_new_privileges() {
    let session = Session::new().unwrap();
    write(
        &session.root,
        "launch-policy.service",
        "[Service]\nType=oneshot\n\
         ExecStart=/usr/bin/bash -c 'ulimit -n | grep -qx 64 && grep -q \"^NoNewPrivs:[[:space:]]*1$\" /proc/self/status'\n\
         LimitNOFILE=64:128\nNoNewPrivileges=yes\n",
    );
    let reloaded = session.ctl(&["daemon-reload"]);
    assert!(reloaded.status.success(), "{reloaded:?}");
    let started = session.ctl(&["start", "launch-policy"]);
    assert!(started.status.success(), "{started:?}");
}

#[test]
fn environment_files_are_loaded_at_service_start_with_unit_values_taking_precedence() {
    let session = Session::new().unwrap();
    let env_file = session.root.join("worker.env");
    fs::write(&env_file, "FROM_FILE=loaded\nOVERRIDE=file\n").unwrap();
    fs::set_permissions(&env_file, fs::Permissions::from_mode(0o600)).unwrap();
    write(
        &session.root,
        "environment-file.service",
        &format!(
            "[Service]\nType=oneshot\nExecStart=/usr/bin/bash -c '[[ $FROM_FILE == loaded && $OVERRIDE == unit ]]'\nEnvironmentFile={}\nEnvironment=OVERRIDE=unit\n",
            env_file.display()
        ),
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    let started = session.ctl(&["start", "environment-file.service"]);
    assert!(started.status.success(), "{started:?}");
}

#[test]
fn unmet_path_condition_skips_cleanly_and_allows_required_dependents() {
    let session = Session::new().unwrap();
    let condition_path = session.root.join("condition-ready");
    let condition_marker = session.root.join("condition-ran");
    let dependent_marker = session.root.join("dependent-ran");
    let negative_marker = session.root.join("negative-condition-ran");
    write(
        &session.root,
        "conditional.service",
        &format!(
            "[Unit]\nConditionPathExists={}\n[Service]\nType=oneshot\nExecStart=/usr/bin/touch {}\n",
            condition_path.display(),
            condition_marker.display()
        ),
    );
    write(
        &session.root,
        "condition-dependent.service",
        &format!(
            "[Unit]\nRequires=conditional.service\n[Service]\nType=oneshot\nExecStart=/usr/bin/touch {}\n",
            dependent_marker.display()
        ),
    );
    write(
        &session.root,
        "condition-negative.service",
        &format!(
            "[Unit]\nConditionPathExists=!{}\n[Service]\nType=oneshot\nExecStart=/usr/bin/touch {}\n",
            condition_path.display(),
            negative_marker.display()
        ),
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    let dependent = session.ctl(&["start", "condition-dependent"]);
    assert!(dependent.status.success(), "{dependent:?}");
    assert!(dependent_marker.exists());
    assert!(!condition_marker.exists());
    assert!(!session.ctl(&["is-active", "conditional"]).status.success());
    let negative = session.ctl(&["start", "condition-negative"]);
    assert!(negative.status.success(), "{negative:?}");
    assert!(negative_marker.exists());

    fs::write(&condition_path, "ready").unwrap();
    let condition = session.ctl(&["start", "conditional"]);
    assert!(condition.status.success(), "{condition:?}");
    assert!(condition_marker.exists());
}

#[test]
fn user_manager_refuses_capability_controls_before_exec() {
    let session = Session::new().unwrap();
    let marker = session.root.join("ran");
    write(
        &session.root,
        "restricted.service",
        &format!(
            "[Service]\nType=oneshot\nCapabilityBoundingSet=\nExecStart=/usr/bin/touch {}\n",
            marker.display()
        ),
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    assert!(
        !session
            .ctl(&["start", "restricted.service"])
            .status
            .success()
    );
    assert!(!marker.exists());
    assert!(
        session
            .ctl(&["is-active", "default.target"])
            .status
            .success()
    );
}

#[test]
fn user_manager_rejects_mount_namespace_before_exec() {
    let session = Session::new().unwrap();
    let marker = session.root.join("ran");
    write(
        &session.root,
        "isolated.service",
        &format!(
            "[Service]\nType=oneshot\nPrivateTmp=yes\nExecStart=/usr/bin/touch {}\n",
            marker.display()
        ),
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    let result = session.ctl(&["start", "isolated.service"]);
    assert_eq!(result.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&result.stderr)
            .contains("mount namespace directives require the system manager")
    );
    assert!(!marker.exists());
    assert!(
        session
            .ctl(&["is-active", "default.target"])
            .status
            .success()
    );
}

#[test]
fn storage_admission_preserves_general_progress_and_survives_reload_and_stop() {
    let session = Session::with_args(&["--jobs", "2", "--storage-jobs", "1"]).unwrap();
    let started = session.root.join("started");
    write(
        &session.root,
        "first.service",
        &format!(
            "[Service]\nType=oneshot\nStartupClass=storage\nExecStart=/usr/bin/sh -c 'echo first >> {}; exec /usr/bin/sleep 30'\n",
            started.display()
        ),
    );
    write(
        &session.root,
        "second.service",
        &format!(
            "[Service]\nType=oneshot\nRemainAfterExit=yes\nStartupClass=storage\nStartupEstimate=500ms\nExecStart=/usr/bin/sh -c 'echo second >> {}'\n",
            started.display()
        ),
    );
    write(
        &session.root,
        "general.service",
        &format!(
            "[Service]\nType=oneshot\nRemainAfterExit=yes\nExecStart=/usr/bin/sh -c 'echo general >> {}'\n",
            started.display()
        ),
    );
    write(
        &session.root,
        "batch.target",
        "[Unit]\nRequires=second.service general.service\n",
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    assert!(
        session
            .ctl(&["start", "--no-block", "first.service"])
            .status
            .success()
    );
    wait_lines(&started, 1);
    assert!(
        session
            .ctl(&["start", "--no-block", "batch.target"])
            .status
            .success()
    );
    wait_lines(&started, 2);
    assert_eq!(fs::read_to_string(&started).unwrap(), "first\ngeneral\n");
    assert!(session.ctl(&["daemon-reload"]).status.success());
    assert!(session.ctl(&["stop", "first.service"]).status.success());
    assert!(session.ctl(&["start", "batch.target"]).status.success());
    assert_eq!(
        fs::read_to_string(&started).unwrap(),
        "first\ngeneral\nsecond\n"
    );
}

#[test]
fn user_manager_reports_mount_failure_without_starting_a_privileged_worker() {
    let session = Session::new().unwrap();
    write(
        &session.root,
        "invalid.mount",
        "[Mount]\nWhat=tmpfs\nWhere=/mnt/user-test\nType=tmpfs\n",
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    let result = session.ctl(&["start", "invalid.mount"]);
    assert_eq!(result.status.code(), Some(1));
    assert!(
        String::from_utf8(result.stderr)
            .unwrap()
            .contains("mount units require the system manager")
    );
    assert!(
        session
            .ctl(&["is-failed", "invalid.mount"])
            .status
            .success()
    );
    assert!(
        session
            .ctl(&["is-active", "default.target"])
            .status
            .success()
    );
}

#[test]
fn user_manager_rejects_unavailable_cgroup_controls_before_exec() {
    let session = Session::new().unwrap();
    let sentinel = session.root.join("executed");
    write(
        &session.root,
        "limited.service",
        &format!(
            "[Service]\nExecStart=/usr/bin/touch {}\nCPUWeight=100\n",
            sentinel.display()
        ),
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    let result = session.ctl(&["start", "limited"]);
    assert_eq!(result.status.code(), Some(1));
    assert!(
        String::from_utf8(result.stderr)
            .unwrap()
            .contains("configured cgroup controls require")
    );
    assert!(!sentinel.exists());
    assert!(
        session
            .ctl(&["is-active", "default.target"])
            .status
            .success()
    );
}

#[test]
fn socket_fixture_server() {
    if std::env::var_os("RYNIT_LISTEN_FDS").is_some() {
        socket_fixture::serve().unwrap();
    }
}

fn fixture_service() -> String {
    format!(
        "[Service]\nExecStart=\"{}\" --exact socket_fixture_server --nocapture\n",
        std::env::current_exe().unwrap().display(),
    )
}

#[test]
fn socket_activation_passes_multiple_listeners_and_waits_for_restart() {
    use std::net::{TcpListener, UdpSocket};

    let session = Session::new().unwrap();
    let probe_tcp = TcpListener::bind("127.0.0.1:0").unwrap();
    let probe_udp = UdpSocket::bind("127.0.0.1:0").unwrap();
    let tcp = probe_tcp.local_addr().unwrap().to_string();
    let udp = probe_udp.local_addr().unwrap().to_string();
    write(&session.root, "echo.service", &fixture_service());
    write(
        &session.root,
        "echo.socket",
        "[Socket]\nListenStream=unix:echo.sock\nSocketMode=0660\n",
    );
    write(
        &session.root,
        "tcp.socket",
        &format!("[Socket]\nListenStream={tcp}\nService=echo.service\n"),
    );
    write(
        &session.root,
        "udp.socket",
        &format!("[Socket]\nListenDatagram={udp}\nService=echo.service\n"),
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    let unix_start = session.ctl(&["start", "echo.socket"]);
    assert!(unix_start.status.success(), "echo.socket: {unix_start:?}");
    // Keep ephemeral ports reserved until their socket units are ready to bind;
    // releasing both during daemon-reload leaves a window for unrelated tests
    // or host services to claim either port.
    drop(probe_tcp);
    let tcp_start = session.ctl(&["start", "tcp.socket"]);
    assert!(tcp_start.status.success(), "tcp.socket: {tcp_start:?}");
    drop(probe_udp);
    let udp_start = session.ctl(&["start", "udp.socket"]);
    assert!(udp_start.status.success(), "udp.socket: {udp_start:?}");
    let unix = session.root.join("rynit/sockets/echo.sock");
    let unix_address = unix.to_str().unwrap();
    assert_eq!(
        fs::metadata(&unix).unwrap().permissions().mode() & 0o777,
        0o660
    );
    assert_eq!(session.ctl(&["is-active", "echo"]).status.code(), Some(3));
    let list = String::from_utf8(session.ctl(&["list-sockets", "--json"]).stdout).unwrap();
    assert!(
        list.contains(&format!("\"listen\":\"tcp:{tcp}\"")),
        "{list}"
    );
    assert_eq!(socket_fixture::client("udp", &udp).unwrap(), "udp.socket");
    assert_eq!(
        socket_fixture::client("unix", unix_address).unwrap(),
        "echo.socket"
    );
    assert_eq!(socket_fixture::client("tcp", &tcp).unwrap(), "tcp.socket");
    assert!(session.ctl(&["is-active", "echo"]).status.success());
    write(
        &session.root,
        "aardvark.target",
        "[Unit]\nDescription=Index changes\n",
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    assert_eq!(socket_fixture::client("udp", &udp).unwrap(), "udp.socket");
    let restarted = session.ctl(&["restart", "tcp.socket"]);
    assert!(restarted.status.success(), "{restarted:?}");
    assert_eq!(session.ctl(&["is-active", "echo"]).status.code(), Some(3));
    assert_eq!(socket_fixture::client("tcp", &tcp).unwrap(), "tcp.socket");
    assert!(session.ctl(&["stop", "echo.socket"]).status.success());
    assert_eq!(session.ctl(&["is-active", "echo"]).status.code(), Some(3));
    assert!(!unix.exists());
    assert_eq!(socket_fixture::client("udp", &udp).unwrap(), "udp.socket");
}

#[test]
fn socket_activation_preserves_backlog_across_failure_and_protects_paths() {
    use std::io::Read;
    use std::os::unix::{fs::symlink, net::UnixStream};

    let session = Session::new().unwrap();
    write(
        &session.root,
        "guard.service",
        "[Service]\nExecStart=/usr/bin/false\n",
    );
    write(
        &session.root,
        "guard.socket",
        "[Socket]\nListenStream=unix:guard.sock\n",
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    let sockets = session.root.join("rynit/sockets");
    fs::create_dir(&sockets).unwrap();
    let socket = sockets.join("guard.sock");
    symlink(&session.root, &socket).unwrap();
    let result = session.ctl(&["start", "guard.socket"]);
    assert!(!result.status.success(), "{result:?}");
    assert!(socket.is_symlink());
    fs::remove_file(&socket).unwrap();
    drop(std::os::unix::net::UnixListener::bind(&socket).unwrap());
    assert!(session.ctl(&["start", "guard.socket"]).status.success());
    let mut client = UnixStream::connect(&socket).unwrap();
    let end = Instant::now() + Duration::from_secs(3);
    while !session.ctl(&["is-failed", "guard"]).status.success() {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(10));
    }
    write(&session.root, "guard.service", &fixture_service());
    assert!(session.ctl(&["daemon-reload"]).status.success());
    assert!(session.ctl(&["is-failed", "guard"]).status.success());
    assert!(session.ctl(&["reset-failed", "guard"]).status.success());
    client
        .set_read_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let mut reply = String::new();
    client.read_to_string(&mut reply).unwrap();
    assert_eq!(reply, "guard.socket");
}

#[test]
fn accept_socket_runs_one_supervised_service_per_stream_connection() {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;

    let session = Session::new().unwrap();
    write(
        &session.root,
        "per-connection.service",
        "[Service]\nType=exec\nExecStart=/bin/cat\n",
    );
    write(
        &session.root,
        "per-connection.socket",
        "[Socket]\nListenStream=unix:per-connection.sock\nAccept=yes\n",
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    assert!(
        session
            .ctl(&["start", "per-connection.socket"])
            .status
            .success()
    );
    let path = session.root.join("rynit/sockets/per-connection.sock");

    let mut first = UnixStream::connect(&path).unwrap();
    let mut second = UnixStream::connect(&path).unwrap();
    first
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    second
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    let pid = loop {
        let status = String::from_utf8(session.ctl(&["show", "per-connection"]).stdout).unwrap();
        if let Some(pid) = status
            .lines()
            .find_map(|line| line.strip_prefix("MainPID="))
            .filter(|pid| *pid != "0")
        {
            break pid.parse::<u32>().unwrap();
        }
        assert!(
            Instant::now() < deadline,
            "connection service did not start: {status}"
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    let environment = fs::read(format!("/proc/{pid}/environ")).unwrap();
    assert!(
        !environment
            .split(|byte| *byte == 0)
            .any(|entry| entry.starts_with(b"RYNIT_LISTEN_FDS="))
    );
    first.write_all(b"first request\n").unwrap();
    second.write_all(b"second request\n").unwrap();
    first.shutdown(std::net::Shutdown::Write).unwrap();
    second.shutdown(std::net::Shutdown::Write).unwrap();

    let mut first_reply = Vec::new();
    let mut second_reply = Vec::new();
    first.read_to_end(&mut first_reply).unwrap();
    second.read_to_end(&mut second_reply).unwrap();
    assert_eq!(first_reply, b"first request\n");
    assert_eq!(second_reply, b"second request\n");
    assert_eq!(
        socket_fixture::echo_client(path.to_str().unwrap(), b"third request\n").unwrap(),
        b"third request\n"
    );
    assert!(
        session
            .ctl(&["stop", "per-connection.socket"])
            .status
            .success()
    );
}

#[test]
fn lifecycle_and_transactional_reload_preserve_running_identity() {
    let session = Session::new().unwrap();
    assert!(session.ctl(&["start", "long"]).status.success());
    let before = session.ctl(&["show", "long"]).stdout;
    let before = String::from_utf8(before).unwrap();
    let pid = before
        .lines()
        .find(|line| line.starts_with("MainPID="))
        .unwrap()
        .to_owned();
    assert_ne!(pid, "MainPID=0");

    write(
        &session.root,
        "aaa.service",
        "[Service]\nExecStart=/usr/bin/true\nType=oneshot\nRemainAfterExit=yes\n",
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    assert!(session.ctl(&["start", "aaa"]).status.success());
    let after = String::from_utf8(session.ctl(&["show", "long"]).stdout).unwrap();
    assert!(after.lines().any(|line| line == pid));

    write(
        &session.root,
        "aaa.service",
        "[Unit]\nRequires=aaa.service\n[Service]\nExecStart=/usr/bin/true\n",
    );
    assert!(!session.ctl(&["daemon-reload"]).status.success());
    assert!(session.ctl(&["is-active", "long"]).status.success());
    assert!(session.ctl(&["is-active", "aaa"]).status.success());
    assert!(session.ctl(&["restart", "long"]).status.success());
    assert!(session.ctl(&["stop", "long"]).status.success());
    assert_eq!(session.ctl(&["is-active", "long"]).status.code(), Some(3));
}

#[test]
fn a_client_can_send_its_request_after_accept() {
    use rynit::ipc;

    let session = Session::new().unwrap();
    let address = SocketAddrUnix::new(session.root.join("rynit/control")).unwrap();
    let connect = || {
        let fd = ipc::socket(SocketFlags::empty()).unwrap();
        net::sockopt::set_socket_timeout(
            &fd,
            net::sockopt::Timeout::Recv,
            Some(Duration::from_secs(5)),
        )
        .unwrap();
        net::connect(&fd, &address).unwrap();
        fd
    };
    let assert_active = |fd: rustix::fd::OwnedFd| {
        net::send(&fd, b"R1\nis-active\ndefault.target", SendFlags::NOSIGNAL).unwrap();
        let response = ipc::receive(fd).unwrap();
        assert_eq!((response.code, response.body.as_str()), (0, "active\n"));
    };
    let delayed = connect();
    // Getting the next connection's response proves the listener has
    // already accepted the earlier connection with no packet waiting.
    assert_active(connect());
    assert_active(delayed);
}

#[test]
fn malformed_and_oversized_requests_leave_service_manager_responsive() {
    let session = Session::new().unwrap();
    let address = SocketAddrUnix::new(session.root.join("rynit/control")).unwrap();
    for input in [
        b"R0\nstart\nbase.service".as_slice(),
        b"R1\nstart\n../base.service",
        &[b'x'; 4096],
    ] {
        let fd = rynit::ipc::socket(SocketFlags::empty()).unwrap();
        net::connect(&fd, &address).unwrap();
        net::send(&fd, input, SendFlags::NOSIGNAL).unwrap();
        let mut response = [0; 256];
        let (_, len) = net::recv(&fd, &mut response[..], RecvFlags::empty()).unwrap();
        assert!(response[..len].starts_with(b"R1\n2\n"));
    }
    assert!(
        session
            .ctl(&["is-active", "default.target"])
            .status
            .success()
    );
}

#[test]
fn control_listener_backs_off_instead_of_spinning_on_fd_exhaustion() {
    const FD_LIMIT: u64 = 32;
    const LONG_SERVICES: usize = 6;
    let session = Session::with_setup_and_nofile_limit(&[], &[], Some(FD_LIMIT), |root| {
        for index in 0..LONG_SERVICES {
            let name = format!("fd-pressure-{index}.service");
            write(
                root,
                &name,
                "[Service]\nType=simple\nExecStart=/usr/bin/sleep 30\n",
            );
        }
        Ok(())
    })
    .unwrap();
    for index in 0..LONG_SERVICES {
        let name = format!("fd-pressure-{index}.service");
        let started = session.ctl(&["start", "--no-block", &name]);
        assert!(started.status.success(), "{name}: {started:?}");
        let active = session.ctl(&["is-active", &name]);
        assert!(active.status.success(), "{name}: {active:?}");
    }

    let pid = session.child.id();
    let address = SocketAddrUnix::new(session.root.join("rynit/control")).unwrap();
    let mut clients = Vec::new();
    let accept_deadline = Instant::now() + Duration::from_secs(3);
    while process_fd_count(pid) < FD_LIMIT as usize && clients.len() < 31 {
        assert!(
            Instant::now() < accept_deadline,
            "could not fill manager fd table"
        );
        let previous = process_fd_count(pid);
        let fd = rynit::ipc::socket(SocketFlags::empty()).unwrap();
        net::connect(&fd, &address).unwrap();
        clients.push(fd);
        let accepted_deadline = Instant::now() + Duration::from_millis(100);
        while process_fd_count(pid) <= previous && Instant::now() < accepted_deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    assert!(
        process_fd_count(pid) >= FD_LIMIT as usize,
        "manager fd table did not reach its test limit"
    );

    // Keep one more connection queued so the listener reports EMFILE while
    // all accepted client sockets remain open.
    let queued = rynit::ipc::socket(SocketFlags::empty()).unwrap();
    net::connect(&queued, &address).unwrap();
    clients.push(queued);
    std::thread::sleep(Duration::from_millis(50));

    // SAFETY: sysconf reads a process-wide constant and does not dereference pointers.
    let ticks_per_second = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    assert!(ticks_per_second > 0);
    let before = process_cpu_ticks(pid);
    std::thread::sleep(Duration::from_millis(600));
    let consumed = process_cpu_ticks(pid).saturating_sub(before);
    let busy_spin_limit = ticks_per_second as u64 / 3 + 1;
    assert!(
        consumed <= busy_spin_limit,
        "control accept loop consumed {consumed} CPU ticks during fd exhaustion"
    );

    drop(clients);
    let responsive = session.ctl(&["is-active", "default.target"]);
    assert!(responsive.status.success(), "{responsive:?}");
}

#[test]
fn exec_reload_no_block_returns_early_and_rejects_an_overlapping_hook() {
    let session = Session::new().unwrap();
    let marker = session.root.join("reload-finished");
    let started = session.root.join("reload-started");
    let release = session.root.join("reload-release");
    let cancelled = session.root.join("reload-cancelled");
    let service_started = session.root.join("reload-service-started");
    let service = session.root.join("reload-no-block-service");
    let reload = session.root.join("reload-no-block-command");
    fs::write(
        &service,
        r#"#!/usr/bin/bash
finish() {
    for ((i=0; i<100; i++)); do
        [[ -s $1 ]] && break
        /usr/bin/sleep 0.01
    done
    exit 0
}
trap 'finish "$1"' TERM
echo running > "$2"
while :; do /usr/bin/sleep 0.05; done
"#,
    )
    .unwrap();
    fs::write(
        &reload,
        format!(
            "#!/usr/bin/bash\ntrap 'echo cancelled > {}; exit 0' TERM\necho started > {}\nwhile [ ! -e {} ]; do /usr/bin/sleep 0.01; done\necho finished > {}\n",
            cancelled.display(),
            started.display(),
            release.display(),
            marker.display(),
        ),
    )
    .unwrap();
    for script in [&service, &reload] {
        fs::set_permissions(script, fs::Permissions::from_mode(0o700)).unwrap();
    }
    write(
        &session.root,
        "reload-no-block.service",
        &format!(
            "[Service]\nExecStart={} {} {}\nExecReload={}\nTimeoutStartSec=5s\n",
            service.display(),
            cancelled.display(),
            service_started.display(),
            reload.display()
        ),
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    assert!(session.ctl(&["start", "reload-no-block"]).status.success());
    // The manager may kill a reload hook once its main process exits. Hold
    // the main process until the hook has recorded the earlier stop signal.
    wait_lines(&service_started, 1);

    let queued = session.ctl(&["--no-block", "reload", "reload-no-block"]);
    assert!(queued.status.success(), "{queued:?}");
    assert!(!marker.exists(), "--no-block waited for the reload hook");
    wait_lines(&started, 1);
    let overlap = session.ctl(&["reload", "reload-no-block"]);
    assert_eq!(overlap.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&overlap.stderr).contains("reload is already running"));
    let stopped = session.ctl(&["stop", "reload-no-block"]);
    assert!(stopped.status.success(), "{stopped:?}");
    wait_lines(&cancelled, 1);
    assert!(
        !marker.exists(),
        "stopping the unit failed to cancel ExecReload"
    );
}

#[test]
fn exec_start_pre_runs_in_order_and_failure_timeout_and_stop_prevent_main_exec() {
    let session = Session::new().unwrap();
    let events = session.root.join("start-pre-events");
    let main_marker = session.root.join("start-pre-main");
    write(
        &session.root,
        "pre-order.service",
        &format!(
            "[Service]\nType=oneshot\nExecStartPre=/usr/bin/sh -c 'echo pre-1 >> {}; sleep 0.05'\nExecStartPre=/usr/bin/sh -c 'echo pre-2 >> {}'\nExecStart=/usr/bin/sh -c 'echo main >> {}'\n",
            events.display(),
            events.display(),
            events.display(),
        ),
    );
    write(
        &session.root,
        "pre-failure.service",
        &format!(
            "[Service]\nExecStartPre=/usr/bin/false\nExecStart=/usr/bin/touch {}\n",
            main_marker.display()
        ),
    );
    write(
        &session.root,
        "pre-timeout.service",
        &format!(
            "[Service]\nExecStartPre=/usr/bin/sleep 5\nExecStart=/usr/bin/touch {}\nTimeoutStartSec=100ms\n",
            main_marker.display()
        ),
    );
    write(
        &session.root,
        "pre-total-timeout.service",
        "[Service]\nType=oneshot\nExecStartPre=/usr/bin/sleep 0.10\nExecStart=/usr/bin/sleep 0.10\nTimeoutStartSec=150ms\n",
    );
    write(
        &session.root,
        "pre-cancel.service",
        &format!(
            "[Service]\nExecStartPre=/usr/bin/sleep 5\nExecStart=/usr/bin/touch {}\nTimeoutStopSec=1s\n",
            main_marker.display()
        ),
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    let started = session.ctl(&["start", "pre-order"]);
    assert!(started.status.success(), "{started:?}");
    assert_eq!(
        fs::read_to_string(&events)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        ["pre-1", "pre-2", "main"]
    );

    let failed = session.ctl(&["start", "pre-failure"]);
    assert_eq!(failed.status.code(), Some(1), "{failed:?}");
    assert!(String::from_utf8_lossy(&failed.stderr).contains("ExecStartPre exited with status 1"));
    assert!(!main_marker.exists());

    let timed = session.ctl(&["start", "pre-timeout"]);
    assert_eq!(timed.status.code(), Some(1), "{timed:?}");
    assert!(
        String::from_utf8_lossy(&timed.stderr).contains("startup timed out"),
        "{timed:?}"
    );
    assert!(!main_marker.exists());

    let total_timed = session.ctl(&["start", "pre-total-timeout"]);
    assert_eq!(total_timed.status.code(), Some(1), "{total_timed:?}");
    assert!(String::from_utf8_lossy(&total_timed.stderr).contains("startup timed out"));
    assert_eq!(
        session
            .ctl(&["is-active", "pre-total-timeout"])
            .status
            .code(),
        Some(3)
    );

    let queued = session.ctl(&["start", "--no-block", "pre-cancel"]);
    assert!(queued.status.success(), "{queued:?}");
    let stopped = session.ctl(&["stop", "pre-cancel"]);
    assert!(stopped.status.success(), "{stopped:?}");
    assert!(!main_marker.exists());
    assert_eq!(
        session.ctl(&["is-active", "pre-cancel"]).status.code(),
        Some(3)
    );
}

#[test]
fn type_exec_start_pre_does_not_publish_readiness_before_main_exec() {
    let session = Session::new().unwrap();
    let pre_started = session.root.join("exec-pre-started");
    let pre_release = session.root.join("exec-pre-release");
    let main_started = session.root.join("exec-main-started");
    let dependent_started = session.root.join("exec-dependent-started");
    write(
        &session.root,
        "exec-with-pre.service",
        &format!(
            "[Service]\nType=exec\nExecStartPre=/usr/bin/sh -c 'echo started > {}; while [ ! -e {} ]; do /usr/bin/sleep 0.01; done'\nExecStart=/usr/bin/sh -c 'echo started > {}; exec /usr/bin/sleep 30'\nTimeoutStartSec=10s\n",
            pre_started.display(),
            pre_release.display(),
            main_started.display(),
        ),
    );
    write(
        &session.root,
        "exec-pre-dependent.service",
        &format!(
            "[Unit]\nRequires=exec-with-pre.service\nAfter=exec-with-pre.service\n[Service]\nType=oneshot\nExecStart=/usr/bin/touch {}\n",
            dependent_started.display()
        ),
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    let queued = session.ctl(&["--no-block", "start", "exec-pre-dependent"]);
    assert!(queued.status.success(), "{queued:?}");
    wait_lines(&pre_started, 1);

    for _ in 0..5 {
        let status = session.ctl(&["show", "exec-with-pre"]);
        assert!(status.status.success(), "{status:?}");
        let status = String::from_utf8(status.stdout).unwrap();
        assert!(status.contains("ActiveState=starting"), "{status}");
        assert!(status.contains("Ready=no"), "{status}");
        assert!(
            !main_started.exists(),
            "main ExecStart ran before its pre-hook"
        );
        assert!(
            !dependent_started.exists(),
            "dependency became ready when only ExecStartPre had execed"
        );
        std::thread::sleep(Duration::from_millis(10));
    }

    fs::write(&pre_release, "release\n").unwrap();
    wait_lines(&main_started, 1);
    let status = session.ctl(&["show", "exec-with-pre"]);
    assert!(status.status.success(), "{status:?}");
    let status = String::from_utf8(status.stdout).unwrap();
    assert!(status.contains("ActiveState=active"), "{status}");
    assert!(status.contains("Ready=yes"), "{status}");
    let stopped = session.ctl(&["stop", "exec-with-pre"]);
    assert!(stopped.status.success(), "{stopped:?}");
}

#[test]
fn config_reload_remaps_a_running_start_hook() {
    let session = Session::new().unwrap();
    let started = session.root.join("pre-started");
    let release = session.root.join("pre-release");
    let finished = session.root.join("pre-finished");
    write(
        &session.root,
        "pre-remap.service",
        &format!(
            "[Service]\nType=oneshot\nExecStartPre=/usr/bin/sh -c 'echo started > {}; while [ ! -e {} ]; do /usr/bin/sleep 0.01; done'\nExecStart=/usr/bin/sh -c 'echo finished > {}'\nTimeoutStartSec=10s\n",
            started.display(),
            release.display(),
            finished.display(),
        ),
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    assert!(
        session
            .ctl(&["start", "--no-block", "pre-remap"])
            .status
            .success()
    );
    wait_lines(&started, 1);
    write(
        &session.root,
        "aaa.service",
        "[Service]\nExecStart=/usr/bin/true\n",
    );
    let reload = session.ctl(&["daemon-reload"]);
    assert!(reload.status.success(), "{reload:?}");
    fs::write(&release, "release\n").unwrap();
    wait_lines(&finished, 1);
}

#[test]
fn before_orders_joint_start_transactions_without_pulling_in_the_later_unit() {
    let session = Session::new().unwrap();
    let events = session.root.join("before-events");
    write(
        &session.root,
        "early.service",
        &format!(
            "[Unit]\nBefore=late.service\n[Service]\nType=oneshot\nExecStart=/usr/bin/sh -c 'sleep 0.20; echo early >> {}'\n",
            events.display()
        ),
    );
    write(
        &session.root,
        "late.service",
        &format!(
            "[Service]\nType=oneshot\nExecStart=/usr/bin/sh -c 'echo late >> {}'\n",
            events.display()
        ),
    );
    write(
        &session.root,
        "ordered.target",
        "[Unit]\nRequires=early.service late.service\n",
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());

    let early_only = session.ctl(&["start", "early.service"]);
    assert!(early_only.status.success(), "{early_only:?}");
    assert_eq!(fs::read_to_string(&events).unwrap().trim(), "early");
    assert_eq!(
        session.ctl(&["is-active", "late.service"]).status.code(),
        Some(3)
    );
    let reset = session.ctl(&["stop", "early.service"]);
    assert!(reset.status.success(), "{reset:?}");

    fs::write(&events, "").unwrap();
    let transaction = session.ctl(&["start", "ordered.target"]);
    assert!(transaction.status.success(), "{transaction:?}");
    assert_eq!(
        fs::read_to_string(&events)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        ["early", "late"]
    );
}

#[test]
fn exec_stop_post_runs_in_order_and_reports_failures_and_timeouts() {
    let session = Session::new().unwrap();
    let events = session.root.join("stop-post-events");
    write(
        &session.root,
        "post-order.service",
        &format!(
            "[Service]\nType=simple\nExecStart=/usr/bin/sh -c 'echo main >> {}; exec /usr/bin/sleep 5'\nExecStopPost=/usr/bin/sh -c 'echo post-1 >> {}'\nExecStopPost=/usr/bin/sh -c 'echo post-2 >> {}'\n",
            events.display(),
            events.display(),
            events.display(),
        ),
    );
    write(
        &session.root,
        "post-failure.service",
        "[Service]\nType=simple\nExecStart=/usr/bin/sleep 5\nExecStopPost=/usr/bin/false\n",
    );
    write(
        &session.root,
        "post-timeout.service",
        "[Service]\nType=simple\nExecStart=/usr/bin/sleep 5\nExecStopPost=/usr/bin/sleep 5\nTimeoutStopSec=100ms\n",
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());

    let started = session.ctl(&["start", "post-order"]);
    assert!(started.status.success(), "{started:?}");
    // Type=simple acknowledges launch before the shell writes its marker.
    wait_lines(&events, 1);
    assert_eq!(fs::read_to_string(&events).unwrap().trim(), "main");
    let stopped = session.ctl(&["stop", "post-order"]);
    assert!(stopped.status.success(), "{stopped:?}");
    assert_eq!(
        fs::read_to_string(&events)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        ["main", "post-1", "post-2"]
    );

    assert!(session.ctl(&["start", "post-failure"]).status.success());
    let failed = session.ctl(&["stop", "post-failure"]);
    assert_eq!(failed.status.code(), Some(1), "{failed:?}");
    assert!(String::from_utf8_lossy(&failed.stderr).contains("ExecStopPost exited with status 1"));

    assert!(session.ctl(&["start", "post-timeout"]).status.success());
    let timed = session.ctl(&["stop", "post-timeout"]);
    assert_eq!(timed.status.code(), Some(1), "{timed:?}");
    assert!(String::from_utf8_lossy(&timed.stderr).contains("ExecStopPost timed out"));
}

#[test]
fn exec_start_post_gates_readiness_and_handles_failure_timeout_and_stop() {
    let session = Session::new().unwrap();
    let events = session.root.join("start-post-events");
    let started = session.root.join("start-post-hook-started");
    let release = session.root.join("start-post-hook-release");
    write(
        &session.root,
        "post-ready.service",
        &format!(
            "[Service]\nType=simple\nExecStart=/usr/bin/sleep 5\nExecStartPost=/usr/bin/sh -c 'echo post-1 >> {}; echo started > {}; while [ ! -e {} ]; do /usr/bin/sleep 0.01; done'\nExecStartPost=/usr/bin/sh -c 'echo post-2 >> {}'\n",
            events.display(),
            started.display(),
            release.display(),
            events.display(),
        ),
    );
    write(
        &session.root,
        "post-failure.service",
        "[Service]\nType=simple\nExecStart=/usr/bin/sleep 5\nExecStartPost=/usr/bin/false\n",
    );
    write(
        &session.root,
        "post-main-exits.service",
        "[Service]\nType=simple\nExecStart=/usr/bin/true\nExecStartPost=/usr/bin/sleep 0.05\n",
    );
    write(
        &session.root,
        "post-timeout.service",
        "[Service]\nType=simple\nExecStart=/usr/bin/sleep 5\nExecStartPost=/usr/bin/sleep 5\nTimeoutStartSec=100ms\n",
    );
    write(
        &session.root,
        "post-cancel.service",
        &format!(
            "[Service]\nType=simple\nExecStart=/usr/bin/sleep 5\nExecStartPost=/usr/bin/sh -c 'touch {}; exec /usr/bin/sleep 5'\nTimeoutStopSec=1s\n",
            started.display()
        ),
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());

    let queued = session.ctl(&["--no-block", "start", "post-ready"]);
    assert!(queued.status.success(), "{queued:?}");
    wait_lines(&events, 1);
    wait_lines(&started, 1);
    assert!(
        started.exists(),
        "ExecStartPost did not enter its held phase"
    );
    assert_eq!(
        session.ctl(&["is-active", "post-ready"]).status.code(),
        Some(3),
        "unit became active before ExecStartPost completed"
    );
    let properties = String::from_utf8(session.ctl(&["show", "post-ready"]).stdout).unwrap();
    let main_pid = properties
        .lines()
        .find_map(|line| line.strip_prefix("MainPID="))
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|pid| *pid > 1)
        .expect("started service should retain its main PID during ExecStartPost");
    let main_executable = fs::canonicalize("/usr/bin/sleep").unwrap();
    let executable_link = format!("/proc/{main_pid}/exe");
    let exec_deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < exec_deadline
        && !fs::read_link(&executable_link).is_ok_and(|exe| exe == main_executable)
    {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        fs::read_link(&executable_link).unwrap(),
        main_executable,
        "main executable was not preserved while ExecStartPost was running"
    );
    fs::write(&release, b"release\n").unwrap();
    wait_lines(&events, 2);
    let active_deadline = Instant::now() + Duration::from_secs(2);
    while session.ctl(&["is-active", "post-ready"]).status.code() != Some(0)
        && Instant::now() < active_deadline
    {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        session.ctl(&["is-active", "post-ready"]).status.code(),
        Some(0),
        "unit did not become active after ExecStartPost completed"
    );
    assert_eq!(
        fs::read_to_string(&events)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        ["post-1", "post-2"]
    );
    assert!(session.ctl(&["stop", "post-ready"]).status.success());

    let failed = session.ctl(&["start", "post-failure"]);
    assert_eq!(failed.status.code(), Some(1), "{failed:?}");
    assert!(String::from_utf8_lossy(&failed.stderr).contains("ExecStartPost exited with status 1"));

    let exited = session.ctl(&["start", "post-main-exits"]);
    assert_eq!(exited.status.code(), Some(1), "{exited:?}");
    assert!(
        String::from_utf8_lossy(&exited.stderr)
            .contains("main process exited during ExecStartPost"),
        "{exited:?}"
    );

    let timed = session.ctl(&["start", "post-timeout"]);
    assert_eq!(timed.status.code(), Some(1), "{timed:?}");
    assert!(
        String::from_utf8_lossy(&timed.stderr).contains("startup timed out"),
        "{timed:?}"
    );

    let queued = session.ctl(&["start", "--no-block", "post-cancel"]);
    assert!(queued.status.success(), "{queued:?}");
    for _ in 0..100 {
        if started.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(started.exists(), "ExecStartPost did not begin");
    let stopped = session.ctl(&["stop", "post-cancel"]);
    assert!(stopped.status.success(), "{stopped:?}");
    assert_eq!(
        session.ctl(&["is-active", "post-cancel"]).status.code(),
        Some(3)
    );
}

#[test]
fn isolate_stops_units_outside_target_closure_before_starting_target() {
    let session = Session::new().unwrap();
    assert!(session.ctl(&["stop", "default.target"]).status.success());
    write(
        &session.root,
        "default.target",
        "[Unit]\nRequires=old.service\n",
    );
    write(
        &session.root,
        "old.service",
        "[Service]\nType=simple\nExecStart=/usr/bin/sleep 5\n",
    );
    write(
        &session.root,
        "new.service",
        "[Service]\nType=simple\nExecStart=/usr/bin/sleep 5\n",
    );
    write(
        &session.root,
        "extra.service",
        "[Service]\nType=simple\nExecStart=/usr/bin/sleep 5\nExecStopPost=/usr/bin/sleep 0.5\n",
    );
    write(
        &session.root,
        "rescue.target",
        "[Unit]\nRequires=new.service\n",
    );
    write(
        &session.root,
        "emergency.target",
        "[Unit]\nRequires=new.service\n",
    );
    let reloaded = session.ctl(&["daemon-reload"]);
    assert!(reloaded.status.success(), "{reloaded:?}");
    assert!(session.ctl(&["start", "default.target"]).status.success());
    assert!(session.ctl(&["start", "extra.service"]).status.success());

    let mut isolated = Command::new(env!("CARGO_BIN_EXE_rynctl"))
        .args(["--user", "isolate", "rescue.target"])
        .env("XDG_RUNTIME_DIR", &session.root)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(80));
    assert!(
        isolated.try_wait().unwrap().is_none(),
        "isolation should be waiting for ExecStopPost"
    );
    write(
        &session.root,
        "aaa.target",
        "[Unit]\nDescription=New index\n",
    );
    let reload = session.ctl(&["daemon-reload"]);
    assert!(!reload.status.success(), "{reload:?}");
    assert!(String::from_utf8_lossy(&reload.stderr).contains("invalidate active target isolation"));
    let concurrent_start = session.ctl(&["start", "extra.service"]);
    assert_eq!(
        concurrent_start.status.code(),
        Some(1),
        "{concurrent_start:?}"
    );
    assert!(
        String::from_utf8_lossy(&concurrent_start.stderr)
            .contains("outside the target being isolated")
    );
    let isolated = isolated.wait_with_output().unwrap();
    assert!(isolated.status.success(), "{isolated:?}");
    assert_eq!(
        session.ctl(&["is-active", "rescue.target"]).status.code(),
        Some(0)
    );
    assert_eq!(
        session.ctl(&["is-active", "new.service"]).status.code(),
        Some(0)
    );
    assert_eq!(
        session.ctl(&["is-active", "default.target"]).status.code(),
        Some(3)
    );
    assert_eq!(
        session.ctl(&["is-active", "old.service"]).status.code(),
        Some(3)
    );
    assert_eq!(
        session.ctl(&["is-active", "extra.service"]).status.code(),
        Some(3)
    );
    assert!(session.ctl(&["rescue"]).status.success());
    let emergency = session.ctl(&["emergency"]);
    assert!(emergency.status.success(), "{emergency:?}");
    assert_eq!(
        session
            .ctl(&["is-active", "emergency.target"])
            .status
            .code(),
        Some(0)
    );
    assert_eq!(
        session.ctl(&["is-active", "rescue.target"]).status.code(),
        Some(3)
    );
}

#[test]
fn log_follow_waits_for_data_and_survives_unit_removal() {
    use rynit::log_protocol::{Batch, Cursor, Entry};
    let session = Session::new().unwrap();
    write(
        &session.root,
        "output.service",
        "[Service]\nType=exec\nExecStart=/usr/bin/echo 'a line from the worker'\n",
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    let address = SocketAddrUnix::new(session.root.join("rynit/control")).unwrap();
    let request = |operation: &str, cursor: Cursor| {
        let fd = rynit::ipc::socket(SocketFlags::empty()).unwrap();
        net::sockopt::set_socket_timeout(
            &fd,
            net::sockopt::Timeout::Recv,
            Some(Duration::from_secs(6)),
        )
        .unwrap();
        net::connect(&fd, &address).unwrap();
        net::send(
            &fd,
            format!("R1\n{operation}\n{}", cursor.request()).as_bytes(),
            SendFlags::NOSIGNAL,
        )
        .unwrap();
        fd
    };
    let receive = |fd: &rustix::fd::OwnedFd| {
        let mut bytes = [0; rynit::ipc::MAX_RESPONSE];
        let (_, len) = net::recv(fd, &mut bytes[..], RecvFlags::TRUNC).unwrap();
        std::str::from_utf8(&bytes[..len])
            .unwrap()
            .strip_prefix("R1\n0\n")
            .unwrap()
            .to_owned()
    };
    let cursor = Cursor::default();
    let first = receive(&request("logs-fetch", cursor));
    let first = Batch::parse(&first, cursor).unwrap();
    let cursor = Cursor {
        epoch: first.epoch,
        seq: first.available,
    };
    let follower = request("logs-wait", cursor);
    let mut pending = [0; 16];
    assert_eq!(
        net::recv(&follower, &mut pending[..], RecvFlags::DONTWAIT),
        Err(rustix::io::Errno::AGAIN)
    );
    assert!(
        session
            .ctl(&["--no-block", "start", "output"])
            .status
            .success()
    );
    let updated = receive(&follower);
    let batch = Batch::parse(&updated, cursor).unwrap();
    let record = Entry::parse(batch.records.lines().next().unwrap()).unwrap();
    assert_eq!(record.message, "a line from the worker");
    assert!(session.ctl(&["stop", "output"]).status.success());
    fs::remove_file(session.root.join("unit/output.service")).unwrap();
    assert!(session.ctl(&["daemon-reload"]).status.success());
    let updated = receive(&request("logs-fetch", cursor));
    let batch = Batch::parse(&updated, cursor).unwrap();
    assert_eq!(
        Entry::parse(batch.records.lines().next().unwrap())
            .unwrap()
            .unit,
        "output.service"
    );
}

#[test]
fn training_saves_one_snapshot_per_boot_and_rejects_reloaded_configuration() {
    let session = Session::start(true).unwrap();
    let learn = || {
        Command::new(env!("CARGO_BIN_EXE_rynalyze"))
            .args(["--user", "learn"])
            .env("XDG_RUNTIME_DIR", &session.root)
            .env("XDG_STATE_HOME", session.root.join("state"))
            .output()
            .unwrap()
    };
    let first = learn();
    assert!(first.status.success(), "{:?}", first);
    assert!(String::from_utf8_lossy(&first.stdout).contains("Recorded 1 startup durations"));
    let repeated = learn();
    assert!(repeated.status.success());
    assert!(String::from_utf8_lossy(&repeated.stdout).contains("already recorded"));
    assert!(session.ctl(&["daemon-reload"]).status.success());
    let reloaded = learn();
    assert!(!reloaded.status.success());
    assert!(String::from_utf8_lossy(&reloaded.stderr).contains("boot samples unavailable"));
}

#[test]
fn adaptive_boot_uses_saved_estimates_and_keeps_collecting_samples() {
    use rynit::{config::Unit, scheduler};

    let session = Session::with_setup(&["--schedule", "adaptive", "--jobs", "1"], &[], |root| {
        let path = root.join("unit/base.service");
        let unit = Unit::parse("base.service", &fs::read_to_string(&path)?, path)?;
        let cpus = std::thread::available_parallelism().map_or(1, usize::from);
        let state = root.join("state/rynit/scheduler");
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&state)?;
        let data = format!(
            "RYNIT-SCHEDULE-1\tdefault.target\t{cpus}\t1\t{}\t1\nbase.service\t{:016x}\t20000\t2\n",
            scheduler::kernel_boot_id()?,
            scheduler::fingerprint(&unit),
        );
        let profile = state.join(format!("default.target.{cpus}c.1j.profile"));
        fs::write(&profile, data)?;
        fs::set_permissions(profile, fs::Permissions::from_mode(0o600))
    })
    .unwrap();
    let output = session.ctl(&["status"]);
    assert!(output.status.success(), "{output:?}");
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("Scheduling: adaptive (1 estimates)"),
        "{output:?}"
    );

    let output = Command::new(env!("CARGO_BIN_EXE_rynalyze"))
        .args(["--user", "learn"])
        .env("XDG_RUNTIME_DIR", &session.root)
        .env("XDG_STATE_HOME", session.root.join("state"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).contains("Recorded 1 startup durations"));
}

fn lines(path: &Path) -> usize {
    fs::read_to_string(path).map_or(0, |contents| contents.lines().count())
}

fn wait_lines(path: &Path, minimum: usize) {
    // Debug integration tests run under guest package builds as well as on a
    // developer host. Allow a timerfd event to be serviced under VM load
    // without turning this into a boot-time performance assertion.
    let deadline = Instant::now() + Duration::from_secs(10);
    while lines(path) < minimum && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        lines(path) >= minimum,
        "{} did not reach {minimum} lines",
        path.display()
    );
}

fn counter_service(session: &Session, name: &str, filename: &str) -> PathBuf {
    let output = session.root.join(filename);
    write(
        &session.root,
        name,
        &format!(
            "[Service]\nType=oneshot\nExecStart=/usr/bin/sh -c 'echo event >> {}'\n",
            output.display()
        ),
    );
    output
}

#[test]
fn timers_fire_repeat_and_cancel_without_eager_service_activation() {
    let session = Session::new().unwrap();
    let recurring = counter_service(&session, "repeat.service", "recurring");
    let late = counter_service(&session, "late.service", "late");
    write(
        &session.root,
        "repeat.timer",
        "[Timer]\nOnActiveSec=150ms\nOnUnitActiveSec=100ms\n",
    );
    write(&session.root, "late.timer", "[Timer]\nOnBootSec=1ms\n");
    assert!(session.ctl(&["daemon-reload"]).status.success());
    assert_eq!(
        session.ctl(&["is-active", "repeat.service"]).status.code(),
        Some(3)
    );
    assert!(session.ctl(&["start", "repeat.timer"]).status.success());
    let listing = session.ctl(&["list-timers", "--json"]);
    assert!(listing.status.success());
    let json = String::from_utf8(listing.stdout).unwrap();
    assert!(json.contains("\"unit\":\"repeat.timer\""));
    assert!(json.contains("\"activates\":\"repeat.service\""));
    assert!(!json.contains("late.timer"));
    wait_lines(&recurring, 3);
    assert!(session.ctl(&["start", "late.timer"]).status.success());
    wait_lines(&late, 1);
    assert!(session.ctl(&["stop", "repeat.timer"]).status.success());
    // Allow a previously accepted invocation to finish before checking that
    // stopped timers cannot enqueue fresh work.
    std::thread::sleep(Duration::from_millis(130));
    let before = lines(&recurring);
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(lines(&recurring), before);
    assert_eq!(lines(&late), 1);
    assert_eq!(
        session.ctl(&["is-active", "repeat.timer"]).status.code(),
        Some(3)
    );
}

#[test]
fn daemon_reload_rejects_changed_active_calendar_timer_rules() {
    let session = Session::new().unwrap();
    write(
        &session.root,
        "calendar.service",
        "[Service]\nType=oneshot\nExecStart=/usr/bin/true\n",
    );
    write(
        &session.root,
        "calendar.timer",
        "[Timer]\nOnCalendar=hourly\n",
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    assert!(session.ctl(&["start", "calendar.timer"]).status.success());

    write(
        &session.root,
        "calendar.timer",
        "[Timer]\nOnCalendar=daily\n",
    );
    let changed = session.ctl(&["daemon-reload"]);
    assert!(!changed.status.success(), "{changed:?}");
    assert!(
        String::from_utf8_lossy(&changed.stderr)
            .contains("stop calendar.timer before changing its definition")
    );
    assert!(
        session
            .ctl(&["is-active", "calendar.timer"])
            .status
            .success()
    );

    assert!(session.ctl(&["stop", "calendar.timer"]).status.success());
    let reloaded = session.ctl(&["daemon-reload"]);
    assert!(reloaded.status.success(), "{reloaded:?}");
}

#[test]
fn persistent_calendar_timer_catches_up_once_and_records_its_occurrence() {
    let session = Session::new().unwrap();
    let output = counter_service(&session, "missed.service", "missed-count");
    write(
        &session.root,
        "missed.timer",
        "[Timer]\nOnCalendar=hourly\nPersistent=yes\n",
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());

    let state = session.root.join("state/rynit/timers");
    fs::create_dir_all(state.parent().unwrap()).unwrap();
    fs::DirBuilder::new().mode(0o700).create(&state).unwrap();
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let latest_hour = now / 3_600 * 3_600;
    let old_stamp = (latest_hour - 7_200) * 1_000_000_000;
    let state_file = state.join("missed.timer.stamp");
    fs::write(&state_file, format!("{old_stamp}\n")).unwrap();
    fs::set_permissions(&state_file, fs::Permissions::from_mode(0o600)).unwrap();

    assert!(session.ctl(&["start", "missed.timer"]).status.success());
    wait_lines(&output, 1);
    let stored = fs::read_to_string(&state_file)
        .unwrap()
        .trim()
        .parse::<u64>()
        .unwrap();
    assert!(stored > old_stamp);
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(lines(&output), 1);
    assert!(session.ctl(&["stop", "missed.timer"]).status.success());

    fs::remove_file(&output).unwrap();
    assert!(session.ctl(&["start", "missed.timer"]).status.success());
    std::thread::sleep(Duration::from_millis(150));
    assert!(
        !output.exists(),
        "a processed calendar occurrence fired twice"
    );
    assert!(session.ctl(&["stop", "missed.timer"]).status.success());
}

#[test]
fn path_recovers_replaced_ancestors_without_following_symlinks() {
    use std::os::unix::fs::symlink;
    let session = Session::new().unwrap();
    let output = counter_service(&session, "arrival.service", "arrival-count");
    let prefix = session.root.join("work");
    let watched = prefix.join("nested/flag");
    write(
        &session.root,
        "arrival.path",
        &format!("[Path]\nPathExists={}\n", watched.display()),
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    assert!(session.ctl(&["start", "arrival.path"]).status.success());
    assert!(!output.exists());
    fs::create_dir_all(watched.parent().unwrap()).unwrap();
    fs::write(&watched, b"first").unwrap();
    wait_lines(&output, 1);
    let moved = session.root.join("away");
    fs::rename(&prefix, &moved).unwrap();
    symlink(&moved, &prefix).unwrap();
    fs::write(moved.join("nested/flag"), b"outside the watched tree").unwrap();
    std::thread::sleep(Duration::from_millis(180));
    assert_eq!(lines(&output), 1);
    fs::remove_file(&prefix).unwrap();
    fs::create_dir_all(watched.parent().unwrap()).unwrap();
    fs::write(&watched, b"second").unwrap();
    wait_lines(&output, 2);
    assert!(session.ctl(&["stop", "arrival.path"]).status.success());
    fs::remove_file(&watched).unwrap();
    fs::write(&watched, b"stopped").unwrap();
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(lines(&output), 2);
}

#[test]
fn path_detects_writable_close_and_directory_content() {
    let session = Session::new().unwrap();
    let changed = counter_service(&session, "change.service", "change-count");
    let queued = counter_service(&session, "queue.service", "queue-count");
    let file = session.root.join("tracked");
    let queue = session.root.join("queue");
    fs::write(&file, b"already present").unwrap();
    fs::create_dir(&queue).unwrap();
    write(
        &session.root,
        "change.path",
        &format!("[Path]\nPathChanged={}\n", file.display()),
    );
    write(
        &session.root,
        "queue.path",
        &format!("[Path]\nDirectoryNotEmpty={}\n", queue.display()),
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    assert!(session.ctl(&["start", "change.path"]).status.success());
    assert!(session.ctl(&["start", "queue.path"]).status.success());
    assert!(!changed.exists() && !queued.exists());
    fs::write(&file, b"now changed").unwrap();
    fs::write(queue.join("first"), b"work").unwrap();
    wait_lines(&changed, 1);
    wait_lines(&queued, 1);
    fs::write(queue.join("second"), b"same nonempty state").unwrap();
    std::thread::sleep(Duration::from_millis(140));
    assert_eq!(lines(&queued), 1);
    let new = session.root.join("replacement");
    fs::write(&new, b"new inode").unwrap();
    fs::rename(new, &file).unwrap();
    wait_lines(&changed, 2);
}

#[test]
fn path_modified_fires_while_file_remains_open() {
    use std::io::Write;
    let session = Session::new().unwrap();
    let output = counter_service(&session, "modified.service", "modified-count");
    let file = session.root.join("live-config");
    fs::write(&file, b"initial").unwrap();
    write(
        &session.root,
        "modified.path",
        &format!("[Path]\nPathModified={}\n", file.display()),
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    assert!(session.ctl(&["start", "modified.path"]).status.success());
    assert!(!output.exists());

    let mut handle = fs::OpenOptions::new().append(true).open(&file).unwrap();
    handle.write_all(b" changed").unwrap();
    wait_lines(&output, 1);
    assert_eq!(lines(&output), 1, "one write produces one activation");
    drop(handle);
    assert!(session.ctl(&["stop", "modified.path"]).status.success());
}

#[test]
fn path_exists_glob_tracks_matching_directories_and_files_without_following_symlinks() {
    use std::os::unix::fs::symlink;
    let session = Session::new().unwrap();
    let output = counter_service(&session, "glob.service", "glob-count");
    let pattern = session.root.join("work-*/nested/*.ready");
    let escaped_pattern = session.root.join("literal-\\*.ready");
    write(
        &session.root,
        "glob.path",
        &format!(
            "[Path]\nPathExistsGlob={}\nPathExistsGlob={}\n",
            pattern.display(),
            escaped_pattern.display()
        ),
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    assert!(session.ctl(&["start", "glob.path"]).status.success());
    assert!(!output.exists());

    let outside = session.root.join("outside");
    fs::create_dir_all(outside.join("nested")).unwrap();
    fs::create_dir(session.root.join("work-linked")).unwrap();
    symlink(&outside, session.root.join("work-linked/nested")).unwrap();
    fs::write(outside.join("nested/ignored.ready"), b"outside").unwrap();
    let first_tree = session.root.join("work-a/nested");
    fs::create_dir_all(&first_tree).unwrap();
    let second_tree = session.root.join("work-b/nested");
    fs::create_dir_all(&second_tree).unwrap();
    fs::write(first_tree.join("ignored.tmp"), b"not a match").unwrap();
    std::thread::sleep(Duration::from_millis(180));
    assert!(
        !output.exists(),
        "unmatched names and symlinked directories stay inactive"
    );

    let first_match = first_tree.join("arrival.ready");
    fs::write(&first_match, b"match").unwrap();
    wait_lines(&output, 1);
    fs::remove_file(first_match).unwrap();
    std::thread::sleep(Duration::from_millis(180));
    fs::write(second_tree.join("second.ready"), b"second match").unwrap();
    wait_lines(&output, 2);
    fs::write(
        session.root.join("literal-x.ready"),
        b"not a literal-star match",
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(180));
    assert_eq!(lines(&output), 2, "escaped wildcard matches a literal star");
    fs::write(session.root.join("literal-*.ready"), b"literal star").unwrap();
    wait_lines(&output, 3);
    assert!(session.ctl(&["stop", "glob.path"]).status.success());
}

#[test]
fn one_path_unit_triggers_on_any_condition_without_duplicate_starts() {
    let session = Session::new().unwrap();
    let output = counter_service(&session, "multi.service", "multi-path-count");
    let existing = session.root.join("ready");
    let changed = session.root.join("config");
    let queue = session.root.join("queue");
    fs::write(&changed, b"initial").unwrap();
    fs::create_dir(&queue).unwrap();
    write(
        &session.root,
        "multi.path",
        &format!(
            "[Path]\nPathExists={}\nPathChanged={}\nDirectoryNotEmpty={}\nPathExists={}\n",
            existing.display(),
            changed.display(),
            queue.display(),
            existing.display()
        ),
    );
    assert!(session.ctl(&["daemon-reload"]).status.success());
    assert!(session.ctl(&["start", "multi.path"]).status.success());
    assert!(!output.exists(), "only PathChanged is initially satisfied");

    fs::write(&existing, b"ready").unwrap();
    wait_lines(&output, 1);
    std::thread::sleep(Duration::from_millis(130));
    fs::write(&changed, b"updated").unwrap();
    wait_lines(&output, 2);
    std::thread::sleep(Duration::from_millis(130));
    fs::write(queue.join("job"), b"queued").unwrap();
    wait_lines(&output, 3);
    std::thread::sleep(Duration::from_millis(130));
    assert_eq!(
        lines(&output),
        3,
        "duplicate and overlapping events coalesce"
    );
    assert!(session.ctl(&["stop", "multi.path"]).status.success());
}
