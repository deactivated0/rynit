#!/usr/bin/env python3
"""Run randomized KVM console boots across the ten init-system fixtures."""

from __future__ import annotations

import argparse
from collections import Counter
from math import comb
import json
import os
import platform
from pathlib import Path
import random
import secrets
import subprocess
import sys
import time

import boot
import console_functional as functional
import lab


METRICS = (
    "pid1_ready_guest_boottime_ms",
    "pid1_to_login_prompt_host_ms",
    "essential_service_ready_guest_boottime_ms",
    "qemu_launch_to_serial_tty_login_ms",
)
MAX_REPEATED_IDENTICAL_FAILURES = 2
FORBIDDEN_DESKTOP_AUDIO_PACKAGES = frozenset(
    {
        "gdm", "sddm", "lightdm", "lxdm", "xdm", "greetd",
        "labwc", "sway", "hyprland", "wayfire", "weston", "kwin", "mutter",
        "xorg-server", "xorg-xwayland",
        "pipewire", "pipewire-alsa", "pipewire-pulse", "wireplumber",
        "pulseaudio", "pulseaudio-alsa", "jack2", "alsa-utils",
    }
)


def median_confidence_interval_95(values: list[float]) -> dict | None:
    """Return a conservative exact order-statistic interval for a population median."""
    ordered = sorted(values)
    count = len(ordered)
    tail = 0
    selected = None
    total = 2**count
    for rank in range(count // 2 + 1):
        tail += comb(count, rank)
        coverage = 1 - 2 * tail / total
        if coverage >= 0.95:
            selected = (rank, coverage)
        else:
            break
    if selected is None:
        return None
    rank, coverage = selected
    return {
        "method": "exact binomial order-statistic interval for the population median",
        "lower_ms": ordered[rank],
        "upper_ms": ordered[count - rank - 1],
        "coverage": coverage,
    }


def metric_summary(values: list[float]) -> dict | None:
    result = boot.describe(values)
    if result is not None:
        result["confidence_interval_95"] = median_confidence_interval_95(values)
    return result


def repository_pins() -> dict:
    repository = Path(__file__).resolve().parents[1]
    relative_paths = (
        "benchmarks/console_matrix.py",
        "benchmarks/console_functional.py",
        "vm/compare_fixture.py",
        "crates/rynit/examples/compare-boot.rs",
    )
    commit = subprocess.check_output(
        ["git", "-C", str(repository), "rev-parse", "HEAD"], text=True
    ).strip()
    return {
        "git_commit": commit,
        "source_files": {
            name: {"path": name, "sha256": boot.sha256(repository / name)}
            for name in relative_paths
        },
    }


def boot_arguments(system: str) -> str:
    init, extra, root_label = functional.boot_parameters(system)
    arguments = (
        f"root=LABEL={root_label} rw console=ttyS0,115200n8 panic=1 {init}"
    )
    return f"{arguments} {extra}" if extra else arguments


def common_boot_arguments(arguments: str) -> str:
    manager_specific = ("init=", "rynit.compare=", "rynit.target=")
    return " ".join(
        token for token in arguments.split()
        if not token.startswith(manager_specific)
    )


def image_metadata(system: str, image: Path) -> dict:
    kernel, initramfs = lab.ensure_boot_files(image)
    chain = boot.image_chain(image)
    return {
        "path": str(image),
        "root_sha256": boot.sha256(image),
        "shared_base_sha256": chain[-1]["sha256"],
        "disk_chain": chain,
        "kernel": {"path": str(kernel), "sha256": boot.sha256(kernel)},
        "initramfs": {"path": str(initramfs), "sha256": boot.sha256(initramfs)},
        "guest_distribution": (
            "Arch Linux"
            if system in ("systemd", "busybox", "sysvinit", "shepherd", "finit")
            else "Artix Linux"
        ),
        "boot_arguments": boot_arguments(system),
        "common_boot_arguments": common_boot_arguments(boot_arguments(system)),
    }


def package_manifest_metadata(path: Path) -> dict:
    names = []
    for line in path.read_text().splitlines():
        fields = line.split()
        if fields and not line.lstrip().startswith("#"):
            names.append(fields[0])
    forbidden = sorted(set(names) & FORBIDDEN_DESKTOP_AUDIO_PACKAGES)
    if forbidden:
        raise ValueError("guest package manifest contains forbidden desktop/audio packages: " + ", ".join(forbidden))
    return {"path": str(path), "sha256": boot.sha256(path), "package_count": len(names)}


def comparable(left: dict, right: dict, *, cpus: int, memory: int, timeout: int) -> bool:
    fields = ("guest_distribution", "shared_base_sha256", "common_boot_arguments")
    if any(left["image"][field] != right["image"][field] for field in fields):
        return False
    for key in ("kernel", "initramfs"):
        if left["image"][key]["sha256"] != right["image"][key]["sha256"]:
            return False
    return (left["guest_vcpus"], left["guest_memory_mib"], left["timeout_seconds"]) == (
        cpus,
        memory,
        timeout,
    )


def render_summary(document: dict) -> str:
    lines = [
        "# Randomized Linux init console benchmark",
        "",
        f"Status: `{document['status']}`. Accelerator: KVM. Fixed timeout: {document['timeout_seconds']} s.",
        "",
        "Kernel-to-PID 1 and service-ready markers use guest CLOCK_BOOTTIME from kernel boot. PID 1-to-login and boot-to-login use host monotonic timestamps from the primary serial stream.",
        "The PID 1 marker means the manager dispatched the first benchmark service. It is not a manager-internal readiness API. The host PID 1-to-login interval begins when that marker reaches ttyS0 and ends when the login prompt is detected.",
        "",
        "| Init | Completed / requested | Failed | Kernel → PID 1 median [95% CI] ms | PID 1 → login median [95% CI] ms | Essential services median [95% CI] ms | Boot → login median [95% CI] ms |",
        "|---|---:|---:|---:|---:|---:|",
    ]
    for system, record in document["systems"].items():
        values = record["metrics"]

        def cell(metric: str) -> str:
            item = values[metric]
            if item is None:
                return "unavailable"
            interval = item["confidence_interval_95"]
            if interval is None:
                return f"{item['median']:.3f} [CI unavailable]"
            return f"{item['median']:.3f} [{interval['lower_ms']:.3f}, {interval['upper_ms']:.3f}]"

        lines.append(
            f"| {system} | {record['completed']} / {document['boots_per_system']} | "
            f"{record['failed']} | {cell(METRICS[0])} | {cell(METRICS[1])} | "
            f"{cell(METRICS[2])} | {cell(METRICS[3])} |"
        )
    lines.extend(
        [
            "",
            "## Full distributions",
            "",
            "P95 is reported from 20 samples; P99 requires 100. Confidence limits are exact binomial order-statistic intervals for each median.",
            "",
            "| Init | Milestone | n | Mean ms | Min ms | Max ms | Median ms | P95 ms | P99 ms | SD ms | Median 95% CI ms |",
            "|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---|",
        ]
    )
    for system, record in document["systems"].items():
        for metric, label in zip(
            METRICS,
            ("Kernel → PID 1", "PID 1 → login prompt", "Essential services ready", "Boot → login prompt"),
        ):
            values = record["metrics"][metric]
            if values is None:
                cells = ["0", "unavailable", "unavailable", "unavailable", "unavailable", "unavailable", "unavailable", "unavailable", "unavailable"]
            else:
                interval = values["confidence_interval_95"]
                ci = (
                    f"[{interval['lower_ms']:.3f}, {interval['upper_ms']:.3f}]"
                    if interval else "unavailable"
                )
                cells = [
                    str(values["n"]),
                    f"{values['mean']:.3f}",
                    f"{values['minimum']:.3f}",
                    f"{values['maximum']:.3f}",
                    f"{values['median']:.3f}",
                    f"{values['p95']:.3f}" if "p95" in values else "unavailable",
                    f"{values['p99']:.3f}" if "p99" in values else "unavailable",
                    f"{values['standard_deviation']:.3f}" if values["standard_deviation"] is not None else "unavailable",
                    ci,
                ]
            lines.append(f"| {system} | {label} | " + " | ".join(cells) + " |")
    lines.extend(
        [
            "",
            "Direct comparisons are eligible only within the same guest distribution, shared base, kernel, initramfs, VM resources, timeout, and workload. Other rows are distro-specific context.",
            "",
            "Failed attempts remain in `samples.json` with their exact reason and are excluded from successful timing statistics.",
            "",
        ]
    )
    return "\n".join(lines)


def parse_mapping(values: list[str], allowed: tuple[str, ...], label: str) -> dict[str, str]:
    result = {}
    for item in values:
        key, separator, value = item.partition("=")
        if not separator or key not in allowed or not value:
            raise ValueError(f"invalid --{label} value {item!r}; expected SYSTEM=VALUE")
        if key in result:
            raise ValueError(f"duplicate --{label} value for {key}")
        result[key] = value
    return result


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--image", action="append", default=[], metavar="SYSTEM=PATH")
    parser.add_argument("--package-manifest", action="append", default=[], metavar="SYSTEM=PATH")
    parser.add_argument("--init-version", action="append", default=[], metavar="SYSTEM=VERSION")
    parser.add_argument("--systems", nargs="+", choices=functional.SYSTEMS, default=list(functional.SYSTEMS))
    parser.add_argument("--boots", type=int, default=30, help="completed boots required per system")
    parser.add_argument("--cpus", type=int, default=functional.VCPUS)
    parser.add_argument("--memory", type=int, default=functional.MEMORY_MIB)
    parser.add_argument("--timeout", type=int, default=functional.TIMEOUT_SECONDS)
    parser.add_argument("--seed", type=int, help="recorded random-order seed; generated when omitted")
    args = parser.parse_args()
    if os.geteuid() == 0:
        parser.error("run the QEMU benchmark as an unprivileged user")
    if os.environ.get("RYNIT_LAB_ACCEL") != "kvm":
        parser.error("performance runs require RYNIT_LAB_ACCEL=kvm")
    if not os.access("/dev/kvm", os.R_OK | os.W_OK):
        parser.error("KVM performance is blocked: this account cannot read and write /dev/kvm; no timing boots started")
    if args.boots < 30 or min(args.cpus, args.timeout) < 1 or args.memory < 1024:
        parser.error("at least 30 boots, positive CPUs and timeout, and at least 1024 MiB guest memory are required")
    try:
        image_args = parse_mapping(args.image, tuple(functional.SYSTEMS), "image")
        package_args = parse_mapping(args.package_manifest, tuple(functional.SYSTEMS), "package-manifest")
        versions = parse_mapping(args.init_version, tuple(functional.SYSTEMS), "init-version")
    except ValueError as error:
        parser.error(str(error))
    missing = sorted(set(args.systems) - set(image_args))
    missing_packages = sorted(set(args.systems) - set(package_args))
    missing_versions = sorted(set(args.systems) - set(versions))
    if missing:
        parser.error("missing --image for: " + ", ".join(missing))
    if missing_packages:
        parser.error("missing pinned --package-manifest for: " + ", ".join(missing_packages))
    if missing_versions:
        parser.error("missing pinned --init-version for: " + ", ".join(missing_versions))

    images = {system: Path(image_args[system]).resolve() for system in args.systems}
    package_manifests = {system: Path(package_args[system]).resolve() for system in args.systems}
    for system, image in images.items():
        if not image.is_file() or not lab.is_state_child(image):
            parser.error(f"{system} image must exist inside the configured Games2 VM state: {image}")
    for system, manifest in package_manifests.items():
        if not manifest.is_file() or not lab.is_state_child(manifest):
            parser.error(f"{system} package manifest must exist inside the configured Games2 VM state: {manifest}")
    try:
        package_records = {system: package_manifest_metadata(path) for system, path in package_manifests.items()}
    except (OSError, ValueError) as error:
        parser.error(str(error))

    seed = args.seed if args.seed is not None else secrets.randbits(64)
    rng = random.Random(seed)
    stamp = time.strftime("%Y%m%dT%H%M%SZ", time.gmtime())
    run_id = f"console-matrix-{stamp}-{secrets.token_hex(4)}"
    run_dir = lab.benchmark_runs_root() / run_id
    run_dir.mkdir(mode=0o700)
    image_records = {system: image_metadata(system, image) for system, image in images.items()}
    qemu_version = subprocess.check_output(
        ["qemu-system-x86_64", "--version"], text=True, env=lab.env()
    ).splitlines()[0]
    host_cpu = next(
        (line.split(":", 1)[1].strip() for line in Path("/proc/cpuinfo").read_text().splitlines()
         if line.startswith("model name")),
        None,
    )
    configuration = {
        "status": "running",
        "requested_completed_boots_per_system": args.boots,
        "maximum_repeated_identical_failure_attempts": MAX_REPEATED_IDENTICAL_FAILURES,
        "maximum_attempts_per_system": args.boots + 30,
        "timeout_seconds": args.timeout,
        "timeout_policy": "fixed across all systems; failures are retained and never get a longer retry timeout",
        "random_seed": seed,
        "order_policy": "shuffle incomplete systems each round; retry distinct failures, stop a system after the same failure repeats twice or the attempt cap",
        "systems": list(args.systems),
        "init_versions": versions,
        "repository": repository_pins(),
        "package_manifests": package_records,
        "guest_vcpus": args.cpus,
        "guest_memory_mib": args.memory,
        "qemu_machine": "q35",
        "qemu_cpu_model": "host",
        "qemu_disk": "VirtIO QCOW2, cache=none, disposable snapshot",
        "qemu_network": "VirtIO user-mode networking",
        "display_and_audio": "none",
        "qemu_version": qemu_version,
        "host_kernel": platform.release(),
        "host_processor": host_cpu,
        "kvm_access": {"read_write": True, "device": "/dev/kvm"},
        "time_sources": {
            "pid1_ready": "guest CLOCK_BOOTTIME at first benchmark-service dispatch",
            "pid1_to_login_prompt": "host monotonic interval from primary-serial PID 1 marker to login prompt",
            "essential_service_ready": "guest CLOCK_BOOTTIME at the final shared workload marker",
            "serial_tty_login": "host monotonic time from before QEMU process launch",
        },
        "workload": functional.WORKLOAD,
        "workload_adapter_differences": functional.workload_adapters(args.systems),
        "images": image_records,
        "raw_log_policy": "one serial and diagnostic trace per attempted boot; every failure retained",
    }
    compatibility = {
        system: {
            "image": image_records[system],
            "guest_vcpus": args.cpus,
            "guest_memory_mib": args.memory,
            "timeout_seconds": args.timeout,
        }
        for system in args.systems
    }
    groups = []
    assigned = set()
    for system in args.systems:
        if system in assigned:
            continue
        members = [
            candidate
            for candidate in args.systems
            if candidate not in assigned
            and comparable(compatibility[system], compatibility[candidate],
                           cpus=args.cpus, memory=args.memory, timeout=args.timeout)
        ]
        assigned.update(members)
        groups.append(members)
    configuration["direct_comparison_eligible_groups"] = [group for group in groups if len(group) > 1]
    configuration["distro_specific_or_single_system_contexts"] = [group[0] for group in groups if len(group) == 1]
    (run_dir / "configuration.json").write_text(json.dumps(configuration, indent=2) + "\n")

    records = []
    attempts = {system: 0 for system in args.systems}
    completed = {system: 0 for system in args.systems}
    failed = {system: 0 for system in args.systems}
    failure_reasons = {system: Counter() for system in args.systems}
    maximum_attempts = args.boots + 30
    while any(
        completed[system] < args.boots
        and attempts[system] < maximum_attempts
        and max(failure_reasons[system].values(), default=0) < MAX_REPEATED_IDENTICAL_FAILURES
        for system in args.systems
    ):
        order = list(args.systems)
        rng.shuffle(order)
        for system in order:
            if (
                completed[system] >= args.boots
                or attempts[system] >= maximum_attempts
                or max(failure_reasons[system].values(), default=0) >= MAX_REPEATED_IDENTICAL_FAILURES
            ):
                continue
            attempts[system] += 1
            attempt_dir = run_dir / f"{attempts[system]:03d}-{system}"
            attempt_dir.mkdir(mode=0o700)
            try:
                result = functional.run_one(
                    system,
                    images[system],
                    attempt_dir,
                    retain_timings=True,
                    timeout=args.timeout,
                    memory=args.memory,
                    cpus=args.cpus,
                )
            except (OSError, RuntimeError, ValueError, KeyError) as error:
                result = {
                    "system": system,
                    "status": "fail",
                    "workload_ready_marker_verified": False,
                    "pid1_ready_marker_verified": False,
                    "serial_login_marker_verified": False,
                    "failure_reason": str(error),
                    "timings_retained": False,
                }
            valid = result.get("status") == "pass" and result.get("timings_retained") and all(
                isinstance(result.get("timings", {}).get(metric), (int, float)) for metric in METRICS
            )
            result.update({
                "attempt": attempts[system],
                "system": system,
                "valid_timing_sample": bool(valid),
                "trace_directory": attempt_dir.name,
            })
            if valid:
                completed[system] += 1
            else:
                failed[system] += 1
                reason = result.get("failure_reason") or "unspecified failed boot"
                failure_key = reason.split(". See ", 1)[0]
                failure_reasons[system][failure_key] += 1
            records.append(result)
            (run_dir / "samples.json").write_text(json.dumps(records, indent=2) + "\n")
            print(
                f"{system} attempt {attempts[system]}: "
                f"{'complete ' + str(completed[system]) + '/' + str(args.boots) if valid else result.get('failure_reason')}",
                flush=True,
            )

    systems = {}
    for system in args.systems:
        successful = [
            item["timings"]
            for item in records
            if item["system"] == system and item.get("valid_timing_sample")
        ]
        metrics = {}
        for metric in METRICS:
            metrics[metric] = metric_summary([item[metric] for item in successful])
        systems[system] = {
            "requested": args.boots,
            "attempted": attempts[system],
            "completed": completed[system],
            "failed": failed[system],
            "failure_reasons": dict(failure_reasons[system]),
            "blocker": None if completed[system] == args.boots else (
                "same failure repeated twice"
                if max(failure_reasons[system].values(), default=0) >= MAX_REPEATED_IDENTICAL_FAILURES
                else "attempt cap reached before requested valid boot count"
            ),
            "metrics": metrics,
        }
    status = "complete" if all(record["completed"] == args.boots for record in systems.values()) else "incomplete"
    document = {
        "status": status,
        "boots_per_system": args.boots,
        "timeout_seconds": args.timeout,
        "confidence_interval": "exact binomial order-statistic interval for each population median",
        "systems": systems,
        "direct_comparison_policy": "compare only systems with the same distribution, shared base, kernel, initramfs, VM resources, timeout, workload, and readiness definition",
        "raw_attempt_count": len(records),
    }
    (run_dir / "summary.json").write_text(json.dumps(document, indent=2) + "\n")
    (run_dir / "README.md").write_text(render_summary(document))
    configuration["status"] = status
    configuration["attempt_count"] = len(records)
    (run_dir / "configuration.json").write_text(json.dumps(configuration, indent=2) + "\n")
    print(f"benchmark artifacts: {run_dir}")
    return 0 if status == "complete" else 1


if __name__ == "__main__":
    sys.exit(main())
