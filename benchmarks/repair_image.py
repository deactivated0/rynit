#!/usr/bin/env python3
"""Check and repair an Artix benchmark image from an isolated helper VM."""

import argparse
from pathlib import Path
import re
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "vm"))
import lab  # noqa: E402


E2FSCK_EXIT = re.compile(rb"RYNIT_E2FSCK_EXIT=([0-9]+)")


def e2fsck_exit_code(serial):
    """Return the single standard e2fsck success/repair status in a guest log."""
    codes = []
    for line in serial.splitlines():
        line = line.strip()
        if line.startswith(b"RYNIT_E2FSCK_EXIT="):
            match = E2FSCK_EXIT.fullmatch(line)
            if match is None:
                raise ValueError("malformed e2fsck exit marker")
            codes.append(match.group(1))
    if len(codes) != 1:
        raise ValueError("expected exactly one e2fsck exit marker")
    code = int(codes[0])
    if code not in (0, 1):
        raise ValueError(f"e2fsck returned failure status {code}")
    return code


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=Path, help="Artix benchmark disk to check")
    parser.add_argument("--helper", type=Path,
                        default=lab.STATE / "artix.compare-dinit-r31-flat.qcow2",
                        help="clean Artix helper image containing e2fsprogs")
    parser.add_argument("--memory", type=int, default=2048, help="helper VM memory in MiB")
    parser.add_argument("--cpus", type=int, default=2, help="helper VM vCPUs")
    parser.add_argument("--timeout", type=int, default=240, help="repair VM timeout in seconds")
    options = parser.parse_args()

    if lab.os.geteuid() == 0:
        parser.error("run the repair VM as an unprivileged host user")
    if min(options.memory, options.cpus, options.timeout) < 1:
        parser.error("memory, CPUs and timeout must be positive")
    image = options.image.resolve()
    helper = options.helper.resolve()
    if not image.is_file() or not helper.is_file():
        parser.error("both the target and helper images must exist")
    if not lab.is_state_child(image) or not lab.is_state_child(helper):
        parser.error("both images must be direct children of vm/state")
    if image == helper:
        parser.error("the helper image cannot also be the repair target")

    args = lab.qemu(helper, options.memory, options.cpus, snapshot=True)
    args += ["-device", "virtio-scsi-pci,id=repair-scsi",
             "-drive", f"if=none,format=qcow2,file={image},cache=none,id=repair-disk",
             "-device", "scsi-hd,drive=repair-disk"]
    kernel, initramfs = lab.ensure_boot_files(helper)
    args += ["-kernel", str(kernel), "-initrd", str(initramfs),
             "-append", "root=/dev/vda1 rw console=ttyS0,115200n8 panic=1 init=/bin/bash"]
    command = (
        "set -x; "
        "test \"$(blkid -s LABEL -o value /dev/vda1)\" = RYNIT_ARTIX || exit 10; "
        "test \"$(blkid -s LABEL -o value /dev/sda1)\" = RYNIT_ARTIX || exit 11; "
        "if grep -q '^/dev/sda1 ' /proc/mounts; then exit 12; fi; "
        "e2fsck -f -y /dev/sda1; rc=$?; "
        "echo RYNIT_E2FSCK_EXIT=$rc; test $rc -le 1 || exit 13; "
        "sync; echo RYNIT_E2FSCK_DONE"
    )
    log = lab.STATE / f"{image.stem}-e2fsck.serial"
    report = lab.supervise(args, log, options.timeout, inject=command,
                           success="RYNIT_E2FSCK_DONE",
                           stop_at=lambda times: "success_ms" in times)
    trace = log.read_bytes()
    try:
        fsck_exit = e2fsck_exit_code(trace)
    except ValueError as error:
        raise RuntimeError(f"guest filesystem check failed: {error}; inspect {log}") from error
    if report.get("error") or report.get("qemu_status") not in (0, -15):
        raise RuntimeError(f"guest filesystem check failed; inspect {log}")
    lab.run(["qemu-img", "check", str(image)])
    report["e2fsck_exit"] = fsck_exit
    print(report)
    print(f"Guest filesystem check passed. Serial evidence: {log.relative_to(lab.ROOT)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
