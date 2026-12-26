#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_ENDURANCE_SETUP_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
install -m755 "$(dirname "$0")/guest-endurance-test.sh" /usr/lib/rynit/guest-endurance-test
cat > /etc/rynit/system/endurance-lab.target <<'UNIT'
[Unit]
Description=Long-running IPC and service lifecycle endurance test
Requires=default.target endurance-driver.service
After=default.target endurance-driver.service
UNIT
cat > /etc/rynit/system/endurance-driver.service <<'UNIT'
[Unit]
Description=Exercise manager IPC and process cleanup over an extended run
[Service]
Type=simple
ExecStart=/usr/lib/rynit/guest-endurance-test
Console=yes
TimeoutStopSec=5s
UNIT
cat > /etc/rynit/system/endurance-once.service <<'UNIT'
[Unit]
Description=Short one-shot lifecycle load for the endurance test
[Service]
Type=oneshot
ExecStart=/usr/bin/true
UNIT
rynalyze verify
sync
echo RYNIT_ENDURANCE_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
