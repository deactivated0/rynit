#!/usr/bin/env python3
"""Probe ExecReload status reporting under disposable Artix TCG load.

This is a functional diagnostic for the old 500 ms reload deadline. It is not
a boot benchmark and cannot establish the cause of a past, unlogged failure.
"""

import argparse
import json
import os
from pathlib import Path
import re
import shutil
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "vm"))
import lab


GUEST_SETUP = r"""#!/usr/bin/bash
set -Eeuo pipefail
trap 'echo RYNIT_RELOAD_PROBE_SETUP_FAILED line=$LINENO >/dev/ttyS0' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
seed=/run/goal-seed
install -d /usr/lib/rynit
install -m755 "$seed/rynit" "$seed/rynctl" /usr/bin/
install -m755 "$seed/reload-probe-init" /usr/lib/rynit/reload-probe-init
umount "$seed"
sync
echo RYNIT_RELOAD_PROBE_SETUP_DONE >/dev/ttyS0
exec /usr/lib/initcpio/busybox poweroff -f
"""


GUEST_INIT = r"""#!/usr/bin/bash
set -Eeuo pipefail
export PATH=/usr/local/sbin:/usr/local/bin:/usr/bin
trap 'status=$?; echo RYNIT_RELOAD_PROBE_FAILED status=$status line=$LINENO >/dev/ttyS0' ERR
mountpoint -q /proc || mount -t proc proc /proc
mountpoint -q /sys || mount -t sysfs sysfs /sys
mountpoint -q /dev || mount -t devtmpfs devtmpfs /dev
mountpoint -q /run || mount -t tmpfs -o mode=755 tmpfs /run

root=/run/ryn-reload-probe
units=$root/units
runtime=$root/runtime
state=$root/state
mkdir -p "$units" "$runtime" "$state"
chown -R nobody:nobody "$root"
chmod 700 "$root" "$runtime" "$state"
cat >"$units/default.target" <<'UNIT'
[Unit]
UNIT
write_service() {
    name=$1
    reload=$2
    deadline=$3
    cat >"$units/$name.service" <<UNIT
[Service]
ExecStart=/usr/bin/sleep 300
ExecReload=$reload
TimeoutStartSec=$deadline
TimeoutStopSec=1s
UNIT
    chown nobody:nobody "$units/$name.service"
}
write_service fast /usr/bin/false 500ms
write_service roomy /usr/bin/false 5s
write_service deadline '/usr/bin/sleep 5' 100ms
chown nobody:nobody "$units/default.target"

as_user() {
    runuser -u nobody -- env XDG_RUNTIME_DIR="$runtime" XDG_STATE_HOME="$state" "$@"
}
as_user /usr/bin/rynit --user --config "$units" --target default.target \
    >"$root/manager.log" 2>&1 &
manager=$!
manager_running=1
cleanup() {
    status=$?
    trap - EXIT
    if [[ ${manager_running:-0} == 1 ]]; then
        as_user /usr/bin/rynctl --user exit >/dev/null 2>&1 || kill "$manager" 2>/dev/null || true
        wait "$manager" 2>/dev/null || true
    fi
    if (( status != 0 )); then
        cat "$root/manager.log" >/dev/ttyS0 2>/dev/null || true
    fi
    return "$status"
}
trap cleanup EXIT

ready=0
for ((attempt = 0; attempt < 500; attempt++)); do
    if as_user /usr/bin/rynctl --user is-active default.target >/dev/null 2>&1; then
        ready=1
        break
    fi
    kill -0 "$manager" 2>/dev/null || break
    /usr/bin/sleep 0.02
done
[[ $ready == 1 ]]
as_user /usr/bin/rynctl --user start fast.service >/dev/null
as_user /usr/bin/rynctl --user start roomy.service >/dev/null
as_user /usr/bin/rynctl --user start deadline.service >/dev/null

last_result=
run_reload() {
    service=$1
    expected_text=$2
    if output=$(as_user /usr/bin/rynctl --user reload "$service" 2>&1); then
        status=0
    else
        status=$?
    fi
    [[ $status == 1 ]]
    if [[ $output == *"ExecReload exited with status 1"* ]]; then
        [[ $expected_text == failure || $expected_text == either ]]
        last_result=exit_status
    elif [[ $output == *"ExecReload timed out"* ]]; then
        [[ $expected_text == either ]]
        last_result=timeout
    else
        echo "unexpected reload result for $service: status=$status output=$output" >/dev/ttyS0
        return 1
    fi
    as_user /usr/bin/rynctl --user is-active "$service" >/dev/null
}

no_load=${RYNIT_RELOAD_PROBE_NO_LOAD:-10}
loaded=${RYNIT_RELOAD_PROBE_LOADED:-30}
roomy=${RYNIT_RELOAD_PROBE_ROOMY:-10}
no_load_exit=0
no_load_timeout=0
loaded_exit=0
loaded_timeout=0
roomy_exit=0
roomy_timeout=0
for ((attempt = 0; attempt < no_load; attempt++)); do
    run_reload fast.service either
    if [[ $last_result == exit_status ]]; then
        no_load_exit=$((no_load_exit + 1))
    else
        no_load_timeout=$((no_load_timeout + 1))
    fi
done
echo "RYNIT_RELOAD_PROBE_PHASE no_load_500ms=$no_load_exit/$no_load timeout=$no_load_timeout" >/dev/ttyS0

burners=()
for ((attempt = 0; attempt < 8; attempt++)); do
    /usr/bin/yes >/dev/null &
    burners+=("$!")
done
for ((attempt = 0; attempt < loaded; attempt++)); do
    run_reload fast.service either
    if [[ $last_result == exit_status ]]; then
        loaded_exit=$((loaded_exit + 1))
    else
        loaded_timeout=$((loaded_timeout + 1))
    fi
done
echo "RYNIT_RELOAD_PROBE_PHASE loaded_500ms=$loaded_exit/$loaded timeout=$loaded_timeout" >/dev/ttyS0
for ((attempt = 0; attempt < roomy; attempt++)); do
    run_reload roomy.service either
    if [[ $last_result == exit_status ]]; then
        roomy_exit=$((roomy_exit + 1))
    else
        roomy_timeout=$((roomy_timeout + 1))
    fi
done
echo "RYNIT_RELOAD_PROBE_PHASE loaded_5s=$roomy_exit/$roomy timeout=$roomy_timeout" >/dev/ttyS0
for pid in "${burners[@]}"; do kill "$pid" 2>/dev/null || true; done
for pid in "${burners[@]}"; do wait "$pid" 2>/dev/null || true; done

if output=$(as_user /usr/bin/rynctl --user reload deadline.service 2>&1); then
    status=0
else
    status=$?
fi
[[ $status == 1 && $output == *"ExecReload timed out"* ]]
as_user /usr/bin/rynctl --user is-active deadline.service >/dev/null

as_user /usr/bin/rynctl --user stop fast.service >/dev/null
as_user /usr/bin/rynctl --user stop roomy.service >/dev/null
as_user /usr/bin/rynctl --user stop deadline.service >/dev/null
as_user /usr/bin/rynctl --user exit >/dev/null
wait "$manager"
manager_running=0

printf -v result '{"no_load_500ms":{"exit_status":%d,"timeout":%d,"samples":%d},"loaded_500ms":{"exit_status":%d,"timeout":%d,"samples":%d},"loaded_5s":{"exit_status":%d,"timeout":%d,"samples":%d},"separate_100ms_timeout":"passed","active_after_reload_errors":true,"manager_shutdown":"clean"}' \
    "$no_load_exit" "$no_load_timeout" "$no_load" \
    "$loaded_exit" "$loaded_timeout" "$loaded" \
    "$roomy_exit" "$roomy_timeout" "$roomy"
echo "RYNIT_RELOAD_PROBE_RESULT $result" >/dev/ttyS0
echo "RYNIT_RELOAD_PROBE_COMPLETE samples=$((no_load + loaded + roomy))" >/dev/ttyS0
trap - EXIT
exec /usr/lib/initcpio/busybox poweroff -f
"""


def stage(seed_dir, binary_dir, counts):
    for name in ("rynit", "rynctl"):
        shutil.copy2(binary_dir / name, seed_dir / name)
    (seed_dir / "setup.sh").write_text(GUEST_SETUP)
    init = GUEST_INIT
    init = init.replace("no_load=${RYNIT_RELOAD_PROBE_NO_LOAD:-10}", f"no_load={counts[0]}")
    init = init.replace("loaded=${RYNIT_RELOAD_PROBE_LOADED:-30}", f"loaded={counts[1]}")
    init = init.replace("roomy=${RYNIT_RELOAD_PROBE_ROOMY:-10}", f"roomy={counts[2]}")
    (seed_dir / "reload-probe-init").write_text(init)
    (seed_dir / "setup.sh").chmod(0o755)
    (seed_dir / "reload-probe-init").chmod(0o755)


def offline_qemu(image, *, seed=None):
    command = lab.qemu(image, 4096, 4, seed=seed)
    index = command.index("-netdev")
    del command[index : index + 4]
    return command


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", type=Path, required=True)
    parser.add_argument("--bin-dir", type=Path, required=True)
    parser.add_argument("--no-load", type=int, default=10)
    parser.add_argument("--loaded", type=int, default=30)
    parser.add_argument("--roomy", type=int, default=10)
    options = parser.parse_args()
    if os.geteuid() == 0:
        parser.error("run the Artix lab as an unprivileged user")
    if min(options.no_load, options.loaded, options.roomy) < 1:
        parser.error("sample counts must be positive")
    base = lab.require_qemu_image_chain(options.base)
    binary_dir = lab.require_vm_storage_path(options.bin_dir, "Rynit binaries")
    run_dir = Path(lab.scratch_storage()) / (
        f"reload-failure-probe-{time.strftime('%Y%m%dT%H%M%SZ', time.gmtime())}"
    )
    run_dir.mkdir(mode=0o700)
    overlay = run_dir / "overlay.qcow2"
    lab.run(["qemu-img", "create", "-f", "qcow2", "-F", "qcow2", "-b", str(base), str(overlay)])
    print(f"Reload diagnostic artifacts: {run_dir}", flush=True)
    seed_dir = lab.vm_temp_dir() / f"reload-probe-seed-{os.getpid()}"
    if seed_dir.exists():
        raise RuntimeError(f"stale seed directory exists: {seed_dir}")
    try:
        seed_dir.mkdir(mode=0o700)
        seed = lab.mkseed(
            seed_dir,
            lambda path: stage(path, binary_dir, (options.no_load, options.loaded, options.roomy)),
        )
        setup_args = lab.guest_kernel(
            offline_qemu(overlay, seed=seed), "init=/usr/bin/bash", image=base
        )
        lab.supervise(
            setup_args,
            run_dir / "setup.serial",
            90,
            inject=(
                "mkdir -p /run/goal-seed && "
                "mount -o ro,noload,nodev,nosuid,noexec /dev/vdb /run/goal-seed && "
                "cp /run/goal-seed/setup.sh /run/goal-setup.sh && "
                "bash /run/goal-setup.sh"
            ),
            success="RYNIT_RELOAD_PROBE_SETUP_DONE",
        )
        test_args = lab.guest_kernel(
            offline_qemu(overlay),
            "init=/usr/lib/rynit/reload-probe-init",
            image=base,
        )
        report = lab.supervise(
            test_args,
            run_dir / "test.serial",
            240,
            success=lambda line: line.startswith("RYNIT_RELOAD_PROBE_COMPLETE "),
        )
    finally:
        shutil.rmtree(seed_dir, ignore_errors=True)

    serial = (run_dir / "test.serial").read_text(errors="replace")
    match = re.search(r"^RYNIT_RELOAD_PROBE_RESULT (\{.*\})$", serial, re.M)
    if match is None:
        raise RuntimeError(f"guest omitted reload result JSON; see {run_dir / 'test.serial'}")
    result = json.loads(match[1])
    if report.get("qemu_status") != 0 or result["separate_100ms_timeout"] != "passed":
        raise RuntimeError(f"reload probe did not complete cleanly: {result}")
    for key in ("no_load_500ms", "loaded_500ms", "loaded_5s"):
        sample = result[key]
        if sample["exit_status"] + sample["timeout"] != sample["samples"]:
            raise RuntimeError(f"reload probe reported unclassified cases: {result}")
    (run_dir / "result.json").write_text(json.dumps(result, indent=2) + "\n")
    print(json.dumps({"artifacts": str(run_dir), "result": result}, indent=2))


if __name__ == "__main__":
    main()
