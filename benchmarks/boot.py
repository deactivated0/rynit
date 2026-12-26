#!/usr/bin/env python3
"""Repeat the same Artix VM workload and preserve every serial log and result."""

import argparse
import json
from pathlib import Path
import platform
import re
import statistics
import subprocess
import sys
import time

from hash_cache import Sha256Cache

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "vm"))
import lab  # noqa: E402


_HASH_CACHE = None


def _hash_cache():
    global _HASH_CACHE
    if _HASH_CACHE is None:
        _HASH_CACHE = Sha256Cache(Sha256Cache.default_path())
    return _HASH_CACHE


def sha256(path):
    return _hash_cache().sha256(path)


def hash_cache_report():
    return _hash_cache().report()


def image_chain(image):
    """Return an ordered, content-hashed manifest of a QCOW2 backing chain."""
    chain = json.loads(subprocess.check_output(
        ["qemu-img", "info", "--backing-chain", "--output=json", str(image.resolve())],
        text=True,
        env=lab.env(),
    ))
    if not isinstance(chain, list) or not chain:
        raise ValueError("qemu-img returned an empty or invalid backing chain")
    manifest = []
    for item in chain:
        path = Path(item["filename"]).resolve()
        manifest.append({
            "name": path.name,
            "path": str(path.relative_to(lab.ROOT)) if path.is_relative_to(lab.ROOT) else str(path),
            "sha256": sha256(path),
            "virtual_size": item["virtual-size"],
            "actual_size": item.get("actual-size"),
            "backing_file": (
                Path(item["backing-filename"]).name
                if item.get("backing-filename")
                else None
            ),
        })
    return manifest


def describe(values):
    ordered = sorted(values)
    count = len(ordered)
    if not count:
        return None
    result = {"n": count, "median": statistics.median(ordered), "mean": statistics.mean(ordered),
              "minimum": ordered[0], "maximum": ordered[-1],
              "standard_deviation": statistics.stdev(ordered) if count > 1 else None}
    # Nearest-rank sample quantiles need enough samples to distinguish the tail.
    if count >= 20:
        result["p95"] = ordered[(95 * count + 99) // 100 - 1]
    if count >= 100:
        result["p99"] = ordered[(99 * count + 99) // 100 - 1]
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--image", type=Path, default=lab.IMAGE)
    parser.add_argument("--runs", type=int, default=30)
    parser.add_argument("--cpus", type=int, default=4)
    parser.add_argument("--memory", type=int, default=4096)
    parser.add_argument("--timeout", type=int, default=60)
    parser.add_argument("--jobs", type=int, help="override Rynit startup concurrency in direct-kernel mode")
    parser.add_argument("--boot", choices=["direct", "grub"], default="direct")
    parser.add_argument("--target", help="Rynit target whose readiness the run requires")
    parser.add_argument("--desktop", action="store_true", help="authenticate and exercise the headless labwc user profile")
    options = parser.parse_args()
    if options.desktop and (options.target is not None or options.jobs is not None or options.boot != "direct"):
        parser.error("--desktop selects its own direct-boot target and startup concurrency")
    if options.target is None:
        options.target = "interactive-lab.target" if options.desktop else "default.target"
    if min(options.runs, options.cpus, options.memory, options.timeout) < 1:
        parser.error("positive runs, CPU, memory, and timeout are required")
    if options.jobs is not None and (options.boot != "direct" or not 1 <= options.jobs <= 64):
        parser.error("--jobs requires direct boot and a value between 1 and 64")
    if ".." in options.target or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.@-]{0,88}\.target", options.target):
        parser.error("--target requires a valid .target unit name")
    if options.boot != "direct" and options.target != "default.target":
        parser.error("selecting a non-default target requires direct kernel boot")
    stamp = time.strftime("%Y%m%dT%H%M%SZ", time.gmtime())
    directory = lab.ROOT / "benchmarks" / "runs" / f"{stamp}-{time.time_ns() % 1_000_000_000:09d}"
    directory.mkdir(parents=True)
    version = subprocess.check_output(["qemu-system-x86_64", "--version"], text=True, env=lab.env()).splitlines()[0]
    kernel, initramfs = lab.ensure_boot_files(options.image) if options.boot == "direct" else (None, None)
    disks = image_chain(options.image)
    metadata = {
        "workload": ("PAM-authenticated labwc with the wlroots headless backend and Pixman, PipeWire and WirePlumber"
                     if options.desktop else f"{options.target} plus detected serial login prompt"),
        "profile": "Rynit Artix VM",
        "target": options.target,
        "boot": options.boot, "host_kernel": platform.release(), "qemu": version,
        "host_processor": next((line.split(":", 1)[1].strip() for line in Path("/proc/cpuinfo").read_text().splitlines() if line.startswith("model name")), None),
        "guest_vcpus": options.cpus, "guest_memory_mib": options.memory, "guest_rynit_jobs": options.jobs,
        "disk_sha256": disks[0]["sha256"], "disk_chain": disks,
        "kernel_sha256": sha256(kernel) if options.boot == "direct" else None,
        "initramfs_sha256": sha256(initramfs) if options.boot == "direct" else None,
        "disk_chain_hashing": hash_cache_report(),
        "guest_disk": "VirtIO QCOW2, cache=none, disposable QEMU overlay",
        "host_cache": "uncontrolled; no host cache eviction", "requested_runs": options.runs,
    }
    (directory / "configuration.json").write_text(json.dumps(metadata, indent=2) + "\n")
    samples = []
    for index in range(1, options.runs + 1):
        log = directory / f"{index:03d}.serial"
        try:
            if options.desktop:
                result = lab.run_interactive(options.image, options.memory, options.cpus, options.timeout, log, desktop=True)
                result["authenticated_to_desktop_ready_ms"] = result["desktop_ready_ms"] - result["interactive_authenticated_ms"]
            else:
                args = lab.qemu(options.image, options.memory, options.cpus, snapshot=True)
                if options.boot == "direct":
                    extra = [f"rynit.target={options.target}"] if options.target != "default.target" else []
                    if options.jobs is not None:
                        extra.append(f"rynit.jobs={options.jobs}")
                    args = lab.guest_kernel(args, "init=/usr/bin/rynit", " ".join(extra), image=options.image)
                result = lab.supervise(args, log, options.timeout,
                                       stop_at=lambda times: "host_target_signal_ms" in times and "console_login_ms" in times)
        except RuntimeError:
            result = json.loads(log.with_suffix(".json").read_text())
        result["attempt"] = index
        samples.append(result)
        (directory / "samples.json").write_text(json.dumps(samples, indent=2) + "\n")
        ready = (f"{result['authenticated_to_desktop_ready_ms']:.1f} ms from login to desktop"
                 if "authenticated_to_desktop_ready_ms" in result else f"{result.get('target_ready_ms')} ms manager to ready")
        print(f"{index}/{options.runs} {result.get('error') or ready}", flush=True)
    valid = [item for item in samples if not item.get("error") and item.get("target") == options.target and "console_login_ms" in item]
    summary = {"attempts": len(samples), "completed": len(valid), "failed": len(samples) - len(valid)}
    for key in ["manager_init_ms", "target_ready_ms", "host_target_signal_ms", "console_login_ms"]:
        summary[key] = describe([sample[key] for sample in valid])
    if options.desktop:
        for key in ["authenticated_to_desktop_ready_ms", "desktop_ready_ms", "desktop_manager_ready_ms",
                    "desktop_teardown_ms", "desktop_rss_kib", "desktop_pss_kib", "desktop_threads"]:
            summary[key] = describe([sample[key] for sample in valid])
    (directory / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(directory)
    return 0 if len(valid) == len(samples) else 1


if __name__ == "__main__":
    sys.exit(main())
