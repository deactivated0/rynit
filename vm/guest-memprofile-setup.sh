#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_MEMPROFILE_SETUP_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(cat /sys/class/dmi/id/product_name) == RynitLab ]]
install -m755 "$(dirname "$0")/guest-memprofile-test.sh" /usr/lib/rynit/guest-memprofile-test
cat > /etc/rynit/system/memprofile-lab.target <<'UNIT'
[Unit]
Description=Collect PID 1 memory mapping profile
Requires=default.target memprofile-driver.service
After=default.target memprofile-driver.service
UNIT
cat > /etc/rynit/system/memprofile-driver.service <<'UNIT'
[Unit]
Description=Report PID 1 RSS and PSS by mapping
Requires=default.target
[Service]
Type=simple
ExecStart=/usr/lib/rynit/guest-memprofile-test
Console=yes
UNIT
rynalyze verify
sync
echo RYNIT_MEMPROFILE_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
