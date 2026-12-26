#!/usr/bin/env python3
"""Train and compare static/adaptive scheduling for the Artix Labwc user session."""

import argparse
import hashlib
import json
from pathlib import Path
import platform
import random
import statistics
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "vm"))
import lab  # noqa: E402
from boot import describe  # noqa: E402

POLICIES = ("static", "adaptive")


def image_reference(image):
    try:
        return str(image.relative_to(lab.ROOT))
    except ValueError:
        return str(image)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def paired_delta(pairs, seed):
    differences = [pair["adaptive"]["authenticated_to_desktop_ready_ms"]
                   - pair["static"]["authenticated_to_desktop_ready_ms"] for pair in pairs]
    if not differences:
        return None
    rng = random.Random(seed)
    draws = sorted(statistics.median(rng.choices(differences, k=len(differences)))
                   for _ in range(5000))
    return {
        "unit": "ms, adaptive minus static",
        "complete_pairs": len(differences),
        "median_difference_ms": statistics.median(differences),
        "bootstrap_median_interval_95_ms": [draws[124], draws[4874]],
        "adaptive_faster_pairs": sum(value < 0 for value in differences),
        "same_ms_pairs": sum(value == 0 for value in differences),
    }


def readiness_outcome(paired):
    if paired is None:
        return "No complete comparison pairs are available."
    lower, upper = paired["bootstrap_median_interval_95_ms"]
    if lower > 0:
        return "Static scheduling reached desktop readiness sooner in this fixture."
    if upper < 0:
        return "Adaptive scheduling reached desktop readiness sooner in this fixture."
    return "The paired interval includes zero; this run does not establish a readiness winner."


def render_readme(directory, metadata, summary):
    paired = summary["paired_desktop_readiness"]
    lines = [
        "# Rynit static versus adaptive desktop scheduling",
        "",
        readiness_outcome(paired),
        "",
        f"This run completed {summary['complete_pairs']} of {metadata['matched_pairs']} paired evaluations "
        f"with {summary['failures']} failed attempts after {metadata['training_boots']} profile-training boots. "
        "Both policies used the same learned profile and Artix image, with counterbalanced order.",
        "",
        f"Host: {metadata['host_cpu']} · `{metadata['host_kernel']}` · {metadata['qemu']}; "
        f"guest: {metadata['vcpus']} vCPUs, {metadata['memory_mib']} MiB RAM.",
        "",
        "| Metric | Static median (ms) | Adaptive median (ms) | Adaptive − static paired median (95% bootstrap interval) |",
        "|---|---:|---:|---:|",
    ]
    for metric, label in (
        ("authenticated_to_desktop_ready_ms", "Authenticated login to desktop-ready"),
        ("desktop_manager_ready_ms", "User manager ready"),
    ):
        static = summary["profiles"]["static"][metric]
        adaptive = summary["profiles"]["adaptive"][metric]
        if metric == "authenticated_to_desktop_ready_ms" and paired is not None:
            interval = paired["bootstrap_median_interval_95_ms"]
            delta = paired["median_difference_ms"]
            delta_text = f"{delta:+.1f} [{interval[0]:+.1f}, {interval[1]:+.1f}]"
        else:
            delta_text = "not paired"
        static_text = f"{static['median']:.1f}" if static and static.get("median") is not None else "unavailable"
        adaptive_text = f"{adaptive['median']:.1f}" if adaptive and adaptive.get("median") is not None else "unavailable"
        lines.append(f"| {label} | {static_text} | {adaptive_text} | {delta_text} |")
    lines.extend([
        "",
        "A positive paired difference means adaptive took longer; a negative value means adaptive was faster. The interval describes this learned profile and software-rendered VM workload only.",
        "",
        "## Scope and artifacts",
        "",
        "This is a headless Labwc/Pixman desktop-readiness test in QEMU/KVM. It does not test a physical GPU, passthrough, games, FPS, or native boot performance. Host page cache was uncontrolled. The configured image, its SHA-256, kernel/initramfs hashes, trained overlay hash, and VM settings are in `configuration.json`; training and every paired attempt are retained in JSON and serial logs. `desktop-scheduler.svg` plots the paired readiness differences. `checksums.sha256` covers the report and run artifacts.",
        "",
        f"Reproduce with `python3 benchmarks/desktop_schedule.py --image {metadata['image']} --pairs {metadata['matched_pairs']} --training {metadata['training_boots']} --cpus {metadata['vcpus']} --memory {metadata['memory_mib']} --timeout {metadata['timeout_seconds']}`.",
    ])
    (directory / "README.md").write_text("\n".join(lines) + "\n")


def write_manifest(directory):
    files = sorted(path for path in directory.iterdir()
                   if path.is_file() and path.name != "checksums.sha256")
    entries = [f"{hashlib.sha256(path.read_bytes()).hexdigest()}  {path.name}" for path in files]
    (directory / "checksums.sha256").write_text("\n".join(entries) + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--image", type=Path, required=True,
                        help="packaged Artix image with the desktop profile and lab fixtures")
    parser.add_argument("--pairs", type=int, default=30)
    parser.add_argument("--training", type=int, default=3)
    parser.add_argument("--cpus", type=int, default=4)
    parser.add_argument("--memory", type=int, default=4096)
    parser.add_argument("--timeout", type=int, default=90,
                        help="guest deadline; persistent training waits for its 60-second poweroff timer")
    parser.add_argument("--seed", type=int, default=97)
    args = parser.parse_args()
    if args.pairs < 1 or args.training < 2 or args.cpus < 1 or args.memory < 1024 or args.timeout <= 60:
        parser.error("need positive VM limits, at least two training boots, and timeout greater than 60 seconds")
    image = args.image.resolve()
    if not image.is_file() or not lab.is_state_child(image):
        parser.error("use a packaged Artix image in vm/state")

    stamp = time.strftime("%Y%m%dT%H%M%SZ", time.gmtime()) + f"-{time.time_ns() % 1_000_000_000:09d}"
    result_dir = lab.ROOT / "benchmarks" / "runs" / f"desktop-scheduler-{stamp}"
    result_dir.mkdir(parents=True)
    trained = lab.STATE / "desktop-scheduler" / f"{stamp}.qcow2"
    trained.parent.mkdir(parents=True, exist_ok=True)
    lab.run(["qemu-img", "create", "-f", "qcow2", "-F", "qcow2", "-b", str(image), str(trained)])
    kernel, initramfs = lab.ensure_boot_files(image)
    overlay_boot = lab.boot_files(trained)
    overlay_boot[0].parent.mkdir(parents=True, exist_ok=True)
    for source, target in zip((kernel, initramfs), overlay_boot, strict=True):
        target.write_bytes(source.read_bytes())
    qemu_version = subprocess.check_output(["qemu-system-x86_64", "--version"], text=True,
                                           env=lab.env()).splitlines()[0]
    metadata = {
        "workload": "interactive Artix getty login followed by Labwc, PipeWire, WirePlumber and polkit agent readiness",
        "user_manager_target": "desktop-test.target",
        "vcpus": args.cpus,
        "memory_mib": args.memory,
        "training_boots": args.training,
        "matched_pairs": args.pairs,
        "pair_order": "static first on odd pairs, adaptive first on even pairs",
        "timeout_seconds": args.timeout,
        "qemu": qemu_version,
        "host_kernel": platform.release(),
        "host_cpu": next((line.split(":", 1)[1].strip()
                           for line in Path("/proc/cpuinfo").read_text().splitlines()
                           if line.startswith("model name")), None),
        "image": image_reference(image),
        "image_sha256": digest(image),
        "kernel_sha256": digest(kernel),
        "initramfs_sha256": digest(initramfs),
        "trained_overlay": str(trained.relative_to(lab.ROOT)),
        "training_policy": "static with user-manager learning enabled",
        "evaluation_policy": "static and adaptive, same learned profile and disposable VM snapshots",
        "desktop_ready_metric": "milliseconds from authenticated serial login to Wayland-ready marker",
        "host_cache": "uncontrolled; no host cache eviction",
        "graphics": "QEMU headless Labwc backend with Pixman; no physical GPU measurements",
    }
    (result_dir / "configuration.json").write_text(json.dumps(metadata, indent=2) + "\n")

    training_rows = []
    for index in range(1, args.training + 1):
        log = result_dir / f"training-{index:02d}.serial"
        try:
            report = lab.run_interactive(trained, args.memory, args.cpus, args.timeout, log,
                                        desktop=True, desktop_schedule="static", desktop_learn=True,
                                        persistent=True)
        except RuntimeError:
            report = json.loads(log.with_suffix(".json").read_text())
        training_rows.append(report)
        (result_dir / "training.json").write_text(json.dumps(training_rows, indent=2) + "\n")
        print(f"training {index}/{args.training}: {report.get('error') or report.get('desktop_samples_recorded', 0)} samples recorded",
              flush=True)
        if report.get("error"):
            raise RuntimeError(f"desktop profile training failed; see {result_dir}")
    lab.run(["qemu-img", "check", str(trained)])
    metadata["trained_overlay_sha256"] = digest(trained)
    (result_dir / "configuration.json").write_text(json.dumps(metadata, indent=2) + "\n")

    rows = []
    complete = []
    for pair_id in range(1, args.pairs + 1):
        pair = {}
        order = POLICIES if pair_id % 2 else POLICIES[::-1]
        for policy in order:
            log = result_dir / f"{pair_id:03d}-{policy}.serial"
            try:
                report = lab.run_interactive(trained, args.memory, args.cpus, args.timeout, log,
                                            desktop=True, desktop_schedule=policy)
                report["authenticated_to_desktop_ready_ms"] = (
                    report["desktop_ready_ms"] - report["interactive_authenticated_ms"])
            except RuntimeError:
                report = json.loads(log.with_suffix(".json").read_text())
            report.update(pair=pair_id, policy=policy)
            pair[policy] = report
            rows.append(report)
            (result_dir / "samples.json").write_text(json.dumps(rows, indent=2) + "\n")
            print(f"pair {pair_id}/{args.pairs} {policy}: "
                  f"{report.get('error') or report.get('authenticated_to_desktop_ready_ms')} ms",
                  flush=True)
        if all(not sample.get("error") for sample in pair.values()):
            complete.append(pair)

    summary = {
        "attempts": len(rows),
        "failures": sum(bool(row.get("error")) for row in rows),
        "complete_pairs": len(complete),
        "profiles": {
            policy: {
                metric: describe([row[metric] for row in rows
                                  if row.get("policy") == policy and not row.get("error")])
                for metric in ("authenticated_to_desktop_ready_ms", "desktop_manager_ready_ms",
                               "desktop_pss_kib", "desktop_threads")
            }
            for policy in POLICIES
        },
        "paired_desktop_readiness": paired_delta(complete, args.seed),
        "interpretation": "KVM software-rendered desktop readiness only; no FPS or physical GPU claim",
    }
    (result_dir / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    if complete:
        plot = result_dir / "desktop-scheduler.svg"
        lab.run([sys.executable, str(lab.ROOT / "benchmarks/desktop_schedule_plot.py"),
                 str(result_dir), str(plot)])
    render_readme(result_dir, metadata, summary)
    write_manifest(result_dir)
    print(json.dumps(summary, indent=2))
    print(result_dir)
    return 0 if summary["failures"] == 0 and summary["complete_pairs"] == args.pairs else 1


if __name__ == "__main__":
    sys.exit(main())
