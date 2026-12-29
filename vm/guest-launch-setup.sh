#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_LAUNCH_SETUP_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
install -m755 "$(dirname "$0")/guest-launch-test.sh" /usr/lib/rynit/guest-launch-test
cd /etc/rynit/system
cat > launch-lab.target <<'UNIT'
[Unit]
Description=Check manager responsiveness during kernel exec delays
Requires=launch-driver.service
UNIT
cat > launch-driver.service <<'UNIT'
[Unit]
Requires=default.target
[Service]
Type=exec
ExecStart=/usr/lib/rynit/guest-launch-test
Console=yes
UNIT
cat > launch-gate.service <<'UNIT'
[Service]
Type=notify
ExecStart=/usr/lib/rynit/lab-fixture launch-gate
UNIT
for kind in slow cancel timeout denied; do
    cat > "launch-$kind.service" <<'UNIT'
[Service]
Type=exec
ExecStart=/run/rynit-launch-gate/blocked 30
TimeoutStopSec=300ms
UNIT
done
sed 's/^Type=exec$/Type=oneshot/' launch-slow.service > launch-sync-probe.service
printf 'TimeoutStartSec=600ms\n' >> launch-timeout.service
cat > launch-independent.service <<'UNIT'
[Service]
Type=oneshot
ExecStart=/usr/bin/sh -c 'echo ran > /run/rynit-launch-independent'
UNIT
cat > launch-identity.service <<'UNIT'
[Service]
Type=oneshot
ExecStart=/usr/bin/sh -c '/usr/bin/grep -E "^(Uid|Gid|Groups):" /proc/self/status && /usr/bin/grep -Eq "^Uid:[[:space:]]+42000[[:space:]]+42000[[:space:]]+42000[[:space:]]+42000$" /proc/self/status && /usr/bin/grep -Eq "^Gid:[[:space:]]+42001[[:space:]]+42001[[:space:]]+42001[[:space:]]+42001$" /proc/self/status && /usr/bin/grep -Eq "^Groups:[[:space:]]+42002[[:space:]]+42003[[:space:]]*$" /proc/self/status'
User=42000
Group=42001
SupplementaryGroups=42002 42003
UNIT
cat > launch-groups-only.service <<'UNIT'
[Service]
Type=oneshot
ExecStart=/usr/bin/sh -c '/usr/bin/grep -E "^(Uid|Gid|Groups):" /proc/self/status && /usr/bin/grep -Eq "^Uid:[[:space:]]+0[[:space:]]+0[[:space:]]+0[[:space:]]+0$" /proc/self/status && /usr/bin/grep -Eq "^Gid:[[:space:]]+0[[:space:]]+0[[:space:]]+0[[:space:]]+0$" /proc/self/status && /usr/bin/grep -Eq "^Groups:[[:space:]]+42002[[:space:]]+42003[[:space:]]*$" /proc/self/status'
SupplementaryGroups=42002 42003
UNIT
rynalyze verify
sync
echo RYNIT_LAUNCH_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
