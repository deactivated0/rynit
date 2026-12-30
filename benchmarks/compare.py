#!/usr/bin/env python3
"""Compare PID 1 on a prepared Artix or Arch image using one console workload."""

import argparse
import gzip
import io
import json
from math import comb
import os
from pathlib import Path
import platform
import re
import shutil
import socket
import subprocess
import tempfile
import time

from boot import describe, lab, sha256
from hash_cache import Sha256Cache

MANAGERS = ("rynit", "dinit")
COMPARISON_MANAGERS = (
    "dinit", "s6", "openrc", "runit", "systemd", "busybox", "sysvinit", "shepherd", "finit",
)
ARCH_MANAGERS = frozenset(("systemd", "busybox", "sysvinit", "shepherd", "finit"))
READY = re.compile(
    r"^RYNIT_COMPARE_READY manager=(rynit|dinit|s6|openrc|runit|systemd|busybox|sysvinit|shepherd|finit) entry_ns=(\d+) ready_ns=(\d+) "
    r"pid1_rss_kib=(\d+) pid1_pss_kib=(\d+) workers=(\d+),(\d+),(\d+)"
    r"(?: pid1_read_calls=(\d+))?(?: build=(candidate|installed))?"
    r"(?: supervisor_rss_kib=(\d+) supervisor_pss_kib=(\d+) supervisor_count=(\d+))?"
    r"(?: launch=(sync|async))?$"
)
HEADLESS_CONSOLE = "TERM=dumb systemd.tty.rows.console=24 systemd.tty.columns.console=80"
METRICS = ("manager_to_ready_ms", "login_ready_ms", "pid1_rss_kib", "pid1_pss_kib")
SUPERVISORS = ("supervisor_rss_kib", "supervisor_pss_kib", "supervisor_count")
PERF_COUNTERS = ("cycles", "instructions", "cache-misses", "context-switches", "page-faults")
PERF_RECORD = re.compile(
    r"^RYNIT_COMPARE_PERF cycles=(\d+) instructions=(\d+) cache-misses=(\d+) "
    r"context-switches=(\d+) page-faults=(\d+)$"
)
PERF_ERROR = re.compile(r"^RYNIT_COMPARE_PERF_ERROR (.+)$")


def extract_syscall_trace(serial: bytes) -> tuple[bytes, bytes]:
    """Decode the size-framed gzip trace and return its remaining serial data."""
    loss_marker = b"RYNIT_TRACE_LOSS=0\n"
    if serial.count(loss_marker) != 1:
        raise ValueError("missing or duplicate loss-checked syscall trace marker")
    size_marker = b"RYNIT_TRACE_GZIP_BYTES="
    if serial.count(size_marker) != 1:
        raise ValueError("missing or duplicate syscall trace byte count")
    size_start = serial.find(size_marker) + len(size_marker)
    line_end = serial.find(b"\n", size_start)
    if line_end < 0:
        raise ValueError("syscall trace byte count is incomplete")
    try:
        compressed_size = int(serial[size_start:line_end])
    except ValueError as error:
        raise ValueError("syscall trace byte count is invalid") from error
    if not 0 < compressed_size <= 256 * 1024 * 1024:
        raise ValueError("syscall trace compressed size is outside the limit")
    payload_start = line_end + 1
    payload_end = payload_start + compressed_size
    complete_marker = b"\nRYNIT_TRACE_GZIP_COMPLETE\n"
    if not serial.startswith(complete_marker, payload_end):
        raise ValueError("compressed syscall trace is truncated or incomplete")
    try:
        expanded = bytearray()
        with gzip.GzipFile(fileobj=io.BytesIO(serial[payload_start:payload_end])) as stream:
            while chunk := stream.read(1024 * 1024):
                if len(expanded) + len(chunk) > 512 * 1024 * 1024:
                    raise ValueError("expanded syscall trace exceeds the size limit")
                expanded.extend(chunk)
    except (OSError, EOFError) as error:
        raise ValueError(f"could not decompress syscall trace: {error}") from error
    remainder_start = payload_end + len(complete_marker)
    return bytes(expanded), serial[remainder_start:]


def qemu_disk_cache_mode():
    return os.environ.get("RYNIT_LAB_DISK_CACHE", "none")


def comparison_distribution(manager):
    return "Arch Linux" if manager in ARCH_MANAGERS else "Artix Linux"


def comparison_root_label(manager):
    return "RYNIT_ARCH" if manager in ARCH_MANAGERS else "RYNIT_ARTIX"


def comparison_execution_metadata():
    accelerator = os.environ.get("RYNIT_LAB_ACCEL", "kvm")
    return {
        "qemu_accelerator": accelerator,
        "competitive_timing_valid": accelerator == "kvm",
    }


def build_comparison_metadata(target_cpu, candidate_allocator=None):
    if target_cpu is not None:
        if candidate_allocator is not None:
            raise ValueError("a build comparison can select only one candidate variant")
        return {
            "reference": "portable x86_64 Artix package",
            "candidate_target_cpu": target_cpu,
            "candidate_build": "same source and Artix toolchain, built inside guest",
        }
    if candidate_allocator is not None:
        return {
            "reference": "portable x86_64 Artix package using Rust System allocator",
            "candidate_allocator": candidate_allocator,
            "candidate_build": "same source and Artix toolchain, allocator candidate built inside guest",
        }
    return None


def parse_candidate_build_record(data: bytes | str, expected_target_cpu: str) -> dict:
    if isinstance(data, bytes):
        data = lab.ANSI.sub(b"", data).decode(errors="replace")
    pattern = re.compile(
        r"^RYNIT_COMPARE_CANDIDATE_READY target_cpu=(\S+) rustc=(\S+) "
        r"portable_sha256=([0-9a-f]{64}) candidate_sha256=([0-9a-f]{64})\r?$",
        re.MULTILINE,
    )
    records = pattern.findall(data)
    if len(records) != 1:
        raise ValueError("candidate build record must contain exactly one validated Zen 2 build marker")
    target_cpu, rustc_version, portable_sha256, candidate_sha256 = records[0]
    if target_cpu != expected_target_cpu or portable_sha256 == candidate_sha256:
        raise ValueError("candidate build record does not match the requested target CPU and distinct binaries")
    return {
        "candidate_target_cpu": target_cpu,
        "rustc_version": rustc_version.replace("_", " "),
        "portable_sha256": portable_sha256,
        "candidate_sha256": candidate_sha256,
    }


def parse_candidate_allocator_build_record(data: bytes | str, expected_allocator: str) -> dict:
    if isinstance(data, bytes):
        data = lab.ANSI.sub(b"", data).decode(errors="replace")
    ready_pattern = re.compile(
        r"^RYNIT_COMPARE_ALLOCATOR_CANDIDATE_READY allocator=(\S+) rustc=(\S+) cc=(\S+) "
        r"default_sha256=([0-9a-f]{64}) candidate_sha256=([0-9a-f]{64})\r?$",
        re.MULTILINE,
    )
    staged_pattern = re.compile(
        r"^RYNIT_COMPARE_ALLOCATOR_CANDIDATE_STAGED allocator=(\S+) "
        r"default_sha256=([0-9a-f]{64}) candidate_sha256=([0-9a-f]{64})\r?$",
        re.MULTILINE,
    )
    ready = ready_pattern.findall(data)
    staged = staged_pattern.findall(data)
    if len(ready) != 1 or len(staged) != 1:
        raise ValueError("candidate build record must contain exactly one build and staging marker")
    allocator, rustc_version, c_compiler_version, default_sha256, candidate_sha256 = ready[0]
    staged_allocator, staged_default_sha256, staged_candidate_sha256 = staged[0]
    if (
        allocator != expected_allocator
        or staged_allocator != allocator
        or default_sha256 == candidate_sha256
        or (allocator, default_sha256, candidate_sha256)
        != (staged_allocator, staged_default_sha256, staged_candidate_sha256)
    ):
        raise ValueError("candidate build and staged allocator hashes do not match")
    return {
        "candidate_allocator": allocator,
        "rustc_version": rustc_version.replace("_", " "),
        "c_compiler_version": c_compiler_version,
        "default_sha256": default_sha256,
        "candidate_sha256": candidate_sha256,
    }


def read_ready(serial, expected):
    text = lab.ANSI.sub(b"", serial).decode(errors="replace")
    records = [record for line in text.splitlines() if (record := READY.fullmatch(line.strip()))]
    if len(records) != 1:
        raise ValueError("expected exactly one workload readiness record")
    manager, *values, reads, build, aggregate_rss, aggregate_pss, count, launch = records[0].groups()
    entry, ready, rss, pss, *workers = map(int, values)
    if manager != expected or entry <= 0 or ready < entry or not 0 < pss <= rss:
        raise ValueError("invalid boot interval, PID 1 identity or memory")
    if len(set(workers)) != 3 or min(workers) < 2:
        raise ValueError("invalid workload worker PIDs")
    result = {"manager_to_ready_ms": (ready - entry) / 1_000_000,
              "pid1_rss_kib": rss, "pid1_pss_kib": pss, "workers": workers}
    if reads is not None:
        result["pid1_read_calls"] = int(reads)
    if build is not None:
        result["pid1_build"] = build
    if launch is not None:
        result["launch_mode"] = launch
    if count is not None:
        aggregate_rss, aggregate_pss, count = map(int, (aggregate_rss, aggregate_pss, count))
        if count < 1 or aggregate_rss < rss or not pss <= aggregate_pss <= aggregate_rss:
            raise ValueError("invalid aggregate supervisor memory")
        result.update(zip(SUPERVISORS, (aggregate_rss, aggregate_pss, count)))
    return result


def read_perf_counters(serial):
    text = lab.ANSI.sub(b"", serial).decode(errors="replace")
    errors = [record.group(1) for line in text.splitlines()
              if (record := PERF_ERROR.fullmatch(line.strip()))]
    if errors:
        if len(errors) != 1:
            raise ValueError("guest reported multiple PMU counter errors")
        raise ValueError(f"guest PMU counter collection failed: {errors[0]}")
    records = [record for line in text.splitlines() if (record := PERF_RECORD.fullmatch(line.strip()))]
    if len(records) != 1:
        raise ValueError("expected exactly one complete guest PMU counter record")
    return {"perf_counters": dict(zip(PERF_COUNTERS, map(int, records[0].groups())))}


def read_unit_timings(serial):
    text = lab.ANSI.sub(b"", serial).decode(errors="replace")
    lines = [line.strip() for line in text.splitlines()]
    boot_rows = [
        match.groups() for line in lines
        if (match := re.fullmatch(
            r"RYNIT_COMPARE_BOOT_TIMING init_ms=(\S+) target_ready_ms=(\S+) target=(\S+) pid=(\S+)",
            line,
        ))
    ]
    unit_rows = [
        match.groups() for line in lines
        if (match := re.fullmatch(
            r"RYNIT_COMPARE_UNIT_TIMING unit=(\S+) start_ms=(\S+) ready_ms=(\S+) state=(\S+) observed_runtime_us=(\S+)",
            line,
        ))
    ]
    if len(boot_rows) != 1 or not unit_rows:
        raise ValueError("missing Rynit per-unit timing diagnostics")
    return {
        "boot": boot_rows[0],
        "units": [
            {
                "unit": unit,
                "start_ms": start,
                "ready_ms": ready,
                "state": state,
                "observed_runtime_us": None if runtime == "-" else int(runtime),
            }
            for unit, start, ready, state, runtime in unit_rows
        ],
    }


def require_read_only_shutdown(manager, console):
    if manager in ("s6", "openrc", "runit", "systemd", "sysvinit", "shepherd", "busybox", "finit"):
        marker = f"RYNIT_COMPARE_{manager.upper()}_ROOT_READ_ONLY".encode()
        if marker not in console.split():
            raise ValueError(f"{manager} shutdown did not verify a read-only root")


def check_native_startup(manager, console):
    if manager != "finit":
        return
    clean = lab.ANSI.sub(b"", console)
    error = re.search(rb"(?:^|[\r\n])tmpfiles: ([^\r\n]+)", clean)
    if error:
        unsupported = re.match(rb"Unsupported tmpfiles command '([A-Za-z])'", error.group(1))
        if unsupported:
            directive = unsupported.group(1).decode("ascii")
            raise ValueError(f"Finit tmpfiles does not support directive {directive}")
        raise ValueError("Finit tmpfiles reported a startup error")


def capture(options, label, log, signal_path=None):
    manager = "rynit" if options.builds or options.graph_cache or options.launch else label
    command = lab.qemu(options.image, options.memory, options.cpus, snapshot=True)
    extra = f"rynit.compare={manager} rynit.target=compare.target"
    diagnostics = log.with_suffix(".trace.raw" if options.trace else ".diagnostics")
    if options.trace:
        extra += " rynit.compare_trace=1"
    if options.unit_timings:
        extra += " rynit.compare_timing=1"
    if signal_path:
        command += ["-chardev", f"socket,id=poweroff,path={signal_path},server=on,wait=off",
                    "-serial", "chardev:poweroff"]
        extra = f"rynit.compare={manager} rynit.target=compare-shutdown.target rynit.compare_shutdown=1"
        if options.unit_timings:
            extra += " rynit.compare_timing=1"
    else:
        # Keep machine-readable readiness off ttyS0, where the active getty
        # and PID 1 diagnostics can interleave with the benchmark record.
        command += ["-serial", f"file:{diagnostics}"]
    if signal_path:
        # ttyS1 carries the poweroff request; reserve ttyS2 for diagnostics.
        command += ["-serial", f"file:{diagnostics}"]
    if options.trace_paths:
        # The regular comparison has diagnostics on ttyS1; shutdown adds a
        # separate diagnostics port at ttyS2. Keep file traces isolated.
        command += ["-serial", f"file:{log.with_suffix('.paths')}"]
        extra += " rynit.compare_path_trace=1"
    if options.perf_counters:
        extra += " rynit.compare_perf=1"
    if options.builds:
        extra += f" rynit.compare_build={label}"
    if options.graph_cache:
        extra += f" rynit.graph={label}"
    if options.launch:
        extra += f" rynit.launch={label}"
    if options.against in ARCH_MANAGERS:
        # The serial recorder consumes bytes and does not answer ANSI queries.
        extra += f" {HEADLESS_CONSOLE}"
    args = lab.guest_kernel(command, "init=/usr/lib/rynit/guest-compare-init.sh",
                            extra, image=options.image,
                            root_label=comparison_root_label(options.against))

    def request_poweroff():
        try:
            text = lab.ANSI.sub(b"", diagnostics.read_bytes()).decode(errors="replace")
        except OSError:
            return False
        if not any(READY.fullmatch(line.strip()) for line in text.splitlines()):
            return False
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as connection:
            connection.settimeout(2)
            connection.connect(str(signal_path))
            connection.sendall(b"P")
        return True

    try:
        if signal_path:
            report = lab.supervise(args, log, options.timeout, after_login=request_poweroff)
        else:
            def ready_and_login(times):
                if "console_login_ms" not in times:
                    return False
                try:
                    text = lab.ANSI.sub(b"", diagnostics.read_bytes()).decode(errors="replace")
                except OSError:
                    return False
                return any(READY.fullmatch(line.strip()) for line in text.splitlines())

            report = lab.supervise(args, log, options.timeout,
                                   stop_at=ready_and_login)
    except RuntimeError:
        return json.loads(log.with_suffix(".json").read_text())
    try:
        console = log.read_bytes()
        check_native_startup(manager, console)
        diagnostic_output = diagnostics.read_bytes()
        if options.trace:
            trace_output, diagnostic_output = extract_syscall_trace(diagnostic_output)
            trace_path = log.with_suffix(".trace")
            serial_path = log.with_suffix(".serial")
            trace_path.write_bytes(b"RYNIT_TRACE_LOSS=0\n" + trace_output + b"\nRYNIT_TRACE_COMPLETE\n")
            serial_path.write_bytes(diagnostic_output)
            report["syscall_trace_file"] = str(trace_path)
            report["trace_serial_file"] = str(serial_path)
        report.update(read_ready(diagnostic_output, manager))
        if options.perf_counters:
            report.update(read_perf_counters(diagnostic_output))
        report["login_ready_ms"] = report["console_login_ms"]
        if options.unit_timings and manager == "rynit":
            report["unit_timings"] = read_unit_timings(diagnostic_output)
        if options.builds:
            expected = "candidate" if label == "candidate" else "installed"
            if report.get("pid1_build") != expected or "pid1_read_calls" not in report:
                raise ValueError("missing read syscall counter or unexpected PID 1 build")
        if options.graph_cache:
            used_cache = b"RYNIT_GRAPH_SOURCE compiled" in console
            if used_cache != (label == "compiled") or b"compiled graph ignored" in console:
                raise ValueError("unexpected unit graph source")
            report["graph_source"] = label
        if options.launch:
            if report.get("launch_mode") != label:
                raise ValueError("unexpected manager launch mode")
        if options.trace_paths:
            data = log.with_suffix(".paths").read_text(errors="replace")
            if not re.search(r"RYNIT_COMPARE_PATH_TRACE_ATTACHED\s+pid=\s*[1-9]\d*", data):
                raise ValueError("PID 1 path tracer did not attach")
            if "RYNIT_COMPARE_PATH_TRACE_ERROR" in data:
                raise ValueError("PID 1 path tracer reported an error")
            report["path_trace_file"] = str(log.with_suffix(".paths"))
        if signal_path:
            duration = report["kernel_poweroff_ms"] - report["poweroff_request_ms"]
            if duration < 0:
                raise ValueError("invalid poweroff marker ordering")
            if manager == "rynit" and (report.get("shutdown_forced") is not False or report.get("shutdown_root_read_only") is not True):
                raise ValueError("Rynit did not complete an orderly filesystem shutdown")
            require_read_only_shutdown(manager, console)
            report["poweroff_ms"] = duration
    except (ValueError, KeyError, OSError) as error:
        report["error"] = str(error)
    log.with_suffix(".json").write_text(json.dumps(report, indent=2) + "\n")
    return report


def attempt(options, label, log):
    if not options.shutdown:
        return capture(options, label, log)
    with tempfile.TemporaryDirectory(prefix="cmp-", dir=lab.STATE) as directory:
        return capture(options, label, log, Path(directory) / "poweroff.sock")


def summarize(pairs, *, shutdown=False, managers=MANAGERS):
    matched = [pair for pair in pairs if all(not pair[manager]["error"] for manager in managers)]
    metrics = (*METRICS, "poweroff_ms") if shutdown else METRICS
    if matched and all("pid1_read_calls" in pair[manager] for pair in matched for manager in managers):
        metrics = (*metrics, "pid1_read_calls")
    if matched and all("supervisor_count" in pair[manager] for pair in matched for manager in managers):
        metrics = (*metrics, *SUPERVISORS)
    first, second = managers
    summary = {
        "attempted_pairs": len(pairs), "completed_pairs": len(matched),
        "failed_attempts": {manager: sum(bool(pair[manager]["error"]) for pair in pairs) for manager in managers},
        **{manager: {metric: describe([pair[manager][metric] for pair in matched]) for metric in metrics}
           for manager in managers},
        f"paired_{first}_minus_{second}": {
            metric: describe_paired([pair[first][metric] - pair[second][metric] for pair in matched])
            for metric in metrics
        },
    }
    if matched and all("perf_counters" in pair[manager] for pair in matched for manager in managers):
        summary["perf_counters"] = {
            manager: {
                event: describe([pair[manager]["perf_counters"][event] for pair in matched])
                for event in PERF_COUNTERS
            }
            for manager in managers
        }
        summary["paired_perf_counters"] = {
            event: describe_paired([
                pair[managers[0]]["perf_counters"][event] - pair[managers[1]]["perf_counters"][event]
                for pair in matched
            ])
            for event in PERF_COUNTERS
        }
    return summary


def describe_paired(differences):
    result = describe(differences)
    if result is None:
        return None
    result["first_lower"] = sum(value < 0 for value in differences)
    result["equal"] = sum(value == 0 for value in differences)
    result["first_higher"] = sum(value > 0 for value in differences)
    # A two-sided interval from the binomial distribution of the median's
    # rank. Its nominal coverage assumes independent pairs.
    ordered = sorted(differences)
    size = len(ordered)
    tail = 0
    interval = None
    outcomes = 2 ** size
    for index in range(size // 2):
        tail += comb(size, index)
        # Each tail gets 2.5% of the probability mass.
        if 40 * tail > outcomes:
            break
        interval = [ordered[index], ordered[-index - 1]]
    result["median_rank_interval_95"] = interval
    return result


def disk_chain(image, hash_cache):
    chain = json.loads(subprocess.check_output(
        ["qemu-img", "info", "--backing-chain", "--output=json", str(image)], text=True, env=lab.env(),
    ))
    return [{"name": Path(item["filename"]).name, "sha256": hash_cache.sha256(Path(item["filename"]))}
            for item in chain]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--image", type=Path)
    source.add_argument("--summarize-run", type=Path, help="recompute statistics for an existing run")
    comparison = parser.add_mutually_exclusive_group()
    comparison.add_argument("--builds", action="store_true", help="compare the staged candidate executable with the installed Rynit build")
    comparison.add_argument("--graph-cache", action="store_true", help="compare compiled and text graphs in the installed Rynit build")
    comparison.add_argument("--launch", action="store_true", help="compare synchronous and asynchronous launch in the installed Rynit build")
    comparison.add_argument("--against", choices=COMPARISON_MANAGERS, default="dinit", help="init to pair with Rynit")
    parser.add_argument("--pairs", type=int, default=30)
    parser.add_argument("--cpus", type=int, default=4)
    parser.add_argument("--memory", type=int, default=4096)
    parser.add_argument("--timeout", type=int, default=45)
    parser.add_argument("--shutdown", action="store_true", help="request native poweroff after workload readiness and serial login")
    parser.add_argument("--trace", action="store_true", help="record intrusive PID 1 syscall traces (not timing comparisons)")
    parser.add_argument("--trace-paths", action="store_true",
                        help="record intrusive PID 1 file-path syscalls; requires strace staged in the guest")
    parser.add_argument("--unit-timings", action="store_true",
                        help="capture Rynit per-unit timeline after the readiness timestamp")
    parser.add_argument("--perf-counters", action="store_true",
                        help="collect guest-wide PMU counters through workload readiness; requires perf in the guest")
    parser.add_argument("--candidate-target-cpu", choices=("znver2",),
                        help="record the staged candidate's target CPU in build comparisons")
    parser.add_argument("--candidate-allocator", choices=("mimalloc-secure",),
                        help="record the staged candidate's secure MiMalloc allocator")
    parser.add_argument("--candidate-build-record", type=Path,
                        help="copy and record the in-guest candidate build serial evidence")
    options = parser.parse_args()
    if options.summarize_run:
        directory = options.summarize_run
        metadata = json.loads((directory / "configuration.json").read_text())
        pairs = json.loads((directory / "samples.json").read_text())
        summary = summarize(pairs, shutdown=metadata["native_shutdown"], managers=metadata["guests"])
        print(json.dumps(summary, indent=2))
        return 0
    if options.trace and options.trace_paths:
        parser.error("--trace and --trace-paths are separate intrusive diagnostic modes")
    if options.perf_counters and (options.trace or options.trace_paths):
        parser.error("--perf-counters cannot be combined with intrusive syscall tracing")
    if options.trace and options.shutdown:
        parser.error("--trace and --shutdown cannot share the benchmark diagnostic path")
    if options.candidate_target_cpu and not options.builds:
        parser.error("--candidate-target-cpu requires --builds")
    if options.candidate_allocator and not options.builds:
        parser.error("--candidate-allocator requires --builds")
    if options.candidate_target_cpu and options.candidate_allocator:
        parser.error("select one candidate variant per build comparison")
    if options.candidate_build_record and not options.builds:
        parser.error("--candidate-build-record requires --builds")
    if options.candidate_build_record and not (options.candidate_target_cpu or options.candidate_allocator):
        parser.error("--candidate-build-record requires a candidate target CPU or allocator")
    if min(options.pairs, options.cpus, options.timeout) < 1 or options.memory < 1024:
        parser.error("positive pairs, CPUs and timeout, and at least 1024 MiB guest memory are required")
    if lab.os.geteuid() == 0:
        parser.error("run comparisons as an unprivileged user")

    options.image = options.image.resolve()
    run_root = lab.benchmark_runs_root()
    directory = run_root / f"compare-{time.strftime('%Y%m%dT%H%M%SZ', time.gmtime())}-{time.time_ns() % 10**9:09d}"
    directory.mkdir(parents=True)
    hash_cache = Sha256Cache(Sha256Cache.default_path())
    kernel, initramfs = lab.ensure_boot_files(options.image)
    kernel_hash, initramfs_hash = sha256(kernel), sha256(initramfs)
    chain = disk_chain(options.image, hash_cache)
    hash_cache.save()
    managers = ("candidate", "reference") if options.builds else ("rynit", options.against)
    if options.graph_cache:
        managers = ("compiled", "text")
    if options.launch:
        managers = ("sync", "async")
    metadata = {
        "guest_distribution": comparison_distribution(options.against), "workload": "matched console, mounts, loopback and three Unix socket workers",
        "guests": managers, "order": "alternate first variant by pair", "pairs": options.pairs,
        "native_shutdown": options.shutdown,
        **comparison_execution_metadata(),
        "intrusive_syscall_tracing": options.trace,
        "intrusive_path_tracing": options.trace_paths,
        "unit_timing_diagnostics": options.unit_timings,
        "hardware_counters": ({
            "scope": "guest-wide counters start in the shared init bootstrap immediately before manager exec and stop just after the workload readiness timestamp; perf and reporting overhead are included",
            "events": list(PERF_COUNTERS),
            "overhead": "perf runs inside the guest; do not compare readiness timings to uninstrumented runs",
        } if options.perf_counters else None),
        "boot": "direct with shared PID 1 pre-exec setup", "guest_vcpus": options.cpus, "guest_memory_mib": options.memory,
        "host_kernel": platform.release(), "host_cache": "uncontrolled; no host cache eviction",
        "host_processor": next((line.split(":", 1)[1].strip() for line in Path("/proc/cpuinfo").read_text().splitlines()
                                if line.startswith("model name")), None),
        "qemu": subprocess.check_output(["qemu-system-x86_64", "--version"], text=True, env=lab.env()).splitlines()[0],
        "qemu_disk_cache": qemu_disk_cache_mode(),
        "disk_chain": chain,
        "disk_chain_hashing": hash_cache.report(),
        "kernel_sha256": kernel_hash, "initramfs_sha256": initramfs_hash,
    }
    if (build_comparison := build_comparison_metadata(
        options.candidate_target_cpu, options.candidate_allocator
    )) is not None:
        metadata["build_comparison"] = build_comparison
    if options.candidate_build_record:
        build_record = lab.require_vm_storage_path(options.candidate_build_record, "candidate build record")
        try:
            if options.candidate_target_cpu:
                candidate_build = parse_candidate_build_record(
                    build_record.read_bytes(), options.candidate_target_cpu
                )
            else:
                candidate_build = parse_candidate_allocator_build_record(
                    build_record.read_bytes(), options.candidate_allocator
                )
        except (OSError, ValueError) as error:
            parser.error(str(error))
        metadata["build_comparison"].update(candidate_build)
        metadata["build_comparison"]["build_record"] = "candidate-build.serial"
        shutil.copy2(build_record, directory / "candidate-build.serial")
    if options.against in ARCH_MANAGERS:
        metadata["headless_console"] = HEADLESS_CONSOLE
    (directory / "configuration.json").write_text(json.dumps(metadata, indent=2) + "\n")
    pairs = []
    for index in range(1, options.pairs + 1):
        order = managers if index % 2 else managers[::-1]
        pair = {"pair": index, "order": order}
        for manager in order:
            result = attempt(options, manager, directory / f"{index:03d}-{manager}.serial")
            pair[manager] = result
            detail = result["error"] or f"{result['manager_to_ready_ms']:.3f} ms manager to workload"
            print(f"{index}/{options.pairs} {manager} {detail}", flush=True)
        pairs.append(pair)
        (directory / "samples.json").write_text(json.dumps(pairs, indent=2) + "\n")
    summary = summarize(pairs, shutdown=options.shutdown, managers=managers)
    (directory / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(directory)
    return 0 if summary["completed_pairs"] == options.pairs else 1


if __name__ == "__main__":
    raise SystemExit(main())
