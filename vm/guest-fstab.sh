#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_FSTAB_TEST_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]
base=/run/fstab-lab
unit_for() {
    rynctl list-unit-files | awk -v prefix="$1" 'index($1,prefix)==1 && $1 ~ /\.mount$/ {print $1}'
}
service_for() {
    rynctl list-unit-files --type=service | awk -v prefix="$1" 'index($1,prefix)==1 {print $1}'
}
[[ $(findmnt -n -M "$base/disk" -o SOURCE,FSTYPE) == '/dev/vdb ext4' ]]
[[ $(findmnt -n -M "$base/early" -o SOURCE,FSTYPE) == '/dev/vdd ext4' ]]
[[ $(findmnt -n -M "$base/disk/child" -o FSTYPE) == tmpfs ]]
if ! rynctl start network-online.target; then
    for unit in networkmanager.service networkmanager-online.service network-online.target; do
        rynctl status "$unit" || true
        rynlog -u "$unit" || true
    done
    exit 1
fi
rynctl start remote-fs.target
rynctl --quiet is-active remote-fs.target
remote_mount=$(unit_for fstab-remote-)
! rynctl start "$remote_mount"
rynctl --quiet is-failed "$remote_mount"
remote_definition=$(rynctl cat "$remote_mount")
[[ $remote_definition == *'Requires=network-online.target'* ]]
[[ $remote_definition == *'After=network-online.target'* ]]
echo RYNIT_FSTAB_REMOTE_ORDERING_VERIFIED
fsck_unit=$(service_for fstab-disk-)
pass_one_fsck=$(service_for fstab-early-)
rynctl --quiet is-active "$fsck_unit"
rynctl --quiet is-active "$pass_one_fsck"
pass_one_ms=$(rynlog -u "$pass_one_fsck" | sed -n 's/^\[[[:space:]]*\([0-9][0-9]*\) ms\].*filesystem check complete:.*/\1/p' | head -n1)
pass_two_ms=$(rynlog -u "$fsck_unit" | sed -n 's/^\[[[:space:]]*\([0-9][0-9]*\) ms\].*filesystem check complete:.*/\1/p' | head -n1)
[[ -n $pass_one_ms && -n $pass_two_ms && $pass_one_ms -le $pass_two_ms ]]
echo RYNIT_FSTAB_FSCK_PHASES_VERIFIED
swap_unit_for() {
    rynctl list-unit-files --type=swap | awk -v prefix="$1" 'index($1,prefix)==1 {print $1}'
}
swap_priority() {
    local path
    path=$(readlink -f "$1")
    awk -v path="$path" '$1 == path {print $5}' /proc/swaps
}
automatic_swap=$(swap_unit_for fstab-automatic-swapfile-)
rynctl --quiet is-active "$automatic_swap"
[[ $(swap_priority "$base/disk/automatic.swapfile") == 40 ]]
manual_swap=$(swap_unit_for fstab-manual-swapfile-)
manual_file="$base/disk/manual.swapfile"
[[ -z $(swap_priority "$manual_file") ]]
rynctl start "$manual_swap"
[[ $(swap_priority "$manual_file") == 20 ]]
rynctl stop "$manual_swap"
[[ -z $(swap_priority "$manual_file") ]]
swapon -p 10 "$manual_file"
! rynctl start "$manual_swap"
[[ $(swap_priority "$manual_file") == 10 ]]
swapoff "$manual_file"
block_swap=$(swap_unit_for fstab-vdc-)
[[ -z $(swap_priority /dev/vdc) ]]
rynctl start "$block_swap"
[[ $(swap_priority /dev/vdc) == 30 ]]
rynctl stop "$block_swap"
[[ -z $(swap_priority /dev/vdc) ]]
uuid_swap=$(swap_unit_for fstab-01234567-89ab-cdef-0123-456789ab-)
rynctl --quiet is-active devices.target
rynctl --quiet is-active udev-coldplug.service
[[ -L /dev/disk/by-uuid/01234567-89ab-cdef-0123-456789abcdef ]]
[[ $(readlink -f /dev/disk/by-uuid/01234567-89ab-cdef-0123-456789abcdef) == /dev/vdc ]]
[[ -L '/dev/disk/by-label/rynit\x20swap' ]]
[[ $(readlink -f '/dev/disk/by-label/rynit\x20swap') == /dev/vdc ]]
rynctl start "$uuid_swap"
[[ $(swap_priority /dev/vdc) == 31 ]]
rynctl stop "$uuid_swap"
[[ -z $(swap_priority /dev/vdc) ]]
label_swap=$(swap_unit_for fstab-rynit-x20swap-)
rynctl start "$label_swap"
[[ $(swap_priority /dev/vdc) == 32 ]]
rynctl stop "$label_swap"
[[ -z $(swap_priority /dev/vdc) ]]
rynctl --quiet is-failed "$(swap_unit_for fstab-rynit-missing-swap-)"
echo RYNIT_FSTAB_SWAP_VERIFIED
absent=$(unit_for fstab-absent-)
rynctl --quiet is-failed "$absent"
manual=$(unit_for fstab-manual-)
[[ $(rynctl is-active "$manual" || true) == inactive ]]
rynctl start "$manual"
mountpoint -q "$base/manual"
rynctl stop "$manual"
lazy="$base/lazy store"
lazy_mount=$(unit_for fstab-lazy-store-)
[[ $(rynctl is-active "$lazy_mount" || true) == inactive ]]
timeout 4 /usr/bin/touch "$lazy/access"
rynctl --quiet is-active "$lazy_mount"
definition=$(rynctl cat "$lazy_mount")
[[ $definition == *"Where=$lazy"* ]]
rynalyze verify --fstab /etc/fstab

cp /etc/fstab "$base/original"
printf 'invalid\n' >> /etc/fstab
if rynctl daemon-reload; then
    echo RYNIT_FSTAB_TEST_FAILED invalid-reload
    exit 1
fi
rynctl --quiet is-active "$lazy_mount"
cp "$base/original" /etc/fstab
rynctl daemon-reload
echo RYNIT_FSTAB_TEST_COMPLETE
rynctl poweroff
