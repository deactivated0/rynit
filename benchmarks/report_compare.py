#!/usr/bin/env python3
"""Validate, summarize, plot, and checksum a completed PID 1 comparison run."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
RUNS_ROOT = ROOT / "benchmarks" / "runs"
sys.path.insert(0, str(Path(__file__).resolve().parent))

from compare import summarize  # noqa: E402

SUPPORTED = {"dinit", "s6", "openrc", "runit", "systemd"}
NAMES = {"dinit": "Dinit", "s6": "s6", "openrc": "OpenRC", "runit": "runit", "systemd": "systemd"}


def require_games2(path: Path) -> Path:
    path = path.resolve(strict=True)
    mount = Path("/mnt/Games2")
    if not mount.is_dir() or path.stat().st_dev != mount.stat().st_dev:
        raise ValueError(f"benchmark report data must remain on /mnt/Games2: {path}")
    return path


def format_stat(stats: dict, *, signed: bool = False, precision: int = 3) -> str:
    if stats is None:
        return "n/a"

    def number(value: float, include_sign: bool = False) -> str:
        return f"{value:{'+' if include_sign else ''}.{precision}f}"

    fields = [
        f"median {number(stats['median'], signed)}",
        f"mean {number(stats['mean'], signed)}",
        f"min–max {number(stats['minimum'], signed)}–{number(stats['maximum'], signed)}",
    ]
    if stats.get("standard_deviation") is not None:
        fields.append(f"SD {number(stats['standard_deviation'])}")
    if "p95" in stats:
        fields.append(f"P95 {number(stats['p95'], signed)}")
    if "p99" in stats:
        fields.append(f"P99 {number(stats['p99'], signed)}")
    return "; ".join(fields)


def interval_text(stats: dict, *, precision: int = 3) -> str:
    if not stats or stats.get("median_rank_interval_95") is None:
        return "95% median-rank interval unavailable"
    lower, upper = stats["median_rank_interval_95"]
    return f"paired median {stats['median']:+.{precision}f} [{lower:+.{precision}f}, {upper:+.{precision}f}]"


def direction(stats: dict, *, metric: str, rival: str, first: str = "Rynit") -> str:
    if not stats:
        return f"{metric}: no completed paired measurements"
    interval = stats.get("median_rank_interval_95")
    if interval is None or interval[0] <= 0 <= interval[1]:
        verdict = "no established winner"
    elif interval[1] < 0:
        verdict = f"{first} faster in {stats['first_lower']}/{stats['n']} pairs"
    else:
        verdict = f"{rival} faster in {stats['first_higher']}/{stats['n']} pairs"
    return f"{metric}: {verdict}; {interval_text(stats)} ms"


def render_report(config: dict, summary: dict, version: str | None = None) -> str:
    managers = config["guests"]
    build_comparison = config.get("build_comparison")
    is_build_comparison = managers == ["candidate", "reference"]
    if is_build_comparison:
        if build_comparison and build_comparison.get("candidate_target_cpu") == "znver2":
            first_direction = "Zen 2 candidate"
            second_direction = "portable reference"
            first_label = "Zen 2 candidate (`znver2`)"
            second_label = "Portable x86_64 reference"
        elif build_comparison and build_comparison.get("candidate_allocator") == "mimalloc-secure":
            first_direction = "MiMalloc secure candidate"
            second_direction = "Rust System allocator reference"
            first_label = "MiMalloc secure allocator"
            second_label = "Rust System allocator"
        else:
            first_direction = "Candidate"
            second_direction = "Reference"
            first_label = "Candidate build"
            second_label = "Reference build"
        report_title = (
            f"# Rynit `{version}` build comparison: {first_label} versus {second_label}"
            if version else f"# Rynit build comparison: {first_label} versus {second_label}"
        )
    else:
        rival = managers[1]
        display_rival = NAMES[rival]
        rynit_label = f"Rynit `{version}`" if version else "Rynit"
        first_direction = "Rynit"
        second_direction = display_rival
        first_label = "Rynit"
        second_label = display_rival
        report_title = f"# Current-source {rynit_label} versus {display_rival}, matched {config.get('guest_distribution', 'Linux')} workload"
    completed = summary["completed_pairs"]
    attempted = summary["attempted_pairs"]
    failures = summary["failed_attempts"]
    shutdown = bool(config.get("native_shutdown"))

    def ms(manager: str, field: str) -> str:
        return format_stat(summary[manager].get(field), precision=3 if field.endswith("_ms") else 1)

    def paired(field: str) -> str:
        return format_stat(
            summary[f"paired_{managers[0]}_minus_{managers[1]}"].get(field),
            signed=True,
            precision=3 if field.endswith("_ms") else 1,
        )

    rows = [
        ("Manager entry to workload ready (ms)", "manager_to_ready_ms"),
        ("QEMU launch to login prompt (ms)", "login_ready_ms"),
    ]
    if shutdown:
        rows.append(("Native poweroff after request (ms)", "poweroff_ms"))
    rows.extend([
        ("PID 1 RSS (KiB)", "pid1_rss_kib"),
        ("PID 1 PSS (KiB)", "pid1_pss_kib"),
    ])
    if "supervisor_pss_kib" in summary[managers[0]]:
        rows.append(("Aggregate supervisor PSS (KiB)", "supervisor_pss_kib"))

    if is_build_comparison:
        intro = (
            f"{attempted} alternating pairs compared the {first_label} with the {second_label} on the recorded Artix image chain and matched console workload. {completed} pairs completed; failed attempts: candidate {failures[managers[0]]}, reference {failures[managers[1]]}."
        )
    else:
        intro = (
            f"{attempted} alternating pairs compared {rynit_label} with {display_rival} on the recorded image chain and matched console workload. {completed} pairs completed; failed attempts: Rynit {failures[managers[0]]}, {display_rival} {failures[rival]}."
        )
    lines = [report_title, "", intro]
    if config.get("native_shutdown"):
        lines[-1] += " Native poweroff was requested after workload readiness and login."
    if config.get("guest_vcpus") and config.get("guest_memory_mib"):
        lines += [
            "",
            f"The guest used {config['guest_vcpus']} host-passthrough vCPUs and {config['guest_memory_mib'] // 1024} GiB RAM on {config.get('qemu', 'the recorded QEMU version')} with KVM. The host was an {config.get('host_processor') or 'unidentified processor'} running kernel `{config.get('host_kernel', 'unknown')}`. QEMU disk cache mode was `{config.get('qemu_disk_cache', 'unknown')}`; host cache state was uncontrolled. Image-chain and kernel/initramfs hashes are in `configuration.json`.",
        ]
    lines += [
        "",
        "## Results",
        "",
        f"| Metric | {first_label}: median (mean; min–max; SD; P95/P99 when supported) | {second_label}: median (mean; min–max; SD; P95/P99 when supported) | Paired {first_label} minus {second_label}: median; 95% median-rank interval |",
        "| --- | ---: | ---: | ---: |",
    ]
    for label, field in rows:
        left = ms(managers[0], field)
        right = ms(managers[1], field)
        delta = paired(field)
        lines.append(f"| {label} | {left} | {right} | {delta} |")

    messages = [direction(summary[f"paired_{managers[0]}_minus_{managers[1]}"].get("manager_to_ready_ms"), metric="Workload readiness", rival=second_direction, first=first_direction)]
    messages.append(direction(summary[f"paired_{managers[0]}_minus_{managers[1]}"].get("login_ready_ms"), metric="Login readiness", rival=second_direction, first=first_direction))
    if shutdown:
        messages.append(direction(summary[f"paired_{managers[0]}_minus_{managers[1]}"].get("poweroff_ms"), metric="Poweroff", rival=second_direction, first=first_direction))
    lines += ["", ". ".join(messages) + "."]

    if shutdown:
        lines += [
            "",
            (
                "Both Rynit builds were checked for an unforced exit and a read-only root in every successful pair."
                if is_build_comparison else
                f"Rynit's shutdown was checked for an unforced exit and a read-only root in every successful pair. The {display_rival} read-only marker was checked in every successful pair where the comparator provides one."
            ),
        ]
    if config.get("hardware_counters"):
        lines += [
            "",
            "## Guest-wide PMU counters through workload readiness",
            "",
            "Counters start in the shared init bootstrap immediately before manager exec and stop just after the workload-ready timestamp. They include guest-wide `perf` and reporting overhead. Counter results are reported separately; instrumented readiness timings must not be compared with uninstrumented runs.",
            "",
            f"| Event | {first_label}: median (mean; min–max; SD) | {second_label}: median (mean; min–max; SD) | Paired {first_label} minus {second_label}: median; 95% median-rank interval |",
            "| --- | ---: | ---: | ---: |",
        ]
        for event in config["hardware_counters"]["events"]:
            left = format_stat(summary["perf_counters"][managers[0]][event], precision=0)
            right = format_stat(summary["perf_counters"][managers[1]][event], precision=0)
            delta = format_stat(summary["paired_perf_counters"][event], signed=True, precision=0)
            lines.append(f"| {event} | {left} | {right} | {delta} |")
    rynit = summary[managers[0]]
    other = summary[managers[1]]
    if "supervisor_pss_kib" in rynit and "supervisor_pss_kib" in other:
        left_count = rynit.get("supervisor_count", {}).get("median")
        right_count = other.get("supervisor_count", {}).get("median")
        if left_count is not None and right_count is not None:
            left_word = "process" if left_count == 1 else "processes"
            right_word = "process" if right_count == 1 else "processes"
            left_name = first_direction if is_build_comparison else "Rynit"
            right_name = second_direction if is_build_comparison else display_rival
            lines += ["", f"The aggregate-supervisor measurement counts {left_count:.0f} {left_name} supervisor {left_word} and {right_count:.0f} {right_name} supervisor {right_word}."]

    if not is_build_comparison and rival == "systemd":
        lines += ["", "This systemd comparison uses the recorded Arch root with the same Artix kernel/initramfs; the userspace distribution difference limits interpretation."]
    if is_build_comparison and build_comparison and build_comparison.get("candidate_target_cpu") == "znver2":
        lines += [
            "",
            f"The candidate was compiled inside the Artix guest from the same source and Rust toolchain as the portable package with `-C target-cpu={build_comparison['candidate_target_cpu']}`. The guest used QEMU host CPU passthrough on the recorded Ryzen 5 3600 host. This validates execution on that Zen 2 host through KVM; it is not a native physical boot test.",
        ]
        if build_comparison.get("rustc_version"):
            lines += [
                "",
                f"Guest compiler: `{build_comparison['rustc_version']}`. Portable binary SHA-256: `{build_comparison['portable_sha256']}`. Zen 2 candidate SHA-256: `{build_comparison['candidate_sha256']}`. The copied [`candidate-build.serial`](candidate-build.serial) records the in-guest build and staging hashes.",
            ]
    elif is_build_comparison and build_comparison and build_comparison.get("candidate_allocator") == "mimalloc-secure":
        lines += [
            "",
            "The candidate was compiled inside the Artix guest from the same source and Rust toolchain with the optional `allocator-mimalloc` feature. It uses MiMalloc secure mode for Rust allocations; the portable reference uses Rust's `System` allocator. C libraries in the process continue to use their own allocator interfaces. This is a KVM console workload, not a desktop or gaming result.",
            "",
            f"Guest Rust compiler: `{build_comparison['rustc_version']}`; C compiler: `{build_comparison['c_compiler_version']}`. Default binary SHA-256: `{build_comparison['default_sha256']}`. MiMalloc candidate SHA-256: `{build_comparison['candidate_sha256']}`. The copied [`candidate-build.serial`](candidate-build.serial) binds the compiled and staged hashes.",
        ]
    lines += [
        "",
        "This is workload-specific VM evidence, not an overall ranking or a desktop/gaming result. P99 values are included only when the sample count supports them. Raw pair data, serial logs, diagnostics, configuration, summary, checksums and paired plot are retained with this report.",
        "",
    ]
    return "\n".join(lines)


def write_manifest(directory: Path) -> int:
    files = sorted(path for path in directory.iterdir() if path.is_file() and path.name != "checksums.sha256")
    rows = [f"{hashlib.sha256(path.read_bytes()).hexdigest()}  {path.name}" for path in files]
    (directory / "checksums.sha256").write_text("\n".join(rows) + "\n")
    return len(rows)


def verify_shutdown(config: dict, directory: Path, pairs: list[dict]) -> None:
    if not config.get("native_shutdown"):
        return
    rival = config["guests"][1]
    build_pair = config["guests"] == ["candidate", "reference"]
    for pair in pairs:
        for manager in config["guests"]:
            result = pair[manager]
            if result.get("error"):
                continue
            if manager == "rynit" or build_pair:
                if result.get("shutdown_forced") is not False or result.get("shutdown_root_read_only") is not True:
                    raise ValueError(f"pair {pair['pair']}: {manager} shutdown did not pass unforced root-read-only validation")
            elif rival in {"s6", "openrc", "runit", "systemd"}:
                serial = directory / f"{pair['pair']:03d}-{manager}.serial"
                marker = f"RYNIT_COMPARE_{manager.upper()}_ROOT_READ_ONLY".encode()
                if marker not in serial.read_bytes().split():
                    raise ValueError(f"pair {pair['pair']}: missing {manager} root-read-only marker")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("run", type=Path, help="completed directory under benchmarks/runs")
    parser.add_argument("--ryn-version", help="Rynit package version used for the run")
    args = parser.parse_args()
    directory = require_games2(args.run)
    runs_root = RUNS_ROOT.resolve(strict=True)
    if not directory.is_relative_to(runs_root):
        parser.error(f"run directory must be under {runs_root}")

    config = json.loads((directory / "configuration.json").read_text())
    pairs = json.loads((directory / "samples.json").read_text())
    stored_summary = json.loads((directory / "summary.json").read_text())
    managers = tuple(config.get("guests", ()))
    build_pair = managers == ("candidate", "reference")
    if len(managers) != 2 or (not build_pair and (managers[0] != "rynit" or managers[1] not in SUPPORTED)):
        parser.error("reporting supports matched Rynit-versus-init and candidate-versus-reference build comparisons")
    build_comparison = config.get("build_comparison")
    valid_build_comparison = bool(
        build_comparison
        and (
            (build_comparison.get("candidate_target_cpu") == "znver2"
             and "candidate_allocator" not in build_comparison)
            or (build_comparison.get("candidate_allocator") == "mimalloc-secure"
                and "candidate_target_cpu" not in build_comparison)
        )
    )
    if build_comparison and (not build_pair or not valid_build_comparison):
        parser.error("invalid candidate build comparison metadata")
    if config.get("pairs") != len(pairs):
        parser.error("configured and retained pair counts differ")
    fresh_summary = summarize(pairs, shutdown=bool(config.get("native_shutdown")), managers=managers)
    if fresh_summary != stored_summary:
        parser.error("stored summary does not match the retained pair samples")
    verify_shutdown(config, directory, pairs)

    (directory / "README.md").write_text(render_report(config, fresh_summary, args.ryn_version))
    if fresh_summary["completed_pairs"]:
        mpl_config = ROOT / "vm" / "state" / "tmp" / "matplotlib"
        mpl_config.mkdir(parents=True, exist_ok=True)
        env = os.environ.copy()
        env.update({
            "MPLCONFIGDIR": str(mpl_config),
            "TMPDIR": str(ROOT / "vm" / "state" / "tmp"),
            "PYTHONDONTWRITEBYTECODE": "1",
        })
        subprocess.run([
            sys.executable,
            str(ROOT / "benchmarks" / "compare_plot.py"),
            str(directory / "samples.json"),
            str(directory / "paired.png"),
        ], check=True, cwd=ROOT, env=env)
    count = write_manifest(directory)
    print(f"{directory}: verified {fresh_summary['completed_pairs']}/{fresh_summary['attempted_pairs']} pairs; wrote {count} SHA-256 entries")
    return 0 if fresh_summary["completed_pairs"] == fresh_summary["attempted_pairs"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
