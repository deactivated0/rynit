#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_RELOAD_SETUP_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
install -m755 "$(dirname "$0")/guest-reload-test.sh" /usr/lib/rynit/guest-reload-test
cat > /etc/rynit/system/reload-lab.target <<'UNIT'
[Unit]
Description=Verify service reload management operations
Requires=default.target reload-driver.service
Wants=reload-poweroff.timer
After=reload-poweroff.timer
UNIT
cat > /etc/rynit/system/reload-driver.service <<'UNIT'
[Unit]
Description=Run service reload management assertions
Requires=default.target
[Service]
Type=oneshot
ExecStart=/usr/lib/rynit/guest-reload-test
TimeoutStartSec=20s
Console=yes
UNIT
cat > /etc/rynit/system/reload-poweroff.timer <<'UNIT'
[Unit]
Description=Power off after the reload test target becomes ready
[Timer]
OnActiveSec=100ms
Unit=reload-poweroff.service
UNIT
cat > /etc/rynit/system/reload-poweroff.service <<'UNIT'
[Unit]
Description=Power off after reload test target readiness
After=reload-lab.target
[Service]
Type=oneshot
ExecStart=/usr/bin/rynctl poweroff
UNIT
rynalyze verify
sync
echo RYNIT_RELOAD_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
