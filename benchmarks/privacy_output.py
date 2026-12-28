#!/usr/bin/env python3
"""Check per-service output policy and local-only operation in an Artix overlay."""

import argparse
import os
from pathlib import Path
import shutil
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "vm"))
import lab


GUEST_SETUP = """\
set -Eeuo pipefail
trap 'echo RYNIT_PRIVACY_OUTPUT_SETUP_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
seed=/run/goal-seed
install -d /usr/lib/rynit/compat /etc/rynit/system
for binary in rynit rynctl rynlog rynlogd rynalyze; do
    install -m755 "$seed/$binary" "/usr/bin/$binary"
done
install -m755 "$seed/systemctl" /usr/lib/rynit/compat/systemctl
install -m755 "$seed/rynit-gaming" "$seed/rynit-migrate" "$seed/guest-privacy-output.sh" \\
    "$seed/privacy-output-worker" "$seed/privacy-output-init" /usr/lib/rynit/
install -m644 "$seed/"*.service "$seed/"*.target "$seed/"*.timer /etc/rynit/system/
if [[ -d /var/lib/rynit/log ]]; then
    mv /var/lib/rynit/log /var/lib/rynit/log.before-privacy-test
fi
umount "$seed"
sync
echo RYNIT_PRIVACY_OUTPUT_SETUP_DONE
exec /usr/lib/initcpio/busybox poweroff -f
"""

GUEST_INIT = """\
#!/usr/bin/bash
set -Eeuo pipefail
trap 'echo RYNIT_PRIVACY_TRACE_FAILED line=$LINENO >/dev/ttyS0' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
trace=/sys/kernel/tracing
mountpoint -q "$trace" || mount -t tracefs tracefs "$trace"
echo 'family == 2 || family == 10' > "$trace/events/syscalls/sys_enter_socket/filter"
echo 1 > "$trace/events/syscalls/sys_enter_socket/enable"
echo 1 > "$trace/tracing_on"
: > "$trace/trace"
# Prove the filter detects an attempted IPv4 connection before observing Rynit.
(/usr/bin/true </dev/tcp/127.0.0.1/1) 2>/dev/null || :
if ! grep -Eq 'sys_socket[(]|sys_enter_socket:' "$trace/trace"; then
    cat "$trace/trace" >/dev/ttyS0
    echo RYNIT_PRIVACY_TRACE_FAILED positive-control >/dev/ttyS0
    exit 1
fi
: > "$trace/trace"
exec /usr/bin/rynit
"""


def stage(path, binaries):
    for name in (
        "rynit", "rynctl", "rynlog", "rynlogd", "rynalyze",
        "systemctl", "rynit-gaming", "rynit-migrate",
    ):
        shutil.copy2(binaries / name, path)
    shutil.copy2(lab.ROOT / "vm/guest-privacy-output.sh", path)
    (path / "setup.sh").write_text(GUEST_SETUP)
    (path / "privacy-output-init").write_text(GUEST_INIT)
    (path / "privacy-output.target").write_text("[Unit]\nRequires=privacy-driver.timer\n")
    (path / "privacy-secret.service").write_text(
        "[Service]\nType=oneshot\nExecStart=/usr/bin/true\n"
        "Environment=RYNIT_PRIVACY_TEST_TOKEN=fixture-secret-value\n"
    )
    (path / "privacy-driver.timer").write_text(
        "[Timer]\nOnActiveSec=100ms\nUnit=privacy-driver.service\n"
    )
    (path / "privacy-driver.service").write_text(
        "[Unit]\nAfter=privacy-output.target\n[Service]\nType=exec\n"
        "ExecStart=/usr/lib/rynit/guest-privacy-output.sh\nConsole=yes\n"
    )
    (path / "privacy-output-worker").write_text(
        '#!/usr/bin/bash\nprintf "%s-stdout\\n" "$1"\nprintf "%s-stderr\\n" "$1" >&2\n'
        "exec /usr/bin/sleep 60\n"
    )
    for name in ("discard", "capture"):
        policy = "CaptureOutput=no\n" if name == "discard" else ""
        (path / f"privacy-{name}.service").write_text(
            f"[Service]\nType=exec\nExecStart=/usr/lib/rynit/privacy-output-worker {name}\n"
            + policy
        )
    (path / "privacy-logger.service").write_text(
        "[Service]\nType=notify\nExecStart=/usr/bin/rynlogd\n"
    )


def offline_qemu(image, *, seed=None):
    command = lab.qemu(image, 4096, 4, seed=seed)
    index = command.index("-netdev")
    del command[index:index + 4]
    return command


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", type=Path, required=True)
    parser.add_argument("--bin-dir", type=Path, required=True)
    options = parser.parse_args()
    if os.geteuid() == 0:
        parser.error("run the Artix lab as an unprivileged user")
    base = lab.require_qemu_image_chain(options.base)
    run_dir = Path(tempfile.mkdtemp(prefix="privacy-output-", dir=lab.scratch_storage(1024**3)))
    print(f"Privacy test artifacts: {run_dir}", flush=True)
    overlay = run_dir / "work.qcow2"
    lab.run(["qemu-img", "create", "-f", "qcow2", "-F", "qcow2", "-b", str(base), str(overlay)])
    with tempfile.TemporaryDirectory(prefix="privacy-output-seed-", dir=lab.vm_temp_dir()) as temporary:
        seed = lab.mkseed(Path(temporary), lambda path: stage(path, options.bin_dir))
        args = lab.guest_kernel(offline_qemu(overlay, seed=seed), "init=/usr/bin/bash", image=base)
        command = (
            "mkdir -p /run/goal-seed && "
            "mount -o ro,noload,nodev,nosuid,noexec /dev/vdb /run/goal-seed && "
            "cp /run/goal-seed/setup.sh /run/goal-setup.sh && bash /run/goal-setup.sh"
        )
        lab.supervise(args, run_dir / "setup.serial", 90, inject=command, success="RYNIT_PRIVACY_OUTPUT_SETUP_DONE")
    args = lab.guest_kernel(
        offline_qemu(overlay), "init=/usr/lib/rynit/privacy-output-init",
        "rynit.target=privacy-output.target", image=base,
    )
    report = lab.supervise(
        args, run_dir / "test.serial", 90,
        success=(
            "RYNIT_PRIVACY_OUTPUT_COMPLETE discard_pipes=0 capture_pipes=2 "
            "cat_redaction=passed reexec=passed archive=passed inet_sockets=0"
        ),
    )
    if not (
        report["target"] == "privacy-output.target"
        and report["qemu_status"] == 0
        and report["shutdown_forced"] is False
        and report["shutdown_root_read_only"] is True
        and report["managed_mounts_remaining"] == 0
    ):
        raise RuntimeError("privacy output guest did not shut down cleanly")
    print("Privacy output scenario and orderly shutdown passed")


if __name__ == "__main__":
    main()
