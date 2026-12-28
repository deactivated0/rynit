#!/usr/bin/env python3
"""Check ambient capability inheritance and explicit clearing in Artix TCG.

This is a privilege-boundary functional probe. It does not benchmark boot or
game performance and does not attach a GPU.
"""

import argparse
import os
from pathlib import Path
import shutil
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "vm"))
import lab


GUEST_SETUP = r"""#!/usr/bin/bash
set -Eeuo pipefail
trap 'echo RYNIT_AMBIENT_PROBE_SETUP_FAILED line=$LINENO >/dev/ttyS0' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
seed=/run/goal-seed
install -d /usr/lib/rynit /etc/rynit/system
install -m755 "$seed/rynit" "$seed/rynctl" /usr/bin/
install -m755 "$seed/ambient-probe-init" "$seed/ambient-check.sh" \
    "$seed/ambient-finalize.sh" /usr/lib/rynit/
install -m644 "$seed/"*.service "$seed/"*.target /etc/rynit/system/
/usr/bin/setpriv --inh-caps=+chown --ambient-caps=+chown -- /usr/bin/true
umount "$seed"
sync
echo RYNIT_AMBIENT_PROBE_SETUP_DONE >/dev/ttyS0
exec /usr/lib/initcpio/busybox poweroff -f
"""


GUEST_INIT = r"""#!/usr/bin/bash
set -Eeuo pipefail
trap 'status=$?; echo RYNIT_AMBIENT_PROBE_INIT_FAILED status=$status line=$LINENO >/dev/ttyS0' ERR
mountpoint -q /proc || mount -t proc proc /proc
mountpoint -q /sys || mount -t sysfs sysfs /sys
mountpoint -q /dev || mount -t devtmpfs devtmpfs /dev
mountpoint -q /run || mount -t tmpfs -o mode=755 tmpfs /run
exec /usr/bin/setpriv --inh-caps=+chown --ambient-caps=+chown -- /usr/bin/rynit
"""


def stage(seed_dir: Path, binary_dir: Path) -> None:
    for name in ("rynit", "rynctl"):
        shutil.copy2(binary_dir / name, seed_dir / name)
    (seed_dir / "setup.sh").write_text(GUEST_SETUP)
    (seed_dir / "ambient-probe-init").write_text(GUEST_INIT)
    (seed_dir / "ambient-check.sh").write_text(
        "#!/usr/bin/bash\n"
        "set -Eeuo pipefail\n"
        "name=$1 expected=$2\n"
        "actual=$(awk '$1 == \"CapAmb:\" { print $2 }' /proc/self/status)\n"
        "if [[ $actual != $expected ]]; then\n"
        "  echo RYNIT_AMBIENT_PROBE_FAILED service=$name expected=$expected actual=$actual >/dev/ttyS0\n"
        "  exit 1\n"
        "fi\n"
        "install -d /run/ryn-ambient-probe\n"
        "printf '%s\\n' \"$actual\" >\"/run/ryn-ambient-probe/$name\"\n"
    )
    (seed_dir / "ambient-finalize.sh").write_text(
        "#!/usr/bin/bash\n"
        "set -Eeuo pipefail\n"
        "if [[ ! -r /run/ryn-ambient-probe/inherited || ! -r /run/ryn-ambient-probe/explicit-empty ]]; then\n"
        "  /usr/bin/rynctl show ambient-inherited.service >/dev/ttyS0 2>&1 || true\n"
        "  /usr/bin/rynctl show ambient-explicit-empty.service >/dev/ttyS0 2>&1 || true\n"
        "  echo RYNIT_AMBIENT_PROBE_FAILED missing_result_files >/dev/ttyS0\n"
        "  exit 1\n"
        "fi\n"
        "inherited=$(</run/ryn-ambient-probe/inherited)\n"
        "explicit_empty=$(</run/ryn-ambient-probe/explicit-empty)\n"
        "[[ $inherited == 0000000000000001 && $explicit_empty == 0000000000000000 ]]\n"
        "echo RYNIT_AMBIENT_PROBE_PASS inherited=CapAmb:$inherited explicit_empty=CapAmb:$explicit_empty >/dev/ttyS0\n"
        "echo RYNIT_AMBIENT_PROBE_COMPLETE target=ambient-probe.target >/dev/ttyS0\n"
        "/usr/bin/rynctl poweroff\n"
    )
    (seed_dir / "ambient-probe.target").write_text(
        "[Unit]\nWants=ambient-inherited.service ambient-explicit-empty.service ambient-finalize.service\n"
        "After=ambient-inherited.service ambient-explicit-empty.service ambient-finalize.service\n"
    )
    (seed_dir / "ambient-inherited.service").write_text(
        "[Service]\nType=oneshot\nConsole=yes\nNoNewPrivileges=yes\n"
        "ExecStart=/usr/lib/rynit/ambient-check.sh inherited 0000000000000001\n"
    )
    (seed_dir / "ambient-explicit-empty.service").write_text(
        "[Service]\nType=oneshot\nConsole=yes\nNoNewPrivileges=yes\nAmbientCapabilities=\n"
        "ExecStart=/usr/lib/rynit/ambient-check.sh explicit-empty 0000000000000000\n"
    )
    (seed_dir / "ambient-finalize.service").write_text(
        "[Unit]\nAfter=ambient-inherited.service ambient-explicit-empty.service\n"
        "[Service]\nType=oneshot\nConsole=yes\nExecStart=/usr/lib/rynit/ambient-finalize.sh\n"
    )
    for name in ("setup.sh", "ambient-probe-init", "ambient-check.sh", "ambient-finalize.sh"):
        (seed_dir / name).chmod(0o755)


def offline_qemu(image: Path, *, seed: Path | None = None) -> list[str]:
    command = lab.qemu(image, 4096, 4, seed=seed)
    index = command.index("-netdev")
    del command[index:index + 4]
    return command


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", type=Path, required=True)
    parser.add_argument("--bin-dir", type=Path, required=True)
    options = parser.parse_args()
    if os.geteuid() == 0:
        parser.error("run the Artix lab as an unprivileged user")
    base = lab.require_qemu_image_chain(options.base)
    binary_dir = lab.require_vm_storage_path(options.bin_dir, "Rynit binaries")
    run_dir = Path(lab.scratch_storage(1024**3)) / (
        f"ambient-capability-probe-{time.strftime('%Y%m%dT%H%M%SZ', time.gmtime())}-{os.getpid()}"
    )
    run_dir.mkdir(mode=0o700)
    overlay = run_dir / "overlay.qcow2"
    lab.run(["qemu-img", "create", "-f", "qcow2", "-F", "qcow2", "-b", str(base), str(overlay)])
    seed_dir = lab.vm_temp_dir() / f"ambient-probe-seed-{os.getpid()}"
    if seed_dir.exists():
        raise RuntimeError(f"stale seed directory exists: {seed_dir}")
    try:
        seed_dir.mkdir(mode=0o700)
        seed = lab.mkseed(seed_dir, lambda path: stage(path, binary_dir))
        setup_args = lab.guest_kernel(offline_qemu(overlay, seed=seed), "init=/usr/bin/bash", image=base)
        lab.supervise(
            setup_args,
            run_dir / "setup.serial",
            90,
            inject=(
                "mkdir -p /run/goal-seed && "
                "mount -o ro,noload,nodev,nosuid,noexec /dev/vdb /run/goal-seed && "
                "cp /run/goal-seed/setup.sh /run/goal-setup.sh && bash /run/goal-setup.sh"
            ),
            success="RYNIT_AMBIENT_PROBE_SETUP_DONE",
        )
    finally:
        shutil.rmtree(seed_dir, ignore_errors=True)

    args = lab.guest_kernel(
        offline_qemu(overlay),
        "init=/usr/lib/rynit/ambient-probe-init",
        "rynit.target=ambient-probe.target",
        image=base,
    )
    report = lab.supervise(
        args,
        run_dir / "test.serial",
        90,
        success=(
            "RYNIT_AMBIENT_PROBE_COMPLETE target=ambient-probe.target"
        ),
    )
    if not (
        report.get("qemu_status") == 0
        and report["shutdown_forced"] is False
        and report["shutdown_root_read_only"] is True
        and report["managed_mounts_remaining"] == 0
    ):
        raise RuntimeError("ambient capability probe did not shut down cleanly")
    print(f"Ambient capability checks passed; serial and QCOW2 evidence: {run_dir}")


if __name__ == "__main__":
    main()
