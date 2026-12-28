use rynit::{
    config::{Graph, StorageSources, Unit as ServiceUnit},
    ipc, manager, scheduler,
};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(Default)]
struct Report {
    init_ms: u64,
    ready_ms: Option<u64>,
    target: String,
    pid: u32,
    units: Vec<Unit>,
}

struct Unit {
    name: String,
    start: Option<u64>,
    ready: Option<u64>,
    state: String,
    observed_runtime_us: Option<u64>,
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("rynalyze: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> io::Result<()> {
    let mut user = false;
    let mut json = false;
    let mut dirs = Vec::new();
    let mut fstab = None;
    let mut crypttab = None;
    let mut command = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--user" => user = true,
            "--json" => json = true,
            "--config" => dirs
                .push(PathBuf::from(args.next().ok_or_else(|| {
                    io::Error::other("--config requires a directory")
                })?)),
            "--fstab" if fstab.is_none() => {
                fstab =
                    Some(PathBuf::from(args.next().ok_or_else(|| {
                        io::Error::other("--fstab requires a file")
                    })?));
            }
            "--crypttab" if crypttab.is_none() => {
                crypttab =
                    Some(PathBuf::from(args.next().ok_or_else(|| {
                        io::Error::other("--crypttab requires a file")
                    })?));
            }
            "--help" | "-h" => {
                println!(
                    "Usage: rynalyze [--user] [--json] COMMAND\nCommands: learn, time, latency, blame, critical-chain, plot, graph, verify, compile, security, overhead, bottlenecks, optimize\nverify/security accept --config DIRECTORY, --fstab FILE and --crypttab FILE.\ncompile accepts --fstab /etc/fstab and --crypttab /etc/crypttab for native storage modes."
                );
                return Ok(());
            }
            _ if command.is_none() => command = Some(arg),
            _ => return Err(io::Error::other(format!("unexpected argument {arg}"))),
        }
    }
    let command = command.as_deref().unwrap_or("time");
    if crypttab.is_some() && (fstab.is_none() || user) {
        return Err(io::Error::other(
            "--crypttab requires --fstab and system mode",
        ));
    }
    let storage = StorageSources {
        fstab: fstab.as_deref(),
        crypttab: crypttab.as_deref(),
    };
    if json && command != "time" {
        return Err(io::Error::other("--json is available for time"));
    }
    if command == "compile" {
        let uid = rustix::process::geteuid().as_raw();
        if user || uid != 0 || !dirs.is_empty() {
            return Err(io::Error::other(
                "compile requires root and the standard system unit directories",
            ));
        }
        if fstab
            .as_deref()
            .is_some_and(|path| path != Path::new(rynit::fstab::PATH))
        {
            return Err(io::Error::other(
                "compile expects /etc/fstab in native fstab mode",
            ));
        }
        if storage
            .crypttab
            .is_some_and(|path| path != Path::new(rynit::crypttab::PATH))
        {
            return Err(io::Error::other(
                "compile expects /etc/crypttab in native crypttab mode",
            ));
        }
        let path = Path::new(rynit::config::cache::PATH);
        let count =
            rynit::config::cache::compile(&rynit::config::system_dirs(), uid, storage, path)?;
        println!("Compiled {count} units to {}", path.display());
        return Ok(());
    }
    if matches!(command, "verify" | "security") {
        if dirs.is_empty() {
            dirs = if user {
                vec![manager::user_config()?]
            } else {
                rynit::config::system_dirs()
            };
        }
        let graph = Graph::load_with_storage(&dirs, rustix::process::geteuid().as_raw(), storage)?;
        if graph.units.is_empty() {
            return Err(io::Error::other("no units found"));
        }
        if command == "verify" {
            println!(
                "Validated {} units and {} ordering edges",
                graph.units.len(),
                graph.prerequisites.edge_count()
            );
        } else {
            for unit in graph.units.iter().filter(|unit| unit.kind.is_service()) {
                println!("{}", unit.name);
                let findings = security_findings(unit, user);
                if findings.is_empty() {
                    println!("  no configured hardening gaps detected");
                } else {
                    for (severity, detail) in findings {
                        println!("  {severity}: {detail}");
                    }
                }
            }
            println!("Findings describe unit configuration; they do not prove runtime isolation.");
        }
        return Ok(());
    }
    if !dirs.is_empty() || fstab.is_some() || crypttab.is_some() {
        return Err(io::Error::other(
            "--config is available for verify and security",
        ));
    }
    if command == "learn" {
        return learn(user);
    }
    if !matches!(
        command,
        "time"
            | "latency"
            | "blame"
            | "critical-chain"
            | "plot"
            | "graph"
            | "overhead"
            | "bottlenecks"
            | "optimize"
    ) {
        return Err(io::Error::other(format!("unsupported command {command}")));
    }
    if command == "graph" {
        println!("digraph rynit {{");
        for_each_page(user, "graph", 1, |line| {
            let mut names = line.split('\t');
            if let Some(unit) = names.next() {
                println!("  \"{unit}\";");
                for dep in names {
                    println!("  \"{dep}\" -> \"{unit}\";");
                }
            }
            Ok(())
        })?;
        println!("}}");
        return Ok(());
    }
    let report = Report::read(user)?;
    match command {
        "time" => report.print_time(json),
        "latency" => report.print_latency(),
        "blame" => {
            let mut durations: Vec<_> = report
                .units
                .iter()
                .filter_map(|unit| {
                    Some((
                        unit.ready?.saturating_sub(unit.start?),
                        unit.observed_runtime_us,
                        &unit.name,
                    ))
                })
                .collect();
            durations.sort_unstable_by(|a, b| b.cmp(a));
            for (ms, runtime, name) in durations {
                if let Some(runtime) = runtime {
                    println!("{ms:>8} ms  child observed {runtime:>8} us  {name}");
                } else {
                    println!("{ms:>8} ms  child runtime unavailable  {name}");
                }
            }
        }
        "critical-chain" => report.critical_chain(&page(user, "graph", 1)?),
        "optimize" => report.optimize(&page(user, "graph", 1)?),
        "plot" => report.plot(),
        "overhead" => overhead(report.pid)?,
        "bottlenecks" => {
            for kind in ["cpu", "memory", "io"] {
                match fs::read_to_string(format!("/proc/pressure/{kind}")) {
                    Ok(contents) => print!("{kind} pressure\n{contents}"),
                    Err(err) => println!("{kind} pressure unavailable ({err})"),
                }
            }
        }
        _ => unreachable!("validated command"),
    }
    Ok(())
}

fn learn(user: bool) -> io::Result<()> {
    let mut cursor = 0;
    let mut provenance = None;
    let mut samples = BTreeMap::new();
    loop {
        let reply = ipc::call(user, "boot-samples", &cursor.to_string())?;
        if reply.code != 0 {
            return Err(io::Error::other(reply.body.trim().to_owned()));
        }
        let mut lines = reply.body.lines();
        let invalid = || io::Error::other("invalid boot sample response");
        let mut header = lines.next().ok_or_else(invalid)?.split('\t');
        let (Some(epoch), Some(target), Some(cpus), Some(jobs), Some(next)) = (
            header.next(),
            header.next(),
            header.next(),
            header.next(),
            header.next(),
        ) else {
            return Err(invalid());
        };
        let storage_jobs = match header.next() {
            Some(cap) => Some(cap.parse().map_err(io::Error::other)?),
            None => None,
        };
        if header.next().is_some() {
            return Err(invalid());
        }
        let epoch = epoch.parse::<u64>().map_err(io::Error::other)?;
        let context = scheduler::Context {
            target: target.into(),
            cpus: cpus.parse().map_err(io::Error::other)?,
            jobs: jobs.parse().map_err(io::Error::other)?,
            storage_jobs,
        };
        context.validate()?;
        match &provenance {
            Some((previous_epoch, previous_context))
                if *previous_epoch != epoch || previous_context != &context =>
            {
                return Err(invalid());
            }
            Some(_) => {}
            None => provenance = Some((epoch, context)),
        }
        for line in lines {
            let mut fields = line.split('\t');
            let (Some(name), Some(fingerprint), Some(duration)) =
                (fields.next(), fields.next(), fields.next())
            else {
                return Err(invalid());
            };
            if fields.next().is_some() {
                return Err(invalid());
            }
            if !rynit::config::valid_name(name)
                || samples
                    .insert(
                        name.to_owned(),
                        scheduler::Sample::parse(fingerprint, duration)?,
                    )
                    .is_some()
            {
                return Err(invalid());
            }
        }
        let next = next.parse::<usize>().map_err(io::Error::other)?;
        if next == 0 {
            break;
        }
        if next != cursor + scheduler::PAGE || next > 4096 {
            return Err(invalid());
        }
        cursor = next;
    }
    let (epoch, context) =
        provenance.ok_or_else(|| io::Error::other("missing boot sample provenance"))?;
    let boot = scheduler::kernel_boot_id()?;
    let count = scheduler::learn(user, &context, &boot, epoch, samples)?;
    if count > 0 {
        println!(
            "Recorded {count} startup durations for {} ({} CPUs, {} jobs)",
            context.target, context.cpus, context.jobs
        );
    } else {
        println!("Startup samples from this boot are already recorded");
    }
    Ok(())
}

fn page(user: bool, command: &str, size: usize) -> io::Result<String> {
    let mut out = String::new();
    let mut response_buffer = Vec::new();
    let mut index = 0;
    loop {
        let (code, body) = ipc::call_into(user, command, &index.to_string(), &mut response_buffer)?;
        if code != 0 {
            return Err(io::Error::other(body));
        }
        let count = body.lines().filter(|line| !line.starts_with("@\t")).count();
        out.push_str(body);
        if count < size {
            break;
        }
        index += count;
    }
    Ok(out)
}

fn for_each_page(
    user: bool,
    command: &str,
    size: usize,
    mut visit: impl FnMut(&str) -> io::Result<()>,
) -> io::Result<()> {
    let mut response_buffer = Vec::new();
    let mut index = 0;
    loop {
        let (code, body) = ipc::call_into(user, command, &index.to_string(), &mut response_buffer)?;
        if code != 0 {
            return Err(io::Error::other(body));
        }
        let mut count = 0;
        for line in body.lines() {
            count += usize::from(!line.starts_with("@\t"));
            visit(line)?;
        }
        if count < size {
            break;
        }
        index += count;
    }
    Ok(())
}

impl Report {
    fn read(user: bool) -> io::Result<Self> {
        let mut report = Self::default();
        for_each_page(user, "times", 96, |line| {
            parse_timing_line(line, &mut report)
        })?;
        if report.pid == 0 {
            return Err(io::Error::other("missing timing header"));
        }
        Ok(report)
    }

    fn print_time(&self, json: bool) {
        if json {
            let mut out = format!(
                "{{\"manager_init_ms\":{},\"target_ready_ms\":{},\"target\":",
                self.init_ms,
                number(self.ready_ms)
            );
            ipc::json_string(&mut out, &self.target);
            out.push_str(",\"units\":[");
            for (index, unit) in self.units.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str("{\"unit\":");
                ipc::json_string(&mut out, &unit.name);
                let _ = write!(
                    out,
                    ",\"start_ms\":{},\"ready_ms\":{},\"state\":",
                    number(unit.start),
                    number(unit.ready)
                );
                ipc::json_string(&mut out, &unit.state);
                let _ = write!(
                    out,
                    ",\"observed_runtime_us\":{}",
                    number(unit.observed_runtime_us)
                );
                out.push('}');
            }
            println!("{out}]}}");
        } else {
            println!("Manager initialization {} ms", self.init_ms);
            match self.ready_ms {
                Some(ms) => println!(
                    "{} ready after {ms} ms of manager elapsed time",
                    self.target
                ),
                None => println!("{} waiting for readiness", self.target),
            }
        }
    }

    fn print_latency(&self) {
        println!("Manager initialization: {} ms", self.init_ms);
        match self.ready_ms {
            Some(ms) => println!("{} readiness: {ms} ms from manager entry", self.target),
            None => println!("{} readiness: pending", self.target),
        }

        let mut measured: Vec<_> = self
            .units
            .iter()
            .filter_map(|unit| Some((unit.ready?.saturating_sub(unit.start?), unit)))
            .collect();
        measured.sort_unstable_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
        if measured.is_empty() {
            println!("No completed unit start-to-ready intervals are available.");
            return;
        }
        println!("Observed unit start-to-ready intervals (not pure execution time):");
        for (duration, unit) in measured {
            println!("{duration:>8} ms  {:<12} {}", unit.state, unit.name);
        }
    }

    fn optimize(&self, graph: &str) {
        let chain = self.critical_chain_units(graph);
        if chain.is_empty() {
            println!("No completed critical-chain timings are available.");
            return;
        }
        println!("Measured critical chain for {}:", self.target);
        let mut total = 0u64;
        let mut longest: Option<(&Unit, u64)> = None;
        for unit in chain.iter().rev() {
            let Some(duration) = unit_duration(unit) else {
                continue;
            };
            total = total.saturating_add(duration);
            if longest.is_none_or(|(_, previous)| duration > previous) {
                longest = Some((unit, duration));
            }
            println!("{duration:>8} ms  {}", unit.name);
        }
        println!("Sum of listed unit intervals: {total} ms");
        if let Some((unit, duration)) = longest {
            println!(
                "Largest measured interval: {} ({duration} ms). Inspect its required work and dependencies.",
                unit.name
            );
        }
        println!("No configuration was changed; essential readiness was not deferred.");
    }

    fn critical_chain(&self, graph: &str) {
        for unit in self.critical_chain_units(graph).into_iter().rev() {
            let start = unit.start.unwrap_or_default();
            let end = unit
                .ready
                .map(|time| format!("+{} ms", time.saturating_sub(start)))
                .unwrap_or_else(|| "pending".to_owned());
            println!("@{start:>6} ms  {end:<12} {}", unit.name);
        }
    }

    fn critical_chain_units<'a>(&'a self, graph: &str) -> Vec<&'a Unit> {
        let timings: BTreeMap<_, _> = self
            .units
            .iter()
            .map(|unit| (unit.name.as_str(), unit))
            .collect();
        let graph: BTreeMap<_, _> = graph
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .collect();
        let mut chain = Vec::new();
        let mut current = self.target.as_str();
        for _ in 0..self.units.len() {
            let Some(unit) = timings.get(current) else {
                break;
            };
            let Some(start) = unit.start else {
                break;
            };
            chain.push(*unit);
            let blocker = graph
                .get(current)
                .into_iter()
                .flat_map(|deps| deps.split('\t'))
                .filter_map(|dep| {
                    let unit = timings.get(dep)?;
                    let end = unit.ready?;
                    (end <= start).then_some((end, dep))
                })
                .max();
            if let Some((_, dep)) = blocker {
                current = dep;
            } else {
                break;
            }
        }
        chain
    }

    fn plot(&self) {
        let mut measured: Vec<_> = self
            .units
            .iter()
            .filter_map(|unit| Some((unit.start?, unit.ready?, &unit.name)))
            .collect();
        measured.sort_unstable();
        let height = 58 + measured.len() * 25;
        let last = measured.iter().map(|row| row.1).max().unwrap_or(1).max(1);
        println!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1120\" height=\"{height}\" viewBox=\"0 0 1120 {height}\" role=\"img\" aria-label=\"Rynit service startup timeline\">"
        );
        println!(
            "<rect width=\"100%\" height=\"100%\" fill=\"#f8fafc\"/><g font-family=\"monospace\" font-size=\"13\" fill=\"#132039\"><text x=\"14\" y=\"22\">Rynit service startup · 0–{last} ms from manager entry</text>"
        );
        for (row, (start, end, name)) in measured.into_iter().enumerate() {
            let y = 46 + row * 25;
            let x = 285 + start.saturating_mul(800) / last;
            let len = (end.saturating_sub(start).saturating_mul(800) / last).max(2);
            println!(
                "<text x=\"14\" y=\"{y}\">{name}</text><rect x=\"{x}\" y=\"{}\" width=\"{len}\" height=\"12\" rx=\"3\" fill=\"#246cde\"><title>{name} {start}–{end} ms</title></rect>",
                y - 11
            );
        }
        println!("</g></svg>");
    }
}

fn parse_timing_line(line: &str, report: &mut Report) -> io::Result<()> {
    let mut fields = line.split('\t');
    let (Some(first), Some(second), Some(third), Some(fourth)) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return Err(io::Error::other("invalid timing report"));
    };
    match (first, second, third, fourth, fields.next(), fields.next()) {
        ("@", init, boot, target, Some(pid), None) => {
            report.init_ms = init.parse().map_err(io::Error::other)?;
            report.ready_ms = boot.parse().ok();
            report.target = target.into();
            report.pid = pid.parse().map_err(io::Error::other)?;
        }
        ("@", _, _, _, _, _) => return Err(io::Error::other("invalid timing report")),
        (name, start, end, state, None, None) => report.units.push(Unit {
            name: name.into(),
            start: start.parse().ok(),
            ready: end.parse().ok(),
            state: state.into(),
            observed_runtime_us: None,
        }),
        (name, start, end, state, Some(runtime), None) => report.units.push(Unit {
            name: name.into(),
            start: start.parse().ok(),
            ready: end.parse().ok(),
            state: state.into(),
            observed_runtime_us: runtime.parse().ok(),
        }),
        _ => return Err(io::Error::other("invalid timing report")),
    }
    Ok(())
}

fn unit_duration(unit: &Unit) -> Option<u64> {
    let start = unit.start?;
    let end = unit.ready?;
    Some(end.saturating_sub(start))
}

fn number(value: Option<u64>) -> String {
    value.map_or("null".into(), |value| value.to_string())
}

fn security_findings(unit: &ServiceUnit, user_manager: bool) -> Vec<(&'static str, &'static str)> {
    let mut findings = Vec::new();
    if !user_manager && unit.uid.unwrap_or_default() == 0 {
        findings.push(("HIGH", "runs with root credentials"));
    }
    if !unit.no_new_privileges {
        findings.push(("MEDIUM", "NoNewPrivileges is disabled"));
    }
    if unit.output == rynit::config::ServiceOutput::Console {
        findings.push(("MEDIUM", "has direct console access"));
    }
    if unit.seccomp_profile.is_none() {
        findings.push(("INFO", "no seccomp profile is configured"));
    }
    if !unit.capabilities.configured() {
        findings.push(("INFO", "no capability restriction is configured"));
    }
    if unit.mount_namespace.is_none() {
        findings.push(("INFO", "no mount namespace restriction is configured"));
    }
    findings
}

fn overhead(pid: u32) -> io::Result<()> {
    println!("Manager PID {pid}");
    let counters = parse_process_stat(&fs::read_to_string(format!("/proc/{pid}/stat"))?)?;
    // SAFETY: sysconf with _SC_CLK_TCK takes no pointers and has no memory-safety preconditions.
    let ticks_per_second = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    if ticks_per_second <= 0 {
        return Err(io::Error::other(
            "could not read the kernel clock tick rate",
        ));
    }
    let to_ms = |ticks: u64| {
        (u128::from(ticks) * 1_000 / ticks_per_second as u128).min(u64::MAX as u128) as u64
    };
    let user_ms = to_ms(counters.user_ticks);
    let system_ms = to_ms(counters.system_ticks);
    println!(
        "Cumulative CPU time: user {user_ms} ms, system {system_ms} ms, total {} ms",
        user_ms.saturating_add(system_ms)
    );
    println!(
        "Page faults: minor {}, major {}",
        counters.minor_faults, counters.major_faults
    );
    let contents = fs::read_to_string(format!("/proc/{pid}/status"))?;
    for line in contents.lines().filter(|line| {
        [
            "VmRSS:",
            "Threads:",
            "voluntary_ctxt_switches:",
            "nonvoluntary_ctxt_switches:",
        ]
        .iter()
        .any(|key| line.starts_with(key))
    }) {
        println!("{line}");
    }
    if let Ok(smaps) = fs::read_to_string(format!("/proc/{pid}/smaps_rollup")) {
        for line in smaps.lines().filter(|line| line.starts_with("Pss:")) {
            println!("{line}");
        }
    }
    Ok(())
}

struct ProcessCounters {
    minor_faults: u64,
    major_faults: u64,
    user_ticks: u64,
    system_ticks: u64,
}

fn parse_process_stat(contents: &str) -> io::Result<ProcessCounters> {
    let command_end = contents
        .rfind(')')
        .ok_or_else(|| io::Error::other("invalid process stat command field"))?;
    let fields: Vec<_> = contents[command_end + 1..].split_whitespace().collect();
    let parse = |index: usize, label: &str| -> io::Result<u64> {
        fields
            .get(index)
            .ok_or_else(|| io::Error::other("short process stat record"))?
            .parse()
            .map_err(|_| io::Error::other(format!("invalid process stat {label}")))
    };
    Ok(ProcessCounters {
        minor_faults: parse(7, "minor fault count")?,
        major_faults: parse(9, "major fault count")?,
        user_ticks: parse(11, "user CPU time")?,
        system_ticks: parse(12, "system CPU time")?,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        Report, Unit, overhead, parse_process_stat, parse_timing_line, security_findings,
        unit_duration,
    };
    use rynit::config::Unit as ServiceUnit;
    use std::path::PathBuf;

    #[test]
    fn latency_report_sorts_completed_intervals_and_ignores_pending_units() {
        let report = Report {
            init_ms: 2,
            ready_ms: Some(30),
            target: "graphical.target".into(),
            pid: 1,
            units: vec![
                Unit {
                    name: "fast.service".into(),
                    start: Some(4),
                    ready: Some(7),
                    state: "active".into(),
                    observed_runtime_us: Some(2_000),
                },
                Unit {
                    name: "slow.service".into(),
                    start: Some(8),
                    ready: Some(20),
                    state: "active".into(),
                    observed_runtime_us: None,
                },
                Unit {
                    name: "pending.service".into(),
                    start: Some(21),
                    ready: None,
                    state: "activating".into(),
                    observed_runtime_us: None,
                },
            ],
        };
        let mut measured: Vec<_> = report
            .units
            .iter()
            .filter_map(|unit| Some((unit_duration(unit)?, unit.name.as_str())))
            .collect();
        measured.sort_unstable_by_key(|item| std::cmp::Reverse(item.0));
        assert_eq!(measured, [(12, "slow.service"), (3, "fast.service")]);
    }

    #[test]
    fn unit_duration_does_not_underflow_on_inconsistent_clock_data() {
        let unit = Unit {
            name: "unit.service".into(),
            start: Some(9),
            ready: Some(3),
            state: "active".into(),
            observed_runtime_us: None,
        };
        assert_eq!(unit_duration(&unit), Some(0));
    }

    #[test]
    fn timing_rows_parse_without_temporary_field_vectors() {
        let mut report = Report::default();
        parse_timing_line("@\t2\t30\tgraphical.target\t1", &mut report).unwrap();
        parse_timing_line("short.service\t3\t9\tactive", &mut report).unwrap();
        parse_timing_line("long.service\t10\t30\tactive\t5000", &mut report).unwrap();
        assert_eq!(report.pid, 1);
        assert_eq!(report.ready_ms, Some(30));
        assert_eq!(report.units.len(), 2);
        assert_eq!(report.units[0].observed_runtime_us, None);
        assert_eq!(report.units[1].observed_runtime_us, Some(5_000));
    }

    #[test]
    fn timing_rows_reject_missing_or_extra_fields() {
        let mut report = Report::default();
        for line in [
            "@\t2\t30\tgraphical.target",
            "@\t2\t30\tgraphical.target\t1\textra",
            "service.service\t1\t2",
            "service.service\t1\t2\tactive\t5\textra",
        ] {
            assert!(
                parse_timing_line(line, &mut report).is_err(),
                "accepted {line:?}"
            );
        }
    }

    #[test]
    fn process_stat_counters_handle_parentheses_in_the_command_name() {
        let counters = parse_process_stat(
            "42 (manager (worker)) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22",
        )
        .unwrap();
        assert_eq!(counters.minor_faults, 7);
        assert_eq!(counters.major_faults, 9);
        assert_eq!(counters.user_ticks, 11);
        assert_eq!(counters.system_ticks, 12);
    }

    #[test]
    fn process_stat_counters_reject_short_and_malformed_records() {
        assert!(parse_process_stat("42 no-command-close S 1 2").is_err());
        assert!(parse_process_stat("42 (manager) S 1 2 3 4 5 6 x 8 9 10 11 12").is_err());
    }

    #[test]
    fn overhead_reads_cpu_fault_and_memory_counters_for_a_live_process() {
        overhead(std::process::id()).unwrap();
    }

    #[test]
    fn security_report_lists_missing_hardening_and_respects_user_scope() {
        let root = ServiceUnit::parse(
            "unconfined.service",
            "[Service]\nExecStart=/usr/bin/true\nNoNewPrivileges=no\nConsole=yes\n",
            PathBuf::new(),
        )
        .unwrap();
        let findings = security_findings(&root, false);
        assert!(findings.contains(&("HIGH", "runs with root credentials")));
        assert!(findings.contains(&("MEDIUM", "NoNewPrivileges is disabled")));
        assert!(findings.contains(&("MEDIUM", "has direct console access")));
        assert!(findings.contains(&("INFO", "no seccomp profile is configured")));
        assert!(findings.contains(&("INFO", "no capability restriction is configured")));
        assert!(findings.contains(&("INFO", "no mount namespace restriction is configured")));
        assert!(!security_findings(&root, true).contains(&("HIGH", "runs with root credentials")));

        let hardened = ServiceUnit::parse(
            "hardened.service",
            "[Service]\nExecStart=/usr/bin/true\nUser=65534\nNoNewPrivileges=yes\nCapabilityBoundingSet=\nSeccompProfile=hardened\nPrivateTmp=yes\n",
            PathBuf::new(),
        )
        .unwrap();
        assert!(security_findings(&hardened, false).is_empty());
    }
}
