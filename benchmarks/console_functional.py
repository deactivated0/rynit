#!/usr/bin/env python3
"""Functional-only TCG checks for the existing matched console init fixture.

This command intentionally writes no timing summary. Its serial traces retain
the markers needed to verify workload readiness and the serial login prompt.
"""

from __future__ import annotations

import hashlib
import json
import os
from pathlib import Path
import platform
import random
import secrets
import subprocess
import sys
import time

import compare
import lab
from compare_fixture import WORKLOAD


SYSTEMS = ("rynit", "dinit", "openrc", "runit", "s6", "systemd")
NOT_INTEGRATED = {
    "sysvinit": "No SysVinit service adapter in vm/compare_fixture.py or vm/guest-compare-init.sh.",
    "busybox-init": "No BusyBox init service adapter in vm/compare_fixture.py or vm/guest-compare-init.sh.",
    "gnu-shepherd": "No GNU Shepherd service adapter in vm/compare_fixture.py or vm/guest-compare-init.sh.",
    "finit": "No Finit service adapter in vm/compare_fixture.py or vm/guest-compare-init.sh.",
}
TIMEOUT_SECONDS = 45
MEMORY_MIB = 4096
VCPUS = 4


def sha256(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def pinned_file(path: Path) -> dict:
    return {
        "path": lab.report_path(path),
        "size_bytes": path.stat().st_size,
        "sha256": sha256(path),
    }


def run_one(system: str, image: Path, run_dir: Path) -> dict:
    serial = run_dir / f"{system}.serial"
    extra = f"rynit.compare={system} rynit.target=compare.target"
    if system == "systemd":
        extra += f" {compare.HEADLESS_CONSOLE}"
    command = lab.qemu(image, MEMORY_MIB, VCPUS, snapshot=True)
    args = lab.guest_kernel(
        command,
        "init=/usr/lib/rynit/guest-compare-init.sh",
        extra,
        image=image,
        root_label="RYNIT_ARCH" if system == "systemd" else "RYNIT_ARTIX",
    )

    def ready_and_login(times: dict) -> bool:
        if "console_login_ms" not in times:
            return False
        try:
            text = lab.ANSI.sub(b"", serial.read_bytes()).decode(errors="replace")
        except OSError:
            return False
        return any(
            (record := compare.READY.fullmatch(line.strip())) is not None
            and record.group(1) == system
            for line in text.splitlines()
        )

    try:
        report = lab.supervise(args, serial, TIMEOUT_SECONDS, stop_at=ready_and_login)
        text = lab.ANSI.sub(b"", serial.read_bytes())
        compare.read_ready(text, system)
        ready = True
        login = "console_login_ms" in report
        reason = None if login else "serial login marker missing before fixed timeout"
    except (OSError, RuntimeError, ValueError, KeyError) as error:
        ready = False
        login = False
        reason = str(error)
        if serial.is_file():
            text = lab.ANSI.sub(b"", serial.read_bytes()).decode(errors="replace")
            failure = next(
                (line.strip() for line in text.splitlines() if "RYNIT_COMPARE_TEST_FAILED" in line),
                None,
            )
            if failure:
                reason = failure
    finally:
        # supervise writes an intermediate JSON with elapsed timestamps. TCG
        # artifacts must remain functional-only, so retain the serial trace
        # and discard that timing record.
        serial.with_suffix(".json").unlink(missing_ok=True)
    return {
        "system": system,
        "distribution": "Arch Linux" if system == "systemd" else "Artix Linux",
        "status": "pass" if ready and login else "fail",
        "workload_ready_marker_verified": ready,
        "serial_login_marker_verified": login,
        "failure_reason": reason,
        "serial_trace": serial.name,
        "timings_retained": False,
    }


def main() -> int:
    from argparse import ArgumentParser

    parser = ArgumentParser(description=__doc__)
    parser.add_argument(
        "--image", action="append", required=True, metavar="SYSTEM=PATH",
        help="repeat for each selected system; use its service-integrated guest image",
    )
    parser.add_argument(
        "--init-version", action="append", default=[], metavar="SYSTEM=VERSION",
        help="repeat for selected systems to pin the version shown by the guest package record",
    )
    parser.add_argument("--systems", nargs="+", choices=SYSTEMS, default=list(SYSTEMS))
    args = parser.parse_args()
    if os.environ.get("RYNIT_LAB_ACCEL") != "tcg":
        parser.error("functional-only checks require RYNIT_LAB_ACCEL=tcg")
    if os.geteuid() == 0:
        parser.error("run the QEMU lab as an unprivileged user")

    image_arguments = {}
    for item in args.image:
        system, separator, path = item.partition("=")
        if not separator or system not in SYSTEMS or not path:
            parser.error(f"invalid --image value {item!r}; expected SYSTEM=PATH")
        if system in image_arguments:
            parser.error(f"duplicate image provided for {system}")
        image_arguments[system] = Path(path).resolve()
    missing = sorted(set(args.systems) - set(image_arguments))
    if missing:
        parser.error("missing --image for selected systems: " + ", ".join(missing))
    images = {system: image_arguments[system] for system in args.systems}
    version_arguments = {}
    for item in args.init_version:
        system, separator, version = item.partition("=")
        if not separator or system not in SYSTEMS or not version:
            parser.error(f"invalid --init-version value {item!r}; expected SYSTEM=VERSION")
        if system in version_arguments:
            parser.error(f"duplicate init version provided for {system}")
        version_arguments[system] = version
    for system, image in images.items():
        if not image.is_file() or not lab.is_state_child(image):
            parser.error(f"{system} image must exist inside the configured Games2 VM state: {image}")

    order = list(args.systems)
    random.SystemRandom().shuffle(order)
    run_root = lab.benchmark_runs_root()
    run_dir = run_root / (
        "console-functional-" + time.strftime("%Y%m%dT%H%M%SZ", time.gmtime()) + "-" + secrets.token_hex(4)
    )
    run_dir.mkdir(mode=0o700)
    kernel_files = {}
    image_files = {system: pinned_file(image) for system, image in images.items()}
    for system, image in images.items():
        kernel, initramfs = lab.ensure_boot_files(image)
        kernel_files[system] = {"kernel": pinned_file(kernel), "initramfs": pinned_file(initramfs)}

    qemu_version = subprocess.check_output(
        ["qemu-system-x86_64", "--version"], text=True, env=lab.env()
    ).splitlines()[0]
    kvm_access = os.access("/dev/kvm", os.R_OK | os.W_OK)
    host_os = {}
    if Path("/etc/os-release").is_file():
        for line in Path("/etc/os-release").read_text().splitlines():
            key, separator, value = line.partition("=")
            if separator:
                host_os[key] = value.strip('"')
    host_memory_kib = next(
        (int(line.split()[1]) for line in Path("/proc/meminfo").read_text().splitlines()
         if line.startswith("MemTotal:")),
        None,
    )
    configuration = {
        "mode": "functional-only",
        "accelerator": "tcg",
        "performance_measurements": (
            "blocked: account cannot read/write /dev/kvm"
            if not kvm_access else "not attempted by this functional-only command"
        ),
        "qemu_version": qemu_version,
        "host_distribution": host_os.get("PRETTY_NAME"),
        "host_kernel": platform.release(),
        "host_cpu": next(
            (line.split(":", 1)[1].strip() for line in Path("/proc/cpuinfo").read_text().splitlines()
             if line.startswith("model name")),
            None,
        ),
        "host_memory_kib": host_memory_kib,
        "kvm_read_write_access": kvm_access,
        "guest_vcpus": VCPUS,
        "guest_memory_mib": MEMORY_MIB,
        "qemu_machine": "q35",
        "qemu_cpu_model": "max (TCG)",
        "qemu_disk": "VirtIO QCOW2, cache=none, disposable snapshot",
        "qemu_network": "VirtIO user-mode networking",
        "display_and_audio": "none",
        "fixed_timeout_seconds": TIMEOUT_SECONDS,
        "randomized_order": order,
        "init_system_versions": {
            system: version_arguments.get(system, "not supplied; image SHA-256 pins the fixture bytes")
            for system in args.systems
        },
        "images": image_files,
        "kernel_and_initramfs": kernel_files,
        "boot_method": "direct kernel/initramfs; serial ttyS0; shared compare init bootstrap",
        "boot_arguments": {
            system: (
                f"root=LABEL={'RYNIT_ARCH' if system == 'systemd' else 'RYNIT_ARTIX'} "
                "rw console=ttyS0,115200n8 panic=1 "
                "init=/usr/lib/rynit/guest-compare-init.sh "
                f"rynit.compare={system} rynit.target=compare.target"
                + (f" {compare.HEADLESS_CONSOLE}" if system == "systemd" else "")
            )
            for system in args.systems
        },
        "workload": {
            name: {"type": kind, "command": command, "dependencies": list(dependencies)}
            for name, (kind, command, dependencies) in WORKLOAD.items()
        },
        "not_integrated": NOT_INTEGRATED,
        "timing_policy": "Do not interpret TCG timestamps as performance measurements.",
    }
    (run_dir / "configuration.json").write_text(json.dumps(configuration, indent=2) + "\n")

    results = []
    for system in order:
        result = run_one(system, images[system], run_dir)
        results.append(result)
        print(f"{system}: {result['status']}", flush=True)
    result_document = {
        "mode": "functional-only",
        "performance_measurements": (
            "blocked: no KVM access" if not kvm_access else "not attempted"
        ),
        "results": results,
        "not_integrated": NOT_INTEGRATED,
    }
    (run_dir / "functional.json").write_text(json.dumps(result_document, indent=2) + "\n")
    print(f"functional artifacts: {run_dir}")
    return 1 if any(result["status"] != "pass" for result in results) else 0


if __name__ == "__main__":
    raise SystemExit(main())
