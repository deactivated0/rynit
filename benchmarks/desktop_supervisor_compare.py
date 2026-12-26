#!/usr/bin/env python3
"""Run counterbalanced Rynit/rival desktop studies with matched boot files."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import random
import shutil
import statistics
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "vm"))
import lab  # noqa: E402
from boot import describe, image_chain  # noqa: E402

RIVALS = ("dinit", "openrc", "s6", "runit", "systemd")
RIVAL_LABELS = {
    "dinit": "Dinit",
    "openrc": "OpenRC",
    "s6": "s6-linux-init/s6-rc",
    "runit": "Artix runit",
    "systemd": "systemd (Arch root)",
}
METRICS = ("desktop_ready_ms", "authenticated_to_desktop_ready_ms")
MIN_PAIRS_FOR_INTERVAL = 20


def file_sha256(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def boot_files_match(rynit_kernel, rynit_initramfs, systemd_kernel, systemd_initramfs):
    return (
        file_sha256(rynit_kernel) == file_sha256(systemd_kernel)
        and file_sha256(rynit_initramfs) == file_sha256(systemd_initramfs)
    )


def supervisor_boot_images(supervisor, rynit_image, systemd_image=None):
    if supervisor == "systemd":
        if systemd_image is None:
            raise ValueError("systemd needs a separate Arch-root image")
        return systemd_image, rynit_image
    return rynit_image, None


def root_images_have_matched_storage(rynit_chain, systemd_chain):
    return (
        len(rynit_chain) == 1
        and len(systemd_chain) == 1
        and rynit_chain[0].get("virtual_size") == systemd_chain[0].get("virtual_size")
    )


def kvm_accessible():
    try:
        descriptor = os.open("/dev/kvm", os.O_RDWR | os.O_CLOEXEC)
    except OSError:
        return False
    os.close(descriptor)
    return True


def paired_delta(pairs, metric, seed, rival="dinit"):
    rival_label = RIVAL_LABELS[rival]
    differences = [pair[rival][metric] - pair["rynit"][metric] for pair in pairs]
    if not differences:
        return None
    interval = None
    if len(differences) >= MIN_PAIRS_FOR_INTERVAL:
        rng = random.Random(seed)
        draws = sorted(
            statistics.median(rng.choices(differences, k=len(differences)))
            for _ in range(10_000)
        )
        interval = [draws[249], draws[9749]]
    return {
        "unit": f"ms, {rival_label} minus Rynit",
        "complete_pairs": len(differences),
        "median_difference_ms": statistics.median(differences),
        "bootstrap_median_interval_95_ms": interval,
        f"{rival}_faster_pairs": sum(value < 0 for value in differences),
        "same_ms_pairs": sum(value == 0 for value in differences),
        "rynit_faster_pairs": sum(value > 0 for value in differences),
    }


def collect_pair(sample_rows, pair_id, first, second, supervisors):
    by_supervisor = {row["supervisor"]: row for row in sample_rows
                     if row.get("pair") == pair_id}
    if set(by_supervisor) != set(supervisors):
        return None
    if any(row.get("error") or row.get("qemu_status") != 0 for row in by_supervisor.values()):
        return None
    if any(metric not in row for row in by_supervisor.values() for metric in METRICS):
        return None
    if any(row.get("pair_order") != f"{first},{second}" for row in by_supervisor.values()):
        return None
    return by_supervisor


def paired_rows(rows, pairs, rival="dinit"):
    complete = []
    supervisors = ("rynit", rival)
    for pair_id in range(1, pairs + 1):
        first, second = (supervisors if pair_id % 2 else supervisors[::-1])
        pair = collect_pair(rows, pair_id, first, second, supervisors)
        if pair is not None:
            complete.append(pair)
    return complete


def pending_attempts(rows, pairs, rival):
    """Return missing supervisor attempts in the study's counterbalanced order."""
    supervisors = ("rynit", rival)
    seen = set()
    for row in rows:
        pair_id = row.get("pair")
        supervisor = row.get("supervisor")
        if not isinstance(pair_id, int) or not 1 <= pair_id <= pairs:
            raise ValueError(f"invalid saved pair number: {pair_id!r}")
        if supervisor not in supervisors:
            raise ValueError(f"invalid saved supervisor: {supervisor!r}")
        key = pair_id, supervisor
        if key in seen:
            raise ValueError(f"duplicate saved sample: pair {pair_id} {supervisor}")
        seen.add(key)
        order = supervisors if pair_id % 2 else supervisors[::-1]
        if row.get("pair_order") != ",".join(order):
            raise ValueError(f"saved sample has an unexpected order: pair {pair_id}")
    pending = []
    for pair_id in range(1, pairs + 1):
        order = supervisors if pair_id % 2 else supervisors[::-1]
        order_text = ",".join(order)
        pending.extend(
            (pair_id, supervisor, order_text)
            for supervisor in order
            if (pair_id, supervisor) not in seen
        )
    return pending


def readiness_outcome(summary, rival="dinit"):
    """Describe each readiness interval independently without inventing a winner."""
    if summary["complete_pairs"] == 0:
        return "No comparison is available because there are no complete pairs."
    if summary["complete_pairs"] < MIN_PAIRS_FOR_INTERVAL:
        return (
            f"Fewer than {MIN_PAIRS_FOR_INTERVAL} complete pairs; paired intervals are omitted "
            "and no winner claim is made."
        )

    rival_label = RIVAL_LABELS[rival]

    def winner(metric):
        paired = summary["paired_differences"][metric]
        interval = paired["bootstrap_median_interval_95_ms"]
        if interval is None:
            return None
        if interval[0] > 0:
            return "Rynit"
        if interval[1] < 0:
            return rival_label
        return None

    launch = winner("desktop_ready_ms")
    login = winner("authenticated_to_desktop_ready_ms")
    if launch == login and launch is not None:
        return f"{launch} is faster for both measured intervals in this fixture."
    if launch and login and launch != login:
        return (
            f"{launch} reached desktop readiness sooner from QEMU launch, while {login} had "
            "the lower authenticated-login-to-desktop interval in this fixture."
        )
    if launch:
        return (
            f"{launch} reached desktop readiness sooner from QEMU launch in this fixture. "
            "The authenticated-login interval includes zero, so it does not establish a "
            "post-login winner."
        )
    if login:
        return (
            "The QEMU-launch-to-desktop interval includes zero, so it does not establish an "
            f"overall launch winner. The authenticated-login interval favors {login}."
        )
    return (
        "Both paired readiness intervals include zero; neither establishes a winner "
        "in this fixture."
    )


def write_plot(output, complete, readiness, rival="dinit"):
    import matplotlib
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt

    rival_label = RIVAL_LABELS[rival]
    figure, axes = plt.subplots(2, 1, figsize=(8.8, 6.2), layout="constrained")
    labels = (
        ("desktop_ready_ms", "QEMU launch to desktop ready"),
        ("authenticated_to_desktop_ready_ms", "Authenticated login to desktop ready"),
    )
    for axis, (metric, label) in zip(axes, labels, strict=True):
        differences = [pair[rival][metric] - pair["rynit"][metric]
                       for pair in complete]
        axis.axvline(0, color="#4b5563", linewidth=1, zorder=0)
        for index, difference in enumerate(differences):
            jitter = ((index * 7) % 17 - 8) * 0.025
            axis.scatter(difference, jitter, color="#3b82a0", s=24, alpha=0.62,
                         edgecolors="none", zorder=2)
        paired = readiness[metric]
        interval = paired["bootstrap_median_interval_95_ms"]
        if interval is not None:
            axis.plot(interval, [0, 0], color="#174a66", linewidth=3, zorder=3)
        axis.scatter(paired["median_difference_ms"], 0, color="#174a66", marker="D",
                     edgecolors="white", linewidths=0.8, s=58, zorder=4)
        axis.set_yticks([])
        axis.set_ylim(-0.42, 0.42)
        axis.set_xlabel(f"{rival_label} minus Rynit (ms); negative favors {rival_label}")
        axis.set_title(label, loc="left")
        annotation = (
            f"Median {paired['median_difference_ms']:.1f} ms · 95% bootstrap interval "
            f"[{interval[0]:.1f}, {interval[1]:.1f}] ms"
            if interval is not None else
            f"Median {paired['median_difference_ms']:.1f} ms · interval omitted below "
            f"{MIN_PAIRS_FOR_INTERVAL} complete pairs"
        )
        axis.text(
            0.01, 0.96, annotation,
            transform=axis.transAxes, va="top", color="#334155", fontsize=9,
        )
        axis.spines[["top", "right", "left"]].set_visible(False)
        axis.tick_params(axis="y", length=0)
        axis.grid(axis="x", color="#dce3eb", alpha=0.7)
        axis.set_axisbelow(True)
    figure.suptitle(f"Rynit vs {rival_label} Artix desktop readiness: {len(complete)} matched KVM pairs",
                    x=0.02, ha="left")
    output.parent.mkdir(parents=True, exist_ok=True)
    figure.savefig(output, metadata={"Date": None})
    plt.close(figure)


def render_readme(path, config, summary):
    rival = config.get("rival", "dinit")
    rival_label = RIVAL_LABELS[rival]
    interrupted = summary.get("interrupted_attempts", 0)
    excluded = summary.get("excluded_attempts", 0)
    notes = []
    if interrupted:
        count = "one" if interrupted == 1 else str(interrupted)
        noun = "trace" if interrupted == 1 else "traces"
        verb = "was" if interrupted == 1 else "were"
        notes.append(f"{count} interrupted VM {noun} {verb} archived and excluded from the valid sample count")
    if excluded:
        count = "one" if excluded == 1 else str(excluded)
        noun = "sample" if excluded == 1 else "samples"
        verb = "was" if excluded == 1 else "were"
        notes.append(f"{count} earlier {noun} {verb} archived and excluded before pair replacement")
    artifact_note = f" It also records that {', and '.join(notes)}." if notes else ""
    outcome = readiness_outcome(summary, rival)
    systemd_arg = f" --systemd-image {config['systemd_image']}" if rival == "systemd" else ""

    fixture_description = (
        "It uses a Rynit Artix root and a separate systemd Arch root with byte-identical Artix kernel and initramfs files. "
        "The separate userspaces are an unavoidable distribution difference and are disclosed in the configuration. "
        if rival == "systemd" else
        "It uses one Artix image, kernel, and initramfs for both managers. "
    )
    lines = [
        f"# Rynit vs {rival_label} headless desktop readiness",
        "",
        f"{outcome}",
        "",
        f"This run completed {summary['complete_pairs']} of {config['requested_pairs']} matched pairs "
        f"with {summary['failures']} failed recorded attempts.{artifact_note} {fixture_description}"
        f"The run uses {config['vcpus']}-vCPU topology, {config['memory_mib']} MiB of guest memory, and the same PAM login and "
        f"headless Labwc/PipeWire/WirePlumber/polkit workload for both supervisors ({rival_label} fixture).",
        "",
        f"| Metric | Rynit median (ms) | {rival_label} median (ms) | Paired {rival_label} − Rynit median (95% bootstrap interval) |",
        "|---|---:|---:|---:|",
    ]
    for metric, label in (("desktop_ready_ms", "QEMU launch to desktop-ready"),
                          ("authenticated_to_desktop_ready_ms", "Authenticated login to desktop-ready")):
        rynit = summary["profiles"]["rynit"][metric]
        rival_profile = summary["profiles"][rival][metric]
        paired = summary["paired_differences"][metric]
        if rynit is None or rival_profile is None or paired is None:
            lines.append(f"| {label} | insufficient valid samples | insufficient valid samples | unavailable |")
            continue
        interval = paired["bootstrap_median_interval_95_ms"]
        interval_text = (
            f"[{interval[0]:.1f}, {interval[1]:.1f}]"
            if interval is not None else
            f"interval omitted (fewer than {MIN_PAIRS_FOR_INTERVAL} pairs)"
        )
        lines.append(
            f"| {label} | {rynit['median']:.1f} | {rival_profile['median']:.1f} | "
            f"{paired['median_difference_ms']:.1f} {interval_text} |"
        )
    lines.extend([
        "",
        f"Negative paired differences favor {rival_label}. Samples alternated order by pair (Rynit first on odd pairs, {rival_label} first on even pairs). The interval is a deterministic percentile bootstrap over paired differences and is omitted below 20 complete pairs. Per-supervisor distributions include n, mean, median, minimum, maximum and sample standard deviation; P95 is reported from 20 samples and P99 from 100 samples.",
        "",
        "## Sampled desktop process group",
        "",
        "| Supervisor | RSS median (KiB) | PSS median (KiB) | Threads median |",
        "|---|---:|---:|---:|",
    ])
    for supervisor in ("rynit", rival):
        profile = summary["profiles"][supervisor]
        rss = profile["desktop_rss_kib"]
        pss = profile["desktop_pss_kib"]
        threads = profile["desktop_threads"]
        if rss is None or pss is None or threads is None:
            lines.append(f"| {supervisor} | insufficient valid samples | insufficient valid samples | unavailable |")
        else:
            lines.append(
                f"| {supervisor} | {rss['median']:.1f} | {pss['median']:.1f} | {threads['median']:.0f} |"
            )
    lines.extend([
        "",
        "This is the sampled user desktop group: per-user Rynit manager, session D-Bus, Labwc, PipeWire, WirePlumber and polkit agent. It excludes system PID 1 and does not represent total guest memory.",
        "",
        "## Scope",
        "",
        "This is a headless software-rendered desktop-readiness test using QEMU/KVM, wlroots Labwc and Pixman. It is not a physical GPU, game, frame-rate, native desktop, or GPU-passthrough benchmark. No GPU gaming test was run. Host page cache was not evicted and may vary between runs.",
        "",
        f"The system readiness markers for {rival_label} and Rynit have different semantics, so the table does not compare those markers as if they were equivalent. Login-to-desktop readiness and QEMU-launch-to-desktop readiness are reported separately.",
        "",
        "## Reproduction",
        "",
        "Run from the Rynit workspace with QEMU/KVM installed:",
        "",
        "```sh",
        f"python3 benchmarks/desktop_supervisor_compare.py --image {config['image']}{systemd_arg} "
        f"--rival {rival} --pairs {config['requested_pairs']} --seed {config['seed']} "
        f"--cpus {config['vcpus']} --memory {config['memory_mib']} --timeout {config['timeout_seconds']}",
        "```",
        "",
        "## Artifacts",
        "",
        "`configuration.json`, the copied image-deployment log when available, `samples.json`, all per-boot JSON records and serial logs, the paired plot, and `checksums.sha256` preserve the full run.",
    ])
    if rival == "s6":
        lines.extend([
            "",
            "The s6 side uses signature-verified Artix `s6-scripts`, `dbus-s6`, and `elogind-s6` definitions under `s6-linux-init`/`s6-rc`. Its native mount primitives, udev, hostname, loopback, D-Bus, elogind, and serial-getty services feed an explicit readiness marker. The separately packaged `mount-filesystems` provider runs `mount -a` after initramfs has mounted root; `tmpfiles-dev` is a recorded no-op because initramfs has populated devtmpfs, and the original script is retained with the fixture. `s6-rc-compile` generates the native `dbus` and `udevd` pipeline bundles from their packaged server and logger services. The network-detection service is excluded from this offline headless workload. This measures the documented fixture rather than an equivalent default service graph.",
        ])
    elif rival == "openrc":
        lines.extend([
            "",
            "The OpenRC side uses signature-verified native Artix OpenRC, D-Bus, and elogind service scripts. Its benchmark-only `root` and `fsck` providers record work already completed by the initramfs; a small hostname hook avoids adding `inetutils` to the image. This is a matched headless desktop scenario, not a claim that the two default service graphs or distribution boots are equivalent.",
        ])
    elif rival == "runit":
        lines.extend([
            "",
            "The runit side uses signature-verified Artix `runit`, `runit-rc`, `dbus-runit`, and `elogind-runit` package files, extracted without registering a competing init-rc provider or running package hooks. It activates the Artix udev, system D-Bus, elogind, and serial-getty services in a dedicated runlevel, then checks their readiness before emitting the system marker. The shared initramfs has already mounted root; this headless fixture is not an equivalent default service graph or distribution boot.",
        ])
    elif rival == "systemd":
        lines.extend([
            "",
            "The Rynit arm boots the Artix fixture and the systemd arm boots the separate Arch fixture; both receive the same byte-identical Artix kernel and initramfs. The systemd side starts `/usr/lib/systemd/systemd`, and the Rynit side starts `/usr/bin/rynit` from the installed `0.1.0-68` Artix package set. Root filesystems differ because systemd is not an Artix-supported init choice. This study remains separate from the same-image Artix Dinit, s6, runit, and OpenRC desktop results.",
        ])
    else:
        lines.extend([
            "",
            "The Dinit test wrapper provisions the disposable login account, then execs Artix `dinit-init` as PID 1. The GRUB default and Dinit recovery entry remain unchanged.",
        ])
    path.write_text("\n".join(lines) + "\n")


def write_manifest(directory):
    entries = []
    for path in sorted(p for p in directory.rglob("*") if p.is_file() and p.name != "checksums.sha256"):
        entries.append(f"{file_sha256(path)}  {path.relative_to(directory)}")
    (directory / "checksums.sha256").write_text("\n".join(entries) + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--image", type=Path, required=True,
                        help="packaged Artix Rynit VM image with desktop fixtures")
    parser.add_argument("--systemd-image", type=Path,
                        help="separate packaged Arch-root systemd image; required only with --rival systemd")
    parser.add_argument("--resume", type=Path,
                        help="resume an incomplete result directory using the same recorded settings")
    parser.add_argument("--rival", choices=RIVALS, default="dinit",
                        help="supervisor compared with Rynit (default: dinit)")
    parser.add_argument("--pairs", type=int, default=30)
    parser.add_argument("--cpus", type=int, default=4)
    parser.add_argument("--memory", type=int, default=4096)
    parser.add_argument("--timeout", type=int, default=120)
    parser.add_argument("--seed", type=int, default=97)
    args = parser.parse_args()
    if args.pairs < 1 or args.cpus < 1 or args.memory < 1024 or args.timeout < 1:
        parser.error("pairs and timeout must be positive; VM needs at least 1 CPU and 1024 MiB")
    if os.environ.get("RYNIT_LAB_ACCEL", "kvm") != "kvm" or not kvm_accessible():
        parser.error("competitive desktop comparisons require accessible KVM; TCG runs are functional-only diagnostics")
    image = args.image.resolve()
    if not image.is_file() or not lab.is_state_child(image):
        parser.error("use a packaged Artix image inside the configured VM state directory on Games2")
    systemd_image = None
    systemd_disks = None
    if args.rival == "systemd":
        if args.systemd_image is None:
            parser.error("--rival systemd requires --systemd-image with an Arch-root desktop fixture")
        systemd_image = args.systemd_image.resolve()
        if not systemd_image.is_file() or not lab.is_state_child(systemd_image):
            parser.error("use a packaged Arch systemd image inside the configured VM state directory on Games2")
        if systemd_image == image:
            parser.error("the systemd root must be a separate Arch image from the Artix Rynit image")
    elif args.systemd_image is not None:
        parser.error("--systemd-image is only valid with --rival systemd")
    supervisors = ("rynit", args.rival)
    rival_label = RIVAL_LABELS[args.rival]
    kernel, initramfs = lab.ensure_boot_files(image)
    disks = image_chain(image)
    if systemd_image is not None:
        systemd_kernel, systemd_initramfs = lab.ensure_boot_files(systemd_image)
        systemd_disks = image_chain(systemd_image)
        if not root_images_have_matched_storage(disks, systemd_disks):
            parser.error("systemd desktop runs require standalone Artix and Arch QCOW2 images with the same virtual disk size")
        if not boot_files_match(kernel, initramfs, systemd_kernel, systemd_initramfs):
            parser.error("the Arch systemd image must use byte-identical kernel and initramfs files from the Artix image")
    qemu_version = subprocess.check_output(
        ["qemu-system-x86_64", "--version"], text=True, env=lab.env()
    ).splitlines()[0]
    rival_setup = {
        "dinit": "test-only wrapper provisions the disposable login account, then execs Artix dinit-init as PID 1; the GRUB recovery entry remains unchanged",
        "openrc": "signature-verified Artix OpenRC, dbus-openrc, and elogind-openrc service scripts with openrc-init as PID 1; benchmark root/fsck providers reflect work already completed by initramfs, and a local hook sets hostname",
        "s6": "Artix s6-linux-init/s6-rc using signature-verified s6-scripts, dbus-s6, and elogind-s6 definitions; mount-filesystems runs mount -a after initramfs root mount, tmpfiles-dev is a recorded no-op for initramfs-populated devtmpfs, and s6-rc generates the native server/logger bundles",
        "systemd": "systemd 262.2-1 on the separate Arch root image; its extracted kernel and initramfs must hash-identically to the Artix Rynit image, and the fixture checks udev, D-Bus, logind, polkit, and explicit headless desktop readiness",
    }[args.rival]
    metadata = {
        "workload": "PAM-authenticated serial login followed by headless Labwc, PipeWire, WirePlumber and polkit readiness",
        "rival": args.rival,
        "supervisors": list(supervisors),
        "requested_pairs": args.pairs,
        "pair_order": f"Rynit first on odd pairs; {rival_label} first on even pairs",
        "vcpus": args.cpus,
        "memory_mib": args.memory,
        "timeout_seconds": args.timeout,
        "seed": args.seed,
        "qemu": qemu_version,
        "machine": "q35,accel=kvm",
        "cpu_model": "host",
        "boot_mode": "direct kernel/initramfs boot; GRUB menu bypassed",
        "host_kernel": platform.release(),
        "host_cpu": next((line.split(":", 1)[1].strip()
                           for line in Path("/proc/cpuinfo").read_text().splitlines()
                           if line.startswith("model name")), None),
        "image": str(image.relative_to(lab.ROOT)),
        "image_chain": disks,
        "systemd_image": str(systemd_image.relative_to(lab.ROOT)) if systemd_image else None,
        "systemd_image_chain": systemd_disks,
        "kernel_sha256": file_sha256(kernel),
        "initramfs_sha256": file_sha256(initramfs),
        "guest_disk": ("separate Artix and Arch QCOW2 roots, with byte-identical Artix kernel/initramfs; VirtIO, cache=none, disposable QEMU overlay per boot"
                       if args.rival == "systemd" else
                       "same Artix QCOW2 image and kernel for both managers; VirtIO, cache=none, disposable QEMU overlay per boot"),
        "guest_userspace": "separate Artix Rynit and Arch systemd root filesystems; the exact difference is disclosed in the report"
        if args.rival == "systemd" else "Artix Linux root filesystem",
        "desktop_ready_metric": "QEMU launch to Wayland-ready marker",
        "authenticated_desktop_metric": "successful serial authentication to Wayland-ready marker",
        "host_cache": "uncontrolled; no host cache eviction",
        "graphics": "headless wlroots/Pixman; no physical GPU, passthrough, game or FPS workload",
        "rival_test_setup": rival_setup,
        "interrupted_attempts": 0,
        "interrupted_serial_traces": [],
        "excluded_attempts": 0,
        "excluded_sample_ids": [],
    }

    if args.resume:
        result_dir = args.resume.resolve()
        runs_root = (lab.ROOT / "benchmarks" / "runs").resolve()
        if not result_dir.is_relative_to(runs_root) or not result_dir.is_dir():
            parser.error("--resume must point to an existing benchmark run directory")
        config_path = result_dir / "configuration.json"
        samples_path = result_dir / "samples.json"
        if not config_path.is_file() or not samples_path.is_file():
            parser.error("resume directory needs configuration.json and samples.json")
        try:
            metadata = json.loads(config_path.read_text())
            rows = json.loads(samples_path.read_text())
        except (OSError, json.JSONDecodeError) as error:
            parser.error(f"cannot read resume artifacts: {error}")
        if not isinstance(rows, list) or any(not isinstance(row, dict) for row in rows):
            parser.error("samples.json must contain a list of sample objects")
        recorded = {
            "rival": args.rival,
            "requested_pairs": args.pairs,
            "vcpus": args.cpus,
            "memory_mib": args.memory,
            "timeout_seconds": args.timeout,
            "seed": args.seed,
        }
        for key, value in recorded.items():
            if metadata.get(key) != value:
                parser.error(f"resume setting mismatch for {key}: expected {metadata.get(key)!r}, got {value!r}")
        if (lab.ROOT / metadata.get("image", "")).resolve() != image:
            parser.error("resume image differs from the image recorded in configuration.json")
        expected_systemd_image = str(systemd_image.relative_to(lab.ROOT)) if systemd_image else None
        if metadata.get("systemd_image") != expected_systemd_image:
            parser.error("resume systemd image differs from the image recorded in configuration.json")
        if metadata.get("supervisors") != list(supervisors):
            parser.error("resume supervisor set differs from configuration.json")
        if metadata.get("image_chain") != disks:
            parser.error("resume image chain changed since the run began")
        if metadata.get("systemd_image_chain") != systemd_disks:
            parser.error("resume systemd image chain changed since the run began")
        if metadata.get("kernel_sha256") != file_sha256(kernel) or metadata.get("initramfs_sha256") != file_sha256(initramfs):
            parser.error("resume kernel or initramfs changed since the run began")
        if metadata.get("qemu") != qemu_version:
            parser.error("resume QEMU version differs from configuration.json")
        if metadata.get("host_kernel") != platform.release():
            parser.error("resume host kernel differs from configuration.json")
        try:
            pending_attempts(rows, args.pairs, args.rival)
        except ValueError as error:
            parser.error(f"invalid existing samples: {error}")
        for pair_id, supervisor, _ in pending_attempts(rows, args.pairs, args.rival):
            stem = f"{pair_id:03d}-{supervisor}"
            json_path = result_dir / f"{stem}.json"
            serial_path = result_dir / f"{stem}.serial"
            if json_path.is_file():
                try:
                    recovered = json.loads(json_path.read_text())
                except (OSError, json.JSONDecodeError) as error:
                    parser.error(f"cannot recover {json_path.name}: {error}")
                order = supervisors if pair_id % 2 else supervisors[::-1]
                recovered.update(pair=pair_id, pair_order=",".join(order), supervisor=supervisor)
                rows.append(recovered)
                samples_path.write_text(json.dumps(rows, indent=2) + "\n")
            elif serial_path.exists():
                archive = serial_path.with_name(f"{stem}.interrupted-{time.time_ns()}.serial")
                serial_path.rename(archive)
                print(f"archived incomplete serial trace: {archive.name}", flush=True)
        interrupted_traces = sorted(result_dir.glob("*.interrupted-*.serial"))
        metadata["interrupted_attempts"] = len(interrupted_traces)
        metadata["interrupted_serial_traces"] = [path.name for path in interrupted_traces]
        config_path.write_text(json.dumps(metadata, indent=2) + "\n")
    else:
        stamp = time.strftime("%Y%m%dT%H%M%SZ", time.gmtime()) + f"-{time.time_ns() % 1_000_000_000:09d}"
        result_dir = lab.ROOT / "benchmarks" / "runs" / f"desktop-supervisors-{stamp}"
        result_dir.mkdir(parents=True)
        deployment_log = lab.STATE / f"{image.stem}-deploy.serial"
        if deployment_log.is_file():
            deployment_copy = result_dir / "image-deploy.serial"
            shutil.copyfile(deployment_log, deployment_copy)
            metadata["image_deploy_log"] = deployment_copy.name
            metadata["image_deploy_log_sha256"] = file_sha256(deployment_copy)
        else:
            metadata["image_deploy_log"] = None
        if systemd_image is not None:
            systemd_fixture_logs = []
            for suffix in ("-provision.serial", "-manifest.serial", "-desktop-systemd-test.serial"):
                artifact = lab.STATE / f"{systemd_image.stem}{suffix}"
                if artifact.is_file():
                    copied = result_dir / f"systemd-fixture{suffix}"
                    shutil.copyfile(artifact, copied)
                    systemd_fixture_logs.append({"name": copied.name, "sha256": file_sha256(copied)})
            metadata["systemd_fixture_logs"] = systemd_fixture_logs
        else:
            metadata["systemd_fixture_logs"] = []
        (result_dir / "configuration.json").write_text(json.dumps(metadata, indent=2) + "\n")
        rows = []
        (result_dir / "samples.json").write_text("[]\n")

    for pair_id, supervisor, order_text in pending_attempts(rows, args.pairs, args.rival):
        stem = f"{pair_id:03d}-{supervisor}"
        serial = result_dir / f"{stem}.serial"
        try:
            supervisor_image, boot_image = supervisor_boot_images(supervisor, image, systemd_image)
            report = lab.run_interactive(
                supervisor_image, args.memory, args.cpus, args.timeout, serial,
                desktop=True, supervisor=supervisor,
                boot_image=boot_image,
            )
        except RuntimeError:
            json_path = serial.with_suffix(".json")
            if not json_path.is_file():
                raise
            report = json.loads(json_path.read_text())
        report.update(pair=pair_id, pair_order=order_text, supervisor=supervisor)
        if "desktop_ready_ms" in report and "interactive_authenticated_ms" in report:
            report["authenticated_to_desktop_ready_ms"] = (
                report["desktop_ready_ms"] - report["interactive_authenticated_ms"]
            )
        if report.get("qemu_status") != 0 and not report.get("error"):
            report["error"] = f"QEMU exited with status {report.get('qemu_status')}"
        rows.append(report)
        serial.with_suffix(".json").write_text(json.dumps(report, indent=2) + "\n")
        (result_dir / "samples.json").write_text(json.dumps(rows, indent=2) + "\n")
        metric = report.get("authenticated_to_desktop_ready_ms")
        value = f"{metric:.1f} ms after login" if metric is not None else "no readiness metric"
        print(f"pair {pair_id}/{args.pairs} {supervisor}: {report.get('error') or value}", flush=True)

    complete = paired_rows(rows, args.pairs, args.rival)
    failures = sum(bool(row.get("error")) or row.get("qemu_status") != 0 for row in rows)
    summary = {
        "attempts": len(rows),
        "requested_attempts": 2 * args.pairs,
        "interrupted_attempts": len(metadata.get("interrupted_serial_traces", [])),
        "excluded_attempts": metadata.get("excluded_attempts", 0),
        "excluded_sample_ids": metadata.get("excluded_sample_ids", []),
        "failures": failures,
        "complete_pairs": len(complete),
        "profiles": {
            supervisor: {
                metric: describe([
                    row[metric] for row in rows
                    if row.get("supervisor") == supervisor and not row.get("error")
                    and row.get("qemu_status") == 0 and metric in row
                ])
                for metric in (*METRICS, "desktop_manager_ready_ms", "desktop_pss_kib", "desktop_rss_kib", "desktop_threads")
            }
            for supervisor in supervisors
        },
        "paired_differences": {
            metric: paired_delta(complete, metric, args.seed, args.rival)
            for metric in METRICS
        },
        "interpretation": "headless software-rendered desktop-readiness comparison only; no GPU, game or FPS claim",
    }
    (result_dir / "summary.json").write_text(json.dumps(summary, indent=2) + "\n")
    if complete:
        write_plot(result_dir / "desktop-supervisors.svg", complete,
                   summary["paired_differences"], args.rival)
    render_readme(result_dir / "README.md", metadata, summary)
    write_manifest(result_dir)
    print(json.dumps(summary, indent=2))
    print(result_dir)
    return 0 if failures == 0 and len(complete) == args.pairs else 1


if __name__ == "__main__":
    sys.exit(main())
