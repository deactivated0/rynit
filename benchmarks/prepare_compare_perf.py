#!/usr/bin/env python3
"""Prepare a linked Artix comparison image with guest perf installed."""

import argparse
import hashlib
from pathlib import Path
import shutil
import sys
import tempfile

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "vm"))
import lab  # noqa: E402


INSTALL_GUEST = r'''#!/usr/bin/bash
set -Eeuo pipefail
trap 'echo RYNIT_PERF_IMAGE_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
root_label=$(</run/seed/root-label)
[[ $root_label == RYNIT_ARTIX || $root_label == RYNIT_ARCH ]]
root_device=$(blkid -L "$root_label")
[[ $root_device == /dev/vda* ]]
expected=$(cut -d' ' -f1 /run/seed/compare-boot.sha256)
actual=$(sha256sum /run/seed/compare-boot | cut -d' ' -f1)
[[ $actual == $expected ]]
install -m755 /run/seed/compare-boot /usr/lib/rynit/compare-boot
installed=$(sha256sum /usr/lib/rynit/compare-boot | cut -d' ' -f1)
[[ $installed == $expected ]]
echo RYNIT_PERF_HELPER_SHA256=$installed
init_expected=$(cut -d' ' -f1 /run/seed/guest-compare-init.sh.sha256)
init_actual=$(sha256sum /run/seed/guest-compare-init.sh | cut -d' ' -f1)
[[ $init_actual == $init_expected ]]
install -m755 /run/seed/guest-compare-init.sh /usr/lib/rynit/guest-compare-init.sh
init_installed=$(sha256sum /usr/lib/rynit/guest-compare-init.sh | cut -d' ' -f1)
[[ $init_installed == $init_expected ]]
echo RYNIT_PERF_INIT_SHA256=$init_installed
umount /run/seed
ip link set eth0 up
if ! pacman -Q perf >/dev/null 2>&1; then
    if [[ $root_label == RYNIT_ARCH ]]; then
        # QEMU user networking uses 10.0.2.0/24 by default. The minimal Arch
        # fixture lacks a DHCP client, so configure its disposable guest link.
        ip addr replace 10.0.2.15/24 dev eth0
        ip route replace default via 10.0.2.2 dev eth0
        [[ ! -L /etc/resolv.conf ]] || rm /etc/resolv.conf
        printf 'nameserver 10.0.2.3\n' > /etc/resolv.conf
        printf '%s\n' 'Server = https://fastly.mirror.pkgbuild.com/$repo/os/$arch' \
            > /etc/pacman.d/mirrorlist
        rm -f /etc/pacman.d/gnupg/*.lock
        pacman-key --init
        pacman-key --populate archlinux
    else
        timeout 45 dhcpcd -4 -q -w eth0
    fi
    # This provisioning guest runs init=/usr/bin/bash with no package-manager
    # service. Remove a stale lock left by an interrupted earlier transaction.
    rm -f /var/lib/pacman/db.lck
    pacman -Sy --noconfirm perf
fi
pacman -Q perf
perf --version
perf stat --inherit -a -e cycles,instructions,cache-misses,context-switches,page-faults \
    -o /run/rynit-perf-validation.stat -- /usr/bin/true
for event in cycles instructions cache-misses context-switches page-faults; do
    grep -Eq "^[[:space:]]*[0-9,]+[[:space:]]+${event}([[:space:]]|$)" /run/rynit-perf-validation.stat
done
sync
echo RYNIT_PERF_IMAGE_READY
if [[ -x /usr/lib/initcpio/busybox ]]; then
    exec /usr/lib/initcpio/busybox poweroff -f
fi
# Minimal Arch roots do not ship the initramfs BusyBox binary. Use the
# kernel's immediate poweroff trigger after sync instead.
echo 1 > /proc/sys/kernel/sysrq
echo o > /proc/sysrq-trigger
'''


def prepare(
    base: Path,
    output: Path,
    *,
    memory: int,
    cpus: int,
    timeout: int,
    root_label: str,
) -> None:
    base, output = base.resolve(), output.resolve()
    if not base.is_file() or not lab.is_state_child(base):
        raise ValueError("base must be an existing image directly inside the configured VM state")
    if not lab.is_state_child(output) or output.exists():
        raise ValueError("output must be a new image directly inside the configured VM state")
    if root_label not in {"RYNIT_ARTIX", "RYNIT_ARCH"}:
        raise ValueError("root label must identify a provisioned RynitLab Artix or Arch guest")
    lab.run(["qemu-img", "create", "-f", "qcow2", "-F", "qcow2", "-b", str(base), str(output)])
    source_boot = lab.ensure_boot_files(base)
    target_boot = lab.boot_files(output)
    target_boot[0].parent.mkdir(parents=True, exist_ok=True)
    for source, target in zip(source_boot, target_boot, strict=True):
        lab.copy_file_atomic(source, target)
    target_dir = lab.cargo_target()
    lab.run([
        "cargo", "build", "--locked", "--release", "--target-dir", str(target_dir),
        "-p", "rynit", "--example", "compare-boot",
    ])
    helper = target_dir / "release" / "examples" / "compare-boot"
    helper_sha256 = hashlib.sha256(helper.read_bytes()).hexdigest()
    compare_init = ROOT / "vm" / "guest-compare-init.sh"
    init_sha256 = hashlib.sha256(compare_init.read_bytes()).hexdigest()
    with tempfile.TemporaryDirectory(prefix="compare-perf-seed-", dir=lab.require_vm_state_storage()) as temp:
        temp = Path(temp)

        def stage(directory: Path) -> None:
            installer = directory / "guest-perf-install.sh"
            installer.write_text(INSTALL_GUEST)
            installer.chmod(0o755)
            shutil.copy2(helper, directory / "compare-boot")
            (directory / "compare-boot.sha256").write_text(f"{helper_sha256}  compare-boot\n")
            shutil.copy2(compare_init, directory / "guest-compare-init.sh")
            (directory / "guest-compare-init.sh.sha256").write_text(
                f"{init_sha256}  guest-compare-init.sh\n"
            )
            (directory / "root-label").write_text(f"{root_label}\n")

        seed = lab.mkseed(temp, stage)
        args = lab.guest_kernel(
            lab.qemu(output, memory, cpus, seed=seed),
            "init=/usr/bin/bash",
            image=base,
            root_label=root_label,
        )
        command = (
            "mkdir -p /run/seed && "
            "mount -o ro,noload,nodev,nosuid,noexec /dev/vdb /run/seed && "
            "install -m755 /run/seed/guest-perf-install.sh /run/guest-perf-install.sh && "
            "bash /run/guest-perf-install.sh"
        )
        serial = lab.require_vm_state_storage() / f"{output.stem}-provision.serial"
        lab.supervise(
            args,
            serial,
            timeout,
            inject=command,
            success="RYNIT_PERF_IMAGE_READY",
        )
    lab.run(["qemu-img", "check", str(output)])


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--base",
        type=Path,
        default=lab.STATE / "artix-execstop-r68-console-compare.qcow2",
    )
    parser.add_argument(
        "--output",
        type=Path,
        default=lab.STATE / "artix-execstop-r68-console-perf.qcow2",
    )
    parser.add_argument("--memory", type=int, default=4096)
    parser.add_argument("--cpus", type=int, default=4)
    parser.add_argument("--timeout", type=int, default=300)
    parser.add_argument("--root-label", choices=("RYNIT_ARTIX", "RYNIT_ARCH"), default="RYNIT_ARTIX")
    options = parser.parse_args()
    try:
        prepare(
            options.base,
            options.output,
            memory=options.memory,
            cpus=options.cpus,
            timeout=options.timeout,
            root_label=options.root_label,
        )
    except (OSError, RuntimeError, ValueError) as error:
        parser.error(str(error))
    print(f"Prepared guest perf image: {options.output.resolve()}")


if __name__ == "__main__":
    main()
