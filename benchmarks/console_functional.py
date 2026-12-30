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
import re

import compare
import lab
from compare_fixture import WORKLOAD


SYSTEMS = ("rynit", "dinit", "openrc", "runit", "s6", "systemd", "busybox", "sysvinit", "shepherd", "finit")
NOT_INTEGRATED = {
    "sysvinit": "Pinned source built without producing its expected init executable; see the source-build attempts in the scope report.",
    "busybox-init": "No BusyBox init guest image was supplied to this functional run.",
    "gnu-shepherd": "No GNU Shepherd fixture image was supplied to this functional run.",
}
TIMEOUT_SECONDS = 45
MEMORY_MIB = 4096
VCPUS = 4
BUSYBOX_PID1_READY = "RYNIT_BUSYBOX_PID1_READY"
BUSYBOX_READY = "RYNIT_BUSYBOX_READY workers=a,b,c getty=started"
SYSVINIT_PID1_READY = "RYNIT_SYSVINIT_PID1_READY"
SYSVINIT_READY = "RYNIT_SYSVINIT_READY workers=a,b,c getty=started"
SHEPHERD_PID1_READY = "RYNIT_SHEPHERD_PID1_READY"
SHEPHERD_READY = "RYNIT_SHEPHERD_READY workers=a,b,c getty=started"
FINIT_PID1_READY = "RYNIT_FINIT_PID1_READY"
MILESTONE_MARKER = re.compile(
    r"^RYNIT_COMPARE_(PID1_READY|SERVICE_READY) manager=(rynit|dinit|s6|openrc|runit|systemd|finit|busybox|sysvinit|shepherd) boottime_ns=([1-9][0-9]*)$"
)
BUSYBOX_WORKLOAD_ADAPTER = {
    "init_model": "BusyBox init reading /etc/inittab through /usr/local/sbin/init",
    "sysinit": "mount -a, BusyBox hostname -F /etc/hostname, and ip link set lo up run sequentially",
    "workers": {
        "a": "respawn worker signals through the a-to-c and readiness FIFOs",
        "b": "respawn worker signals through the b-to-c and readiness FIFOs",
        "c": "respawn worker blocks on both a-to-c and b-to-c before signaling readiness",
    },
    "getty": "inittab respawn action launches util-linux agetty on ttyS0",
    "readiness": "a blocking FIFO watcher waits for a, b, c, and getty before printing the service-ready marker",
    "differences": [
        "BusyBox init has no native dependency graph or service notification protocol; shell scripts and FIFOs provide those edges and readiness signals.",
        "Mount, hostname, and loopback setup run serially from one inittab sysinit action.",
    ],
}
SYSVINIT_WORKLOAD_ADAPTER = {
    "init_model": "SysVinit 3.18 reading /etc/inittab as PID 1",
    "sysinit": "mount -a, hostname setup through procfs, and ip link set lo up run sequentially",
    "workers": {
        "a": "respawn worker signals through the a-to-c and readiness FIFOs",
        "b": "respawn worker signals through the b-to-c and readiness FIFOs",
        "c": "respawn worker blocks on both a-to-c and b-to-c before signaling readiness",
    },
    "getty": "inittab respawn action launches util-linux agetty on ttyS0",
    "readiness": "a blocking FIFO watcher waits for a, b, c, and getty before printing the service-ready marker",
    "differences": [
        "SysVinit has no native dependency graph or service notification protocol; inittab actions and shell scripts with FIFOs provide those edges and readiness signals.",
        "Mount, hostname, and loopback setup run serially from one sysinit action.",
    ],
}
SHEPHERD_WORKLOAD_ADAPTER = {
    "init_model": "GNU Shepherd 1.0.9 as PID 1",
    "workload": "native Shepherd service requirements, synchronous one-shot constructors, forkexec-supervised long-running workers, FIFO readiness, and serial agetty",
    "differences": [
        "The service graph is expressed as a Scheme program and dependencies use Shepherd service requirements.",
        "The common /run fixture and readiness FIFOs are prepared by an execing PID 1 bootstrap before Shepherd starts.",
    ],
}
FINIT_WORKLOAD_ADAPTER = {
    "init_model": "Finit 4.17 as PID 1",
    "workload": "native Finit service conditions, systemd notification readiness, a bootstrap setup task, and serial agetty",
    "differences": [
        "Finit uses its native service-ready conditions to gate worker c and the final readiness task.",
        "A small wrapper sends Finit READY=1 for the serial getty immediately before execing util-linux agetty.",
        "Mount, hostname, and loopback setup run sequentially in the Finit bootstrap runlevel.",
    ],
}


def workload_adapters(systems) -> dict:
    adapters = {
        "busybox": BUSYBOX_WORKLOAD_ADAPTER,
        "sysvinit": SYSVINIT_WORKLOAD_ADAPTER,
        "shepherd": SHEPHERD_WORKLOAD_ADAPTER,
        "finit": FINIT_WORKLOAD_ADAPTER,
    }
    return {system: adapters[system] for system in systems if system in adapters}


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


def parse_milestones(diagnostic_text: str, system: str) -> dict:
    markers = {}
    ready_records = []
    for line in diagnostic_text.splitlines():
        line = line.strip()
        if match := MILESTONE_MARKER.fullmatch(line):
            milestone, manager, boot_ns = match.groups()
            if manager != system or milestone in markers:
                raise ValueError("readiness markers have a wrong manager or duplicate milestone")
            markers[milestone] = int(boot_ns)
        if match := compare.READY.fullmatch(line):
            if match.group(1) == system:
                ready_records.append(match)
    if "PID1_READY" not in markers:
        raise ValueError("missing unique PID 1 dispatch-ready marker")
    if system in ("busybox", "sysvinit", "shepherd"):
        if "SERVICE_READY" not in markers or ready_records:
            raise ValueError("missing unique essential-service-ready marker")
        service_ready_ns = markers["SERVICE_READY"]
    else:
        if len(ready_records) != 1 or "SERVICE_READY" in markers:
            raise ValueError("missing or duplicate essential-service-ready record")
        service_ready_ns = int(ready_records[0].group(3))
    if service_ready_ns < markers["PID1_READY"]:
        raise ValueError("service readiness preceded PID 1 dispatch readiness")
    return {
        "pid1_ready_guest_boottime_ms": markers["PID1_READY"] / 1_000_000,
        "essential_service_ready_guest_boottime_ms": service_ready_ns / 1_000_000,
    }


def check_finit_tmpfiles_output(serial_text: str) -> None:
    """Reject Finit boots where its limited tmpfiles parser reports a failure."""
    failure = next(
        (line.strip() for line in serial_text.splitlines() if line.strip().startswith("tmpfiles:")),
        None,
    )
    if failure is not None:
        raise RuntimeError(f"Finit tmpfiles setup failed: {failure}")


def pid1_to_login_prompt_host_ms(report: dict, system: str) -> float:
    """Measure dispatch-marker-to-login-prompt on the same host monotonic clock."""
    if report.get("pid1_dispatch_marker_count") != 1:
        raise ValueError("missing or duplicate PID 1 dispatch marker on the primary serial stream")
    if report.get("pid1_dispatch_manager") != system:
        raise ValueError("PID 1 dispatch marker has the wrong manager")
    started = report.get("pid1_dispatch_host_ms")
    finished = report.get("console_login_ms")
    if not isinstance(started, (int, float)) or not isinstance(finished, (int, float)):
        raise ValueError("PID 1-to-login host timestamps are missing")
    if finished < started:
        raise ValueError("login prompt preceded the PID 1 dispatch marker")
    return finished - started


def boot_parameters(system: str) -> tuple[str, str, str]:
    extra = f"rynit.compare={system} rynit.target=compare.target"
    init = "init=/usr/lib/rynit/guest-compare-init.sh"
    root_label = "RYNIT_ARCH" if system == "systemd" else "RYNIT_ARTIX"
    if system == "systemd":
        extra += f" {compare.HEADLESS_CONSOLE}"
    elif system == "busybox":
        extra = ""
        init = "init=/usr/local/sbin/init"
        root_label = "RYNIT_ARCH"
    elif system == "sysvinit":
        extra = ""
        init = "init=/usr/lib/rynit/sysvinit/init"
        root_label = "RYNIT_ARCH"
    elif system == "shepherd":
        extra = ""
        init = "init=/usr/lib/rynit/guest-compare-shepherd-init.sh"
        root_label = "RYNIT_ARCH"
    elif system == "finit":
        root_label = "RYNIT_ARCH"
    return init, extra, root_label


def run_one(
    system: str,
    image: Path,
    run_dir: Path,
    *,
    retain_timings=False,
    timeout=TIMEOUT_SECONDS,
    memory=MEMORY_MIB,
    cpus=VCPUS,
) -> dict:
    serial = run_dir / f"{system}.serial"
    diagnostics = run_dir / f"{system}.diagnostics"
    init, extra, root_label = boot_parameters(system)
    command = lab.qemu(image, memory, cpus, snapshot=True)
    command += ["-serial", f"file:{diagnostics}"]
    args = lab.guest_kernel(
        command,
        init,
        extra,
        image=image,
        root_label=root_label,
    )

    def ready_and_login(times: dict) -> bool:
        if "console_login_ms" not in times:
            return False
        try:
            text = lab.ANSI.sub(b"", serial.read_bytes()).decode(errors="replace")
            diagnostic_text = lab.ANSI.sub(b"", diagnostics.read_bytes()).decode(errors="replace")
        except OSError:
            return False
        try:
            parse_milestones(diagnostic_text, system)
        except ValueError:
            return False
        lines = [line.strip() for line in text.splitlines()]
        if system == "busybox":
            return BUSYBOX_READY in lines and BUSYBOX_PID1_READY in lines
        if system == "sysvinit":
            return SYSVINIT_READY in lines and SYSVINIT_PID1_READY in lines
        if system == "shepherd":
            return SHEPHERD_READY in lines and SHEPHERD_PID1_READY in lines
        if system == "finit":
            return FINIT_PID1_READY in lines
        return True

    pid1_ready = False
    report = {}
    milestone_times = None
    try:
        report = lab.supervise(args, serial, timeout, stop_at=ready_and_login)
        text = lab.ANSI.sub(b"", serial.read_bytes())
        diagnostic_text = lab.ANSI.sub(b"", diagnostics.read_bytes())
        milestone_times = parse_milestones(diagnostic_text.decode(errors="replace"), system)
        pid1_ready = True
        if system == "busybox":
            lines = [line.strip() for line in text.decode(errors="replace").splitlines()]
            ready = lines.count(BUSYBOX_READY) == 1
            if not ready:
                raise RuntimeError("BusyBox service readiness marker was missing or duplicated")
        elif system == "sysvinit":
            lines = [line.strip() for line in text.decode(errors="replace").splitlines()]
            ready = lines.count(SYSVINIT_READY) == 1
            if not ready:
                raise RuntimeError("SysVinit service readiness marker was missing or duplicated")
        elif system == "shepherd":
            lines = [line.strip() for line in text.decode(errors="replace").splitlines()]
            ready = lines.count(SHEPHERD_READY) == 1
            if not ready:
                raise RuntimeError("GNU Shepherd service readiness marker was missing or duplicated")
        elif system == "finit":
            serial_text = text.decode(errors="replace")
            check_finit_tmpfiles_output(serial_text)
            lines = [line.strip() for line in serial_text.splitlines()]
            if lines.count(FINIT_PID1_READY) != 1:
                raise RuntimeError("Finit PID 1 marker was missing or duplicated")
            compare.read_ready(diagnostic_text, system)
            ready = True
        else:
            compare.read_ready(diagnostic_text, system)
            ready = True
        login = "console_login_ms" in report
        reason = None if login else "serial login marker missing before fixed timeout"
    except (OSError, RuntimeError, ValueError, KeyError) as error:
        ready = False
        login = False
        reason = str(error)
        if serial.is_file():
            text = lab.ANSI.sub(b"", serial.read_bytes()).decode(errors="replace")
            diagnostic_text = (
                lab.ANSI.sub(b"", diagnostics.read_bytes()).decode(errors="replace")
                if diagnostics.is_file() else ""
            )
            failure = next(
                (line.strip() for line in text.splitlines() if "RYNIT_COMPARE_TEST_FAILED" in line),
                next((line.strip() for line in diagnostic_text.splitlines()
                      if "RYNIT_COMPARE_TEST_FAILED" in line), None),
            )
            if failure:
                reason = failure
    finally:
        if not retain_timings:
            serial.with_suffix(".json").unlink(missing_ok=True)
    result = {
        "system": system,
        "distribution": "Arch Linux" if system in ("systemd", "busybox", "sysvinit", "shepherd", "finit") else "Artix Linux",
        "status": "pass" if ready and login else "fail",
        "workload_ready_marker_verified": ready,
        "pid1_ready_marker_verified": pid1_ready,
        "serial_login_marker_verified": login,
        "failure_reason": reason,
        "serial_trace": serial.name,
        "diagnostics_trace": diagnostics.name,
        "timings_retained": bool(retain_timings and milestone_times and login),
    }
    if retain_timings and milestone_times and login:
        result["timings"] = {
            **milestone_times,
            "pid1_to_login_prompt_host_ms": pid1_to_login_prompt_host_ms(report, system),
            "qemu_launch_to_serial_tty_login_ms": report["console_login_ms"],
            "clock_sources": {
                "pid1_and_services": "guest CLOCK_BOOTTIME since guest kernel boot",
                "pid1_to_login_prompt": "host monotonic interval from primary-serial PID 1 marker to login prompt",
                "serial_login": "host monotonic time since QEMU launch",
            },
        }
    return result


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
        "serial_capture": {
            "ttyS0": "primary console: kernel output, PID 1 marker when provided, and login prompt",
            "ttyS1": "diagnostic console: shared essential-service readiness marker",
        },
        "fixed_timeout_seconds": TIMEOUT_SECONDS,
        "randomized_order": order,
        "init_system_versions": {
            system: version_arguments.get(system, "not supplied; image SHA-256 pins the fixture bytes")
            for system in args.systems
        },
        "images": image_files,
        "kernel_and_initramfs": kernel_files,
        "boot_method": {
            system: (
                "direct kernel/initramfs; serial ttyS0; BusyBox init applet"
                if system == "busybox"
                else "direct kernel/initramfs; serial ttyS0; SysVinit 3.18"
                if system == "sysvinit"
                else "direct kernel/initramfs; serial ttyS0; GNU Shepherd 1.0.9 PID 1 after execing fixture bootstrap"
                if system == "shepherd"
                else "direct kernel/initramfs; serial ttyS0; Finit 4.17 PID 1 after shared fixture bootstrap"
                if system == "finit"
                else "direct kernel/initramfs; serial ttyS0; shared compare init bootstrap"
            )
            for system in args.systems
        },
        "boot_arguments": {
            system: (
                f"root=LABEL={'RYNIT_ARCH' if system in ('systemd', 'busybox', 'sysvinit', 'shepherd', 'finit') else 'RYNIT_ARTIX'} "
                "rw console=ttyS0,115200n8 panic=1 "
                + (
                    "init=/usr/local/sbin/init"
                    if system == "busybox"
                    else "init=/usr/lib/rynit/sysvinit/init"
                    if system == "sysvinit"
                    else "init=/usr/lib/rynit/guest-compare-shepherd-init.sh"
                    if system == "shepherd"
                    else "init=/usr/lib/rynit/guest-compare-init.sh "
                    f"rynit.compare={system} rynit.target=compare.target"
                )
                + (f" {compare.HEADLESS_CONSOLE}" if system == "systemd" else "")
            )
            for system in args.systems
        },
        "workload": {
            name: {"type": kind, "command": command, "dependencies": list(dependencies)}
            for name, (kind, command, dependencies) in WORKLOAD.items()
        },
        "workload_adapter": workload_adapters(args.systems),
        "not_integrated": {
            key: value for key, value in NOT_INTEGRATED.items()
            if not (
                (key == "busybox-init" and "busybox" in args.systems)
                or (key == "sysvinit" and "sysvinit" in args.systems)
                or (key == "gnu-shepherd" and "shepherd" in args.systems)
                or (key == "finit" and "finit" in args.systems)
            )
        },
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
        "not_integrated": {
            key: value for key, value in NOT_INTEGRATED.items()
            if not (
                (key == "busybox-init" and "busybox" in args.systems)
                or (key == "sysvinit" and "sysvinit" in args.systems)
                or (key == "gnu-shepherd" and "shepherd" in args.systems)
                or (key == "finit" and "finit" in args.systems)
            )
        },
    }
    (run_dir / "functional.json").write_text(json.dumps(result_document, indent=2) + "\n")
    print(f"functional artifacts: {run_dir}")
    return 1 if any(result["status"] != "pass" for result in results) else 0


if __name__ == "__main__":
    raise SystemExit(main())
