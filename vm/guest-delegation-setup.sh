#!/usr/bin/env bash
set -Eeuo pipefail
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
install -m755 "$(dirname "$0")/guest-delegation-worker.sh" /usr/lib/rynit/guest-delegation-worker
install -m755 "$(dirname "$0")/guest-delegation-test.sh" /usr/lib/rynit/guest-delegation-test
rm -f /tmp/rynit-delegation-ready
cat > /etc/rynit/system/delegate-lab.service <<'UNIT'
[Unit]
Description=Non-root service with a bounded delegated cgroup
[Service]
Type=exec
ExecStart=/usr/bin/bash /usr/lib/rynit/guest-delegation-worker
User=65534
Group=65534
Delegate=yes
TasksMax=16
TimeoutStopSec=3s
UNIT
cat > /etc/rynit/system/delegation-driver.service <<'UNIT'
[Unit]
Description=Validate cgroup delegation and cleanup
[Service]
Type=simple
Console=yes
ExecStart=/usr/lib/rynit/guest-delegation-test
TimeoutStartSec=15s
UNIT
cat > /etc/rynit/system/delegation-lab.target <<'UNIT'
[Unit]
Description=Rynit cgroup delegation functional test
Requires=delegate-lab.service delegation-driver.service
After=delegate-lab.service delegation-driver.service
UNIT
rynalyze verify
sync
echo RYNIT_DELEGATION_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
