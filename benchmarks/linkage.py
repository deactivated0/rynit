#!/usr/bin/env python3
"""Paired Artix boot comparison for dynamic and static PID 1 images."""

import argparse
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
from boot import describe, lab, sha256  # noqa: E402
from compare import describe_paired  # noqa: E402

VARIANTS = ("dynamic", "static")
METRICS = ("manager_init_ms", "target_ready_ms", "host_target_signal_ms", "console_login_ms")


def disk_chain(image, digest_cache):
    result = subprocess.check_output(
        ["qemu-img", "info", "--backing-chain", "--output=json", str(image)],
        text=True,
        env=lab.env(),
    )
    entries = json.loads(result)
    chain = []
    for entry in entries:
        path = Path(entry["filename"]).resolve()
        digest = digest_cache.setdefault(path, None)
        if digest is None:
            digest = sha256(path)
            digest_cache[path] = digest
        chain.append({"name": path.name, "sha256": digest})
    return chain


def verify_shared_inputs(chains, kernel_hashes):
    if kernel_hashes["dynamic"] != kernel_hashes["static"]:
        raise ValueError("dynamic and static images must use the same kernel and initramfs")
    dynamic = [entry["sha256"] for entry in chains["dynamic"]]
    static_parent_chain = [entry["sha256"] for entry in chains["static"][1:]]
    if static_parent_chain != dynamic:
        raise ValueError("static image must be a linked overlay over the dynamic image chain")


def order_for_pair(index):
    return VARIANTS if index % 2 else VARIANTS[::-1]


def attempt(image, variant, directory, index, options):
    log = directory / f"{index:03d}-{variant}.serial"
    args = lab.qemu(image, options.memory, options.cpus, snapshot=True)
    args = lab.guest_kernel(args, "init=/usr/bin/rynit", image=image)
    try:
        result = lab.supervise(
            args,
            log,
            options.timeout,
            stop_at=lambda times: "host_target_signal_ms" in times and "console_login_ms" in times,
        )
    except RuntimeError:
        result = json.loads(log.with_suffix(".json").read_text())
    if not result.get("error") and result.get("target") != "default.target":
        result["error"] = f"unexpected readiness target {result.get('target')!r}"
    result["variant"] = variant
    result["attempt"] = index
    return result


def summarize(pairs):
    matched = [pair for pair in pairs if all(not pair[name].get("error") for name in VARIANTS)]
    variants = {
        name: {
            "completed": sum(not pair[name].get("error") for pair in pairs),
            "metrics": {
                metric: describe([
                    pair[name][metric]
                    for pair in pairs
                    if not pair[name].get("error") and metric in pair[name]
                ])
                for metric in METRICS
            },
        }
        for name in VARIANTS
    }
    paired = {
        f"{first}_minus_{second}": {
            metric: describe_paired([
                pair[first][metric] - pair[second][metric]
                for pair in matched
                if metric in pair[first] and metric in pair[second]
            ])
            for metric in METRICS
        }
        for first, second in (("static", "dynamic"),)
    }
    return {
        "attempted_pairs": len(pairs),
        "completed_pairs": len(matched),
        "failed_attempts": {
            name: len(pairs) - variants[name]["completed"] for name in VARIANTS
        },
        "variants": variants,
        "paired_differences": paired,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dynamic-image", type=Path, required=True)
    parser.add_argument("--static-image", type=Path, required=True)
    parser.add_argument("--pairs", type=int, default=30)
    parser.add_argument("--cpus", type=int, default=4)
    parser.add_argument("--memory", type=int, default=4096)
    parser.add_argument("--timeout", type=int, default=45)
    options = parser.parse_args()
    if min(options.pairs, options.cpus, options.memory, options.timeout) < 1 or options.memory < 1024:
        parser.error("positive pairs, CPUs, timeout and at least 1024 MiB memory are required")
    if os.geteuid() == 0:
        parser.error("run the QEMU lab as an unprivileged user")

    options.dynamic_image = options.dynamic_image.resolve(strict=True)
    options.static_image = options.static_image.resolve(strict=True)
    if options.dynamic_image == options.static_image:
        parser.error("dynamic and static images must be different files")

    run_root = lab.benchmark_runs_root()
    stamp = time.strftime("%Y%m%dT%H%M%SZ", time.gmtime())
    directory = run_root / f"linkage-{stamp}-{time.time_ns() % 10**9:09d}"
    directory.mkdir()

    kernel_files = {
        name: lab.ensure_boot_files(getattr(options, f"{name}_image"))
        for name in VARIANTS
    }
    digest_cache = {}
    chains = {
        name: disk_chain(getattr(options, f"{name}_image"), digest_cache)
        for name in VARIANTS
    }
    kernel_hashes = {
        name: tuple(sha256(path) for path in kernel_files[name]) for name in VARIANTS
    }
    verify_shared_inputs(chains, kernel_hashes)
    qemu_version = subprocess.check_output(
        ["qemu-system-x86_64", "--version"], text=True, env=lab.env()
    ).splitlines()[0]
    metadata = {
        "workload": "default.target plus detected serial login prompt",
        "order": "alternate dynamic-first and static-first by pair",
        "pairs": options.pairs,
        "guest_vcpus": options.cpus,
        "guest_memory_mib": options.memory,
        "guest_rynit_jobs": "kernel default",
        "host_kernel": platform.release(),
        "host_processor": next((
            line.split(":", 1)[1].strip()
            for line in Path("/proc/cpuinfo").read_text().splitlines()
            if line.startswith("model name")
        ), None),
        "qemu": qemu_version,
        "host_cache": "uncontrolled; no host cache eviction",
        "kernel_sha256": sha256(kernel_files["dynamic"][0]),
        "initramfs_sha256": sha256(kernel_files["dynamic"][1]),
        "images": {
            "dynamic": {"path": str(options.dynamic_image), "disk_chain": chains["dynamic"]},
            "static": {"path": str(options.static_image), "disk_chain": chains["static"]},
        },
    }
    (directory / "configuration.json").write_text(json.dumps(metadata, indent=2) + "\n")

    pairs = []
    for index in range(1, options.pairs + 1):
        order = order_for_pair(index)
        pair = {"pair": index, "order": list(order)}
        for variant in order:
            result = attempt(getattr(options, f"{variant}_image"), variant, directory, index, options)
            pair[variant] = result
            error = result.get("error")
            ready = result.get("target_ready_ms")
            detail = error or f"{ready} ms manager to ready"
            print(f"{index}/{options.pairs} {variant} {detail}", flush=True)
        pairs.append(pair)
        (directory / "samples.json").write_text(json.dumps(pairs, indent=2) + "\n")

    summary = summarize(pairs)
    (directory / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(directory)
    return 0 if summary["completed_pairs"] == options.pairs else 1


if __name__ == "__main__":
    sys.exit(main())
