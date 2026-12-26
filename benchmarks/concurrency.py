#!/usr/bin/env python3
"""Measure static versus PSI-aware startup concurrency in matched Artix KVM boots."""

import argparse
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import time
from types import SimpleNamespace

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "vm"))
import lab  # noqa: E402
from boot import describe, hash_cache_report, image_chain, sha256  # noqa: E402
from schedule import PRESSURE, boot, paired_delta


def save(path, value):
    path.write_text(json.dumps(value, indent=2) + "\n")


def serial_log_size(row, directory):
    name = row.get("serial_log")
    if not isinstance(name, str) or not name:
        return None
    path = Path(name)
    if not path.is_absolute():
        path = directory / path
    try:
        path = path.resolve()
        path.relative_to(directory.resolve())
        return path.stat().st_size if path.is_file() else 0
    except (OSError, ValueError, RuntimeError):
        return 0


def load_samples(directory):
    """Load checkpoints and recover a just-finished boot missing from them."""
    checkpoint = directory / "samples.json"
    samples = json.loads(checkpoint.read_text()) if checkpoint.exists() else []
    if not isinstance(samples, list) or any(not isinstance(row, dict) for row in samples):
        raise ValueError(f"invalid sample checkpoint: {checkpoint}")
    seen = {
        (row.get("pair"), row.get("concurrency"))
        for row in samples if isinstance(row, dict)
    }
    for path in sorted(directory.glob("[0-9][0-9][0-9]-*.json")):
        match = re.fullmatch(r"(\d{3})-(static|adaptive)", path.stem)
        if not match:
            continue
        pair, policy = int(match[1]), match[2]
        if (pair, policy) in seen:
            continue
        try:
            row = json.loads(path.read_text())
        except (OSError, json.JSONDecodeError):
            continue
        if isinstance(row, dict):
            row["pair"] = pair
            row.setdefault("concurrency", policy)
            samples.append(row)
            seen.add((pair, policy))
    for row in samples:
        size = serial_log_size(row, directory)
        if size is not None:
            row["serial_log_bytes"] = size
    return samples


def summarize(samples, seed):
    def valid_sample(row):
        size = row.get("serial_log_bytes")
        return (not row.get("error")
                and (size is None or isinstance(size, int) and size > 0))

    pairs = {}
    for row in samples:
        pair = row.get("pair")
        policy = row.get("concurrency")
        if isinstance(pair, int) and policy in ("static", "adaptive") and valid_sample(row):
            pairs.setdefault(pair, {}).setdefault(policy, row)
    complete_pairs = [rows for _, rows in sorted(pairs.items())
                      if "static" in rows and "adaptive" in rows]
    valid = {
        policy: [row for row in samples if row.get("concurrency") == policy and valid_sample(row)]
        for policy in ("static", "adaptive")
    }
    summary = {
        "attempts": len(samples),
        "failures": sum(bool(row.get("error")) for row in samples),
        "incomplete_logs": sum(
            row.get("serial_log_bytes") == 0 for row in samples
        ),
    }
    for policy, rows in valid.items():
        summary[policy] = {
            "target_ready_ms": describe([row["target_ready_ms"] for row in rows]),
            "minimum_jobs": describe([row["minimum_jobs"] for row in rows]),
        }
    summary["paired"] = paired_delta(complete_pairs, seed)
    return summary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--image", type=Path, required=True)
    parser.add_argument("--pairs", type=int, default=30)
    parser.add_argument("--cpus", type=int, default=4)
    parser.add_argument("--memory", type=int, default=4096)
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--timeout", type=int, default=60)
    parser.add_argument("--seed", type=int, default=83)
    parser.add_argument("--pressure", choices=PRESSURE, nargs="+", default=PRESSURE)
    parser.add_argument("--resume", type=Path, help="continue an interrupted run directory after verifying its configuration")
    args = parser.parse_args()
    if (args.pairs < 1 or args.cpus < 1 or args.memory < 1024 or not 1 <= args.jobs <= 64
            or args.timeout < 1 or len(set(args.pressure)) != len(args.pressure)):
        parser.error("invalid VM limits, pair count, or repeated pressure profiles")
    if os.geteuid() == 0:
        parser.error("run the benchmark as an unprivileged user")
    image = args.image.resolve()
    if not image.is_file() or not lab.is_state_child(image):
        parser.error("use a prepared guest image in vm/state")

    if args.resume:
        root = args.resume.resolve()
        runs_root = (lab.ROOT / "benchmarks" / "runs").resolve()
        if root.parent != runs_root or not root.name.startswith("concurrency-"):
            parser.error("--resume must name a concurrency run under benchmarks/runs")
        if not (root / "configuration.json").is_file():
            parser.error("--resume directory has no configuration.json")
    else:
        stamp = time.strftime("%Y%m%dT%H%M%SZ", time.gmtime()) + f"-{time.time_ns() % 1_000_000_000:09d}"
        root = lab.ROOT / "benchmarks" / "runs" / f"concurrency-{stamp}"
        root.mkdir(parents=True)
    kernel, initramfs = lab.ensure_boot_files(image)
    disk_chain = image_chain(image)
    qemu = subprocess.check_output(
        ["qemu-system-x86_64", "--version"], text=True, env=lab.env()
    ).splitlines()[0]
    host_cpu = next(
        (line.split(":", 1)[1].strip() for line in Path("/proc/cpuinfo").read_text().splitlines()
         if line.startswith("model name")), None
    )
    configuration = {
        "workload": "schedule-lab.target with a fixed static priority policy",
        "comparison": "configured job maximum with static versus PSI-aware admission",
        "pressure_profiles": args.pressure,
        "pairs_per_profile": args.pairs,
        "guest_vcpus": args.cpus,
        "guest_memory_mib": args.memory,
        "configured_jobs": args.jobs,
        "qemu": qemu,
        "host_kernel": platform.release(),
        "host_cpu": host_cpu,
        "base_image": str(image.relative_to(lab.ROOT)) if image.is_relative_to(lab.ROOT) else str(image),
        "base_sha256": sha256(image),
        "disk_chain": disk_chain,
        "kernel_sha256": sha256(kernel),
        "initramfs_sha256": sha256(initramfs),
        "disk_chain_hashing": hash_cache_report(),
        "host_cache": "uncontrolled; no host cache eviction",
        "random_seed": args.seed,
    }
    configuration_path = root / "configuration.json"
    if args.resume:
        previous = json.loads(configuration_path.read_text())
        identity_fields = (
            "workload", "comparison", "pressure_profiles",
            "guest_vcpus", "guest_memory_mib", "configured_jobs", "qemu", "host_kernel",
            "host_cpu", "base_image", "base_sha256", "disk_chain", "kernel_sha256",
            "initramfs_sha256", "random_seed",
        )
        differences = [key for key in identity_fields if previous.get(key) != configuration.get(key)]
        if differences:
            parser.error("--resume configuration mismatch: " + ", ".join(differences))
        if args.pairs < previous.get("pairs_per_profile", 0):
            parser.error("--resume cannot reduce the original pair count")
        if args.pairs > previous.get("pairs_per_profile", 0):
            previous["pairs_per_profile"] = args.pairs
            previous["extended_pairs_on_resume"] = True
        previous["resume_hashing"] = configuration["disk_chain_hashing"]
        previous["vm_temp_directory"] = str(lab.STATE / "tmp")
        save(configuration_path, previous)
    else:
        configuration["vm_temp_directory"] = str(lab.STATE / "tmp")
        save(configuration_path, configuration)

    options = SimpleNamespace(
        image=image, memory=args.memory, cpus=args.cpus, jobs=args.jobs,
        timeout=args.timeout, concurrency="static",
    )
    report = {"profiles": {}}
    for pressure in args.pressure:
        directory = root / pressure
        directory.mkdir(exist_ok=args.resume is not None)
        samples = load_samples(directory) if args.resume else []
        attempted = {(row.get("pair"), row.get("concurrency")) for row in samples}
        save(directory / "samples.json", samples)
        for pair in range(1, args.pairs + 1):
            order = ("static", "adaptive") if pair % 2 else ("adaptive", "static")
            for policy in order:
                if (pair, policy) in attempted:
                    continue
                log = directory / f"{pair:03d}-{policy}.serial"
                result = boot(
                    image, image, options, pressure, "static", log,
                    concurrency=policy,
                )
                result["pair"] = pair
                result["serial_log_bytes"] = serial_log_size(result, directory)
                samples.append(result)
                attempted.add((pair, policy))
                save(directory / "samples.json", samples)
                status = result["error"] or f"{result.get('target_ready_ms')} ms, min_jobs={result.get('minimum_jobs')}"
                print(f"{pressure}: pair {pair}/{args.pairs} {policy} {status}", flush=True)
        summary = summarize(samples, args.seed)
        report["profiles"][pressure] = summary
        save(directory / "summary.json", summary)
        save(root / "summary.json", report)
    return 0 if all(not value["failures"] for value in report["profiles"].values()) else 1


if __name__ == "__main__":
    raise SystemExit(main())
