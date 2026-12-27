#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_FINIT_REFRESH_FAILED line=$LINENO >/dev/ttyS0' ERR

[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(</etc/os-release) == *'ID=arch'* ]]
[[ $(blkid -s LABEL -o value /dev/vdb) == RYNIT_SEED ]]
[[ $(findmnt -n -o SOURCE /run/rynit-seed) == /dev/vdb ]]
install -d /usr/lib/rynit
install -m755 /run/rynit-seed/guest-compare-init.sh /usr/lib/rynit/guest-compare-init.sh
sync
printf '\nRYNIT_FINIT_BOOTSTRAP_REFRESHED\n' >/dev/ttyS0
exec /usr/bin/systemctl --force --force poweroff
