#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_TYPE_SEMANTICS_SETUP_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(cat /sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(findmnt -n -o SOURCE /) == /dev/vda1 && $(blkid -s LABEL -o value /dev/vdb) == RYNIT_SEED ]]
seed=/run/rynit-type-semantics-seed
mkdir -p "$seed" /usr/lib/rynit
mount -t ext4 -o ro,noload,nodev,nosuid,noexec /dev/vdb "$seed"
install -m755 "$seed/guest-type-semantics-test.sh" /usr/lib/rynit/guest-type-semantics-test
umount "$seed"

cat > /etc/rynit/system/type-semantics-lab.target <<'UNIT'
[Unit]
Description=Verify simple and exec service readiness under Artix PID 1
Requires=type-semantics-driver.service
UNIT

cat > /etc/rynit/system/type-semantics-driver.service <<'UNIT'
[Unit]
Description=Exercise simple and exec launch semantics
Requires=local-fs.service
[Service]
Type=exec
ExecStart=/usr/lib/rynit/guest-type-semantics-test
Console=yes
TimeoutStartSec=10s
TimeoutStopSec=2s
UNIT

sync
echo RYNIT_TYPE_SEMANTICS_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
