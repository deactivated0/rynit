#!/usr/bin/env python3
"""Create and verify a package-free sibling overlay for matched KVM boots."""

import argparse
import json
import os
from pathlib import Path
import re
import sys
import subprocess

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "vm"))
import lab  # noqa: E402


CORE_PACKAGE_LINE = re.compile(
    r"^RYNIT_CORE_PACKAGE (rynit|rynit-tools|rynit-services) (\S+)$"
)


def core_package_versions(serial_text):
    versions = {}
    for line in serial_text.splitlines():
        match = CORE_PACKAGE_LINE.search(line.strip())
        if match:
            name, version = match.groups()
            if name in versions:
                raise ValueError(f"duplicate {name} package version marker")
            versions[name] = version
    expected = {"rynit", "rynit-tools", "rynit-services"}
    if versions.keys() != expected:
        raise ValueError("core package version markers are incomplete")
    return versions


def direct_backing_image(image):
    info = json.loads(
        subprocess.check_output(
            ["qemu-img", "info", "--output=json", str(image)],
            text=True,
            env=lab.env(),
        )
    )
    backing = info.get("full-backing-filename") or info.get("backing-filename")
    if not backing:
        raise RuntimeError("with-gaming image must be a linked QCOW2 overlay")
    path = Path(backing)
    if not path.is_absolute():
        path = image.parent / path
    if not path.is_file():
        raise RuntimeError(f"gaming image backing file is missing: {path}")
    return path.resolve()


def verify_package_state(image, boot_image, *, present, options):
    if present:
        marker = "RYNIT_GAMING_PACKAGE_PRESENT"
        command = (
            "if pacman -Q rynit-gaming; then echo RYNIT_GAMING_PACKAGE_PRESENT; "
            "else echo RYNIT_GAMING_PACKAGE_MISSING; fi; sync; "
            "for package in rynit rynit-tools rynit-services; do "
            "pacman -Q \"$package\" | sed 's/^/RYNIT_CORE_PACKAGE /'; done; "
            "exec /usr/lib/initcpio/busybox poweroff -f"
        )
        suffix = "with"
    else:
        marker = "RYNIT_GAMING_PACKAGE_ABSENT"
        command = (
            "if pacman -Q rynit-gaming >/dev/null 2>&1 || "
            "[[ -e /usr/lib/rynit/rynit-gaming ]]; then "
            "echo RYNIT_GAMING_PACKAGE_STILL_INSTALLED; "
            "else echo RYNIT_GAMING_PACKAGE_ABSENT; fi; sync; "
            "for package in rynit rynit-tools rynit-services; do "
            "pacman -Q \"$package\" | sed 's/^/RYNIT_CORE_PACKAGE /'; done; "
            "exec /usr/lib/initcpio/busybox poweroff -f"
        )
        suffix = "without"
    args = lab.guest_kernel(
        lab.qemu(image, options.memory, options.cpus, snapshot=True),
        "init=/usr/bin/bash",
        image=boot_image,
    )
    log = options.output.with_name(f"{options.output.stem}-verify-{suffix}.serial")
    report = lab.supervise(
        args,
        log,
        options.timeout,
        inject=command,
        success=marker,
    )
    if report.get("qemu_status") != 0:
        raise RuntimeError(f"{suffix}-package verification guest did not power off cleanly")
    report["core_packages"] = core_package_versions(log.read_text(errors="replace"))
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--with-gaming", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--cpus", type=int, default=4)
    parser.add_argument("--memory", type=int, default=4096)
    parser.add_argument("--timeout", type=int, default=180)
    args = parser.parse_args()
    if os.geteuid() == 0:
        parser.error("run the QEMU lab as an unprivileged user")
    if min(args.cpus, args.memory, args.timeout) < 1 or args.memory < 1024:
        parser.error("CPUs and timeout must be positive; memory must be at least 1024 MiB")
    with_gaming = args.with_gaming.expanduser().resolve()
    try:
        output = lab.require_vm_storage_path(
            args.output.expanduser(), "VM disk image"
        )
    except RuntimeError as error:
        parser.error(str(error))
    args.output = output
    if not with_gaming.is_file() or output.exists() or not output.parent.is_dir():
        parser.error("with-gaming image and new output path must exist in an existing directory")
    try:
        parent = direct_backing_image(with_gaming)
    except (OSError, RuntimeError, subprocess.SubprocessError, json.JSONDecodeError) as error:
        parser.error(str(error))

    lab.run(["qemu-img", "create", "-f", "qcow2", "-F", "qcow2", "-b", str(parent), str(output)])
    with_report = verify_package_state(with_gaming, with_gaming, present=True, options=args)
    without_report = verify_package_state(output, with_gaming, present=False, options=args)
    if with_report["core_packages"] != without_report["core_packages"]:
        raise RuntimeError("gaming variants have different core Rynit package versions")
    lab.run(["qemu-img", "check", str(output)])
    print("RYNIT_CORE_PACKAGES_IDENTICAL " + json.dumps(with_report["core_packages"], sort_keys=True))
    print(f"package-free sibling overlay ready: {output}")
    print(f"shared package-free backing image: {parent}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
