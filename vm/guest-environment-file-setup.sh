#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_ENVIRONMENT_FILE_SETUP_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(cat /sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(findmnt -n -o SOURCE /) == /dev/vda1 && $(blkid -s LABEL -o value /dev/vdb) == RYNIT_SEED ]]
seed=/run/rynit-environment-file-seed
mkdir -p "$seed" /usr/lib/rynit
mount -t ext4 -o ro,noload,nodev,nosuid,noexec /dev/vdb "$seed"
install -m755 "$seed/guest-environment-file-probe.sh" /usr/lib/rynit/guest-environment-file-probe
install -m755 "$seed/guest-environment-file-test.sh" /usr/lib/rynit/guest-environment-file-test
umount "$seed"

cat > /etc/rynit/system/environment-file-lab.target <<'UNIT'
[Unit]
Description=Verify EnvironmentFile in Artix system PID 1
Requires=environment-file-driver.service
UNIT

cat > /etc/rynit/system/environment-file-driver.service <<'UNIT'
[Unit]
Description=Exercise ordered environment files and optional missing files
Requires=local-fs.service
[Service]
Type=exec
ExecStart=/usr/lib/rynit/guest-environment-file-test
Console=yes
TimeoutStartSec=10s
TimeoutStopSec=2s
UNIT

sync
echo RYNIT_ENVIRONMENT_FILE_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
