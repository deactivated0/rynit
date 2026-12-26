#!/usr/bin/env python3
"""Paired Artix KVM boot comparison with the optional gaming package present/absent."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import time

from boot import describe, lab
from compare import describe_paired


def file_sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def image_chain(path):
    images = json.loads(
        subprocess.check_output(
            ["qemu-img", "info", "--backing-chain", "--output=json", str(path)],
            text=True,
            env=lab.env(),
        )
    )
    return [
        {
            "name": Path(image["filename"]).name,
            "sha256": file_sha256(Path(image["filename"])),
            "virtual_size": image["virtual-size"],
            "backing_file": Path(image["backing-filename"]).name if image.get("backing-filename") else None,
        }
        for image in images
    ]


def validate_shared_image_chain(with_chain, without_chain):
    """Require sibling variants with identical parent layers and chain depth."""
    if len(with_chain) < 2 or len(with_chain) != len(without_chain):
        raise ValueError("gaming variants must have equal QCOW2 chain depth and a shared backing image")
    if with_chain[1:] != without_chain[1:]:
        raise ValueError("gaming variants must share identical backing images and hashes")
    if with_chain[0]["sha256"] == without_chain[0]["sha256"]:
        raise ValueError("gaming variants have identical top-layer content hashes")


def run_boot(image, kernel_image, log, *, cpus, memory, timeout, target):
    args = lab.qemu(image, memory, cpus, snapshot=True)
    extra = f"rynit.target={target}" if target != "default.target" else ""
    args = lab.guest_kernel(args, "init=/usr/bin/rynit", extra, image=kernel_image)
    try:
        result = lab.supervise(
            args,
            log,
            timeout,
            stop_at=lambda times: "host_target_signal_ms" in times and "console_login_ms" in times,
        )
    except RuntimeError:
        result = json.loads(log.with_suffix(".json").read_text())
    result["image"] = image.name
    result["target_expected"] = target
    result["valid"] = (
        not result.get("error")
        and result.get("target") == target
        and "console_login_ms" in result
    )
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--with-gaming", type=Path, required=True)
    parser.add_argument("--without-gaming", type=Path, required=True)
    parser.add_argument("--pairs", type=int, default=30)
    parser.add_argument("--cpus", type=int, default=4)
    parser.add_argument("--memory", type=int, default=4096)
    parser.add_argument("--timeout", type=int, default=60)
    parser.add_argument("--target", default="default.target")
    args = parser.parse_args()
    if min(args.pairs, args.cpus, args.memory, args.timeout) < 1 or args.memory < 1024:
        parser.error("pairs, CPUs and timeout must be positive; guest memory must be at least 1024 MiB")
    if os.geteuid() == 0:
        parser.error("run the QEMU benchmark as an unprivileged user")
    for image in (args.with_gaming, args.without_gaming):
        if not image.is_file():
            parser.error(f"image not found: {image}")
    if args.with_gaming.resolve() == args.without_gaming.resolve():
        parser.error("the two image paths must differ")

    args.with_gaming = args.with_gaming.resolve()
    args.without_gaming = args.without_gaming.resolve()
    kernel, initramfs = lab.ensure_boot_files(args.with_gaming)
    timestamp = time.strftime("%Y%m%dT%H%M%SZ", time.gmtime())
    root = lab.benchmark_runs_root()
    directory = root / f"gaming-inactive-{timestamp}-{time.time_ns() % 1_000_000_000:09d}"
    directory.mkdir(parents=True)
    qemu_version = subprocess.check_output(
        ["qemu-system-x86_64", "--version"], text=True, env=lab.env()
    ).splitlines()[0]
    image_chains = {
        "with_gaming": image_chain(args.with_gaming),
        "without_gaming": image_chain(args.without_gaming),
        "kernel": file_sha256(kernel),
        "initramfs": file_sha256(initramfs),
    }
    try:
        validate_shared_image_chain(
            image_chains["with_gaming"], image_chains["without_gaming"]
        )
    except ValueError as error:
        parser.error(str(error))
    configuration = {
        "workload": f"{args.target} readiness plus serial login; optional gaming package installed but inactive",
        "target": args.target,
        "host_kernel": platform.release(),
        "host_cpu": next(
            (line.split(":", 1)[1].strip() for line in Path("/proc/cpuinfo").read_text().splitlines()
             if line.startswith("model name")),
            None,
        ),
        "qemu": qemu_version,
        "guest_vcpus": args.cpus,
        "guest_memory_mib": args.memory,
        "guest_cpu_model": "host passthrough",
        "guest_disk": "VirtIO QCOW2 snapshot overlay, cache=none",
        "host_cache": "uncontrolled; no host cache eviction",
        "graphics_or_game_workload": "none; boot and serial readiness only",
        "gpu_passthrough": False,
        "pairs_requested": args.pairs,
        "image_chains": image_chains,
        "with_gaming_image": str(args.with_gaming),
        "without_gaming_image": str(args.without_gaming),
        "package_change": "only rynit-gaming is installed in one overlay; the package-free variant is an empty sibling overlay; both share identical parent images and core-package state",
    }
    (directory / "configuration.json").write_text(json.dumps(configuration, indent=2) + "\n")

    pairs = []
    for index in range(1, args.pairs + 1):
        order = ("with_gaming", "without_gaming") if index % 2 else ("without_gaming", "with_gaming")
        pair = {"pair": index, "order": order}
        for condition in order:
            image = args.with_gaming if condition == "with_gaming" else args.without_gaming
            result = run_boot(
                image,
                args.with_gaming,
                directory / f"{index:03d}-{condition}.serial",
                cpus=args.cpus,
                memory=args.memory,
                timeout=args.timeout,
                target=args.target,
            )
            pair[condition] = result
        pair["valid"] = pair["with_gaming"]["valid"] and pair["without_gaming"]["valid"]
        if pair["valid"]:
            for metric in ("manager_init_ms", "target_ready_ms", "host_target_signal_ms", "console_login_ms"):
                pair[f"with_minus_without_{metric}"] = pair["with_gaming"][metric] - pair["without_gaming"][metric]
        pairs.append(pair)
        (directory / "pairs.json").write_text(json.dumps(pairs, indent=2) + "\n")
        state = "ok" if pair["valid"] else "failed"
        print(f"{index}/{args.pairs} {state} order={order}", flush=True)

    valid = [pair for pair in pairs if pair["valid"]]
    summary = {
        "requested_pairs": args.pairs,
        "completed_pairs": len(valid),
        "failed_pairs": len(pairs) - len(valid),
        "with_gaming": {},
        "without_gaming": {},
        "paired_with_minus_without": {},
    }
    metrics = ("manager_init_ms", "target_ready_ms", "host_target_signal_ms", "console_login_ms")
    for condition in ("with_gaming", "without_gaming"):
        samples = [pair[condition] for pair in valid]
        summary[condition] = {
            metric: describe([sample[metric] for sample in samples]) for metric in metrics
        }
    for metric in metrics:
        summary["paired_with_minus_without"][metric] = describe_paired(
            [pair[f"with_minus_without_{metric}"] for pair in valid]
        )
    (directory / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    print(directory)
    return 0 if len(valid) == len(pairs) else 1


if __name__ == "__main__":
    sys.exit(main())
