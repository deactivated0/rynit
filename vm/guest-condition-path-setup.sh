#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_CONDITION_PATH_SETUP_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(cat /sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(findmnt -n -o SOURCE /) == /dev/vda1 && $(blkid -s LABEL -o value /dev/vdb) == RYNIT_SEED ]]
seed=/run/rynit-condition-path-seed
mkdir -p "$seed" /usr/lib/rynit
mount -t ext4 -o ro,noload,nodev,nosuid,noexec /dev/vdb "$seed"
install -m755 "$seed/guest-condition-path-test.sh" /usr/lib/rynit/guest-condition-path-test
umount "$seed"

cat > /etc/rynit/system/condition-path-lab.target <<'UNIT'
[Unit]
Description=Verify ConditionPathExists in Artix system PID 1
Requires=condition-path-driver.service
UNIT

cat > /etc/rynit/system/condition-path-driver.service <<'UNIT'
[Unit]
Description=Exercise positive, negative, repeated and dependent path conditions
Requires=local-fs.service
[Service]
Type=exec
ExecStart=/usr/lib/rynit/guest-condition-path-test
Console=yes
TimeoutStartSec=10s
TimeoutStopSec=2s
UNIT

sync
echo RYNIT_CONDITION_PATH_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
