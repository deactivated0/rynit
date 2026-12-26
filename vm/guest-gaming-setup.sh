#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_GAMING_TEST_FAILED setup-line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
if [[ -f /run/seed/rynit-gaming ]]; then
    mkdir -p /usr/lib/rynit/system
    install -m755 /run/seed/rynit-gaming /usr/lib/rynit/rynit-gaming
    install -m644 /run/seed/gaming-units/gaming-control.service /usr/lib/rynit/system/gaming-control.service
    install -m644 /run/seed/gaming-units/gaming-control.socket /usr/lib/rynit/system/gaming-control.socket
else
    [[ $(pacman -Qqo /usr/lib/rynit/rynit-gaming) == rynit-gaming ]]
fi
gaming_help=$(rynctl gaming --help)
[[ $gaming_help == *'Usage: rynctl gaming on|off|status'* ]]
# Python is a test-only dependency for the bounded counter, local-socket,
# and synthetic workload probes below. Install it in this disposable guest,
# never as a runtime dependency of the Rynit gaming package.
if ! pacman -Q python >/dev/null 2>&1; then
    ip link set lo up
    nic=$(ip -o link show | awk -F ': ' '$2 != "lo" { print $2; exit }')
    [[ -n $nic ]]
    dhcpcd -4 -w -t 20 "$nic"
    pacman -Syu --noconfirm --needed python
    dhcpcd -4 -x "$nic" || true
fi
getent passwd ryngame >/dev/null || useradd --system --no-create-home ryngame
install -m755 "$(dirname "$0")/guest-gaming-test.sh" /usr/lib/rynit/guest-gaming-test
cat > /usr/lib/rynit/gaming-frame-probe <<'PY'
#!/usr/bin/python3
import hashlib
import json
import os
from pathlib import Path
import signal
import statistics
import sys
import time

group_file, start_file = map(Path, sys.argv[1:])
leaf = next(line[3:] for line in Path("/proc/self/cgroup").read_text().splitlines()
            if line.startswith("0::"))
group_file.write_text(leaf + "\n")
children = []
salt = b"ryn-it-frame-proxy"
password = b"bounded-cpu-frame-work"
for _ in range(3):
    child = os.fork()
    if child == 0:
        while True:
            hashlib.pbkdf2_hmac("sha256", password, salt, 10000)
    children.append(child)
deadline = time.monotonic() + 3
while not start_file.exists():
    if time.monotonic() >= deadline:
        raise SystemExit("frame benchmark start barrier timed out")
    time.sleep(0.002)
samples = []
checksum = hashlib.sha256()
for _ in range(int(os.environ.get("RYNIT_FRAME_SAMPLES", "120"))):
    started = time.perf_counter_ns()
    digest = hashlib.pbkdf2_hmac("sha256", password, salt, 20000)
    samples.append(time.perf_counter_ns() - started)
    checksum.update(digest)
for child in children:
    os.kill(child, signal.SIGTERM)
for child in children:
    os.waitpid(child, 0)
samples.sort()
def percentile(percent):
    return samples[(percent * len(samples) + 99) // 100 - 1]
print(json.dumps({
    "p50_ns": int(statistics.median(samples)),
    "p95_ns": percentile(95),
    "p99_ns": percentile(99),
    "checksum": int.from_bytes(checksum.digest()[:8], "big"),
}, sort_keys=True))
PY
chmod 0755 /usr/lib/rynit/gaming-frame-probe
cat > /etc/rynit/system/gaming-lab.target <<'UNIT'
[Unit]
Description=Verify delegated gaming cgroup lifecycle in the VM
Requires=gaming-driver.service
UNIT
cat > /etc/rynit/system/gaming-driver.service <<'UNIT'
[Unit]
Description=Run gaming lifecycle assertions on a disposable delegation
Requires=default.target
[Service]
ExecStart=/usr/lib/rynit/guest-gaming-test
Console=yes
UNIT
rynalyze verify
sync
echo RYNIT_GAMING_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
