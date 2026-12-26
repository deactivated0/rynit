#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_MOUNT_TEST_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]
[[ $(findmnt -n -o SOURCE /) == /dev/vda1 ]]
[[ -b /dev/vdb && $(blockdev --getsize64 /dev/vdb) == 67108864 ]]
[[ $(lsblk -nrpo NAME /dev/vdb) == /dev/vdb ]]
if blkid /dev/vdb; then
    echo RYNIT_MOUNT_TEST_FAILED scratch-disk-not-empty
    exit 1
fi

base=/run/rynit-mount-lab
require_absent() {
    if mountpoint -q "$1"; then
        echo "mount still present at $1"
        return 1
    fi
}
require_hardened_read_only() {
    local options flag
    options=$(findmnt -n -M "$1" -o OPTIONS)
    for flag in ro nosuid nodev noexec; do
        [[ ,$options, == *",$flag,"* ]]
    done
}
mkfs.ext4 -q -F /dev/vdb
rynctl start mount-virtio.mount
[[ $(findmnt -n -M "$base/disk" -o SOURCE,FSTYPE) == '/dev/vdb ext4' ]]
echo persisted > "$base/disk/probe"
rynctl restart mount-virtio.mount
[[ $(<"$base/disk/probe") == persisted ]]
rynctl stop mount-virtio.mount
require_absent "$base/disk"
echo 'Verified ext4 mount, clean restart and persisted data on the scratch disk'

rynctl start mount-nested.mount
rynctl --quiet is-active mount-base.mount
[[ $(findmnt -n -M "$base/data/nested" -o FSTYPE) == tmpfs ]]
require_hardened_read_only "$base/data/nested"
mkdir "$base/data/share"
echo borrowed > "$base/data/share/probe"
rynctl start mount-bind.mount
[[ $(<"$base/bind/probe") == borrowed ]]
require_hardened_read_only "$base/bind"
listing=$(rynctl list-units --json --type=mount)
[[ $listing == *'mount-base.mount'* && $listing == *'mount-bind.mount'* ]]
rynctl start mount-holder.service
rynctl --quiet is-active mount-holder.service
rynctl stop mount-base.mount
require_absent "$base/data"
require_absent "$base/data/nested"
require_absent "$base/bind"
[[ $(rynctl is-active mount-holder.service || true) == failed ]]
echo 'Verified implicit parent and bind-source dependencies and reverse unmount order'

mkdir -p "$base/foreign"
mount -t tmpfs tmpfs "$base/foreign"
touch "$base/foreign/guard"
if rynctl start mount-foreign.mount; then
    echo RYNIT_MOUNT_TEST_FAILED replaced-pre-existing-mount
    exit 1
fi
[[ -f $base/foreign/guard ]]
umount "$base/foreign"
mv "$base/foreign" "$base/real"
ln -s "$base/real" "$base/foreign"
if rynctl start mount-foreign.mount; then
    echo RYNIT_MOUNT_TEST_FAILED followed-symlink
    exit 1
fi
[[ -L $base/foreign ]]

rynctl start mount-nested.mount
identity=$(rynctl show mount-nested.mount | sed -n 's/^MountID=//p')
[[ $identity =~ ^[1-9][0-9]*$ ]]
exec {held}<"$base/data/nested"
if rynctl stop mount-nested.mount; then
    echo RYNIT_MOUNT_TEST_FAILED unmounted-busy-filesystem
    exit 1
fi
rynctl --quiet is-failed mount-nested.mount
[[ $(rynctl show mount-nested.mount | sed -n 's/^MountID=//p') == "$identity" ]]
mountpoint -q "$base/data/nested"
definition=/etc/rynit/system/mount-nested.mount
cp "$definition" "$base/nested-original"
sed 's@/data/nested@/data/edited@' "$base/nested-original" > "$definition"
if rynctl daemon-reload; then
    echo RYNIT_MOUNT_TEST_FAILED reloaded-owned-mount
    exit 1
fi
cp "$base/nested-original" "$definition"
printf '[Unit]\nDescription=Force unit index changes\n' > /etc/rynit/system/aaa-mount-index.target
rynctl daemon-reload
[[ $(rynctl show mount-nested.mount | sed -n 's/^MountID=//p') == "$identity" ]]
exec {held}<&-
rynctl stop mount-nested.mount
require_absent "$base/data/nested"

mount -t tmpfs tmpfs "$base/data"
touch "$base/data/overmount"
if rynctl stop mount-base.mount; then
    echo RYNIT_MOUNT_TEST_FAILED removed-replacement-mount
    exit 1
fi
[[ -f $base/data/overmount ]]
umount "$base/data"
rynctl stop mount-base.mount
require_absent "$base/data"
echo 'Verified busy-mount retry, reload identity checks, symlink rejection and preservation of other mounts'

rynctl start mount-nested.mount
rynctl start mount-virtio.mount
echo RYNIT_MOUNT_TEST_COMPLETE
rynctl poweroff
