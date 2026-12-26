#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_ZRAM_TEST_FAILED line=$LINENO' ERR
[[ $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]
device=/dev/zram0
size=/sys/block/zram0/disksize

priority() {
    awk -v path="$device" '$1 == path { print $5 }' /proc/swaps
}
swap_signature() {
    awk -v path="$device" '$1 == path { print $3 ":" $5; found=1 }
        END { if (!found) exit 1 }' /proc/swaps
}
pid_starttime() {
    local stat remainder
    local -a fields
    stat=$(</proc/$1/stat)
    remainder=${stat##*) }
    read -r -a fields <<<"$remainder"
    [[ ${#fields[@]} -gt 19 ]] || return 1
    printf '%s\n' "${fields[19]}"
}
property() {
    rynctl show "$1" | awk -F= -v key="$2" '$1 == key { print $2; found=1; exit }
        END { if (!found) exit 1 }'
}
check_active() {
    rynctl --quiet is-active zram0.swap
    [[ $(<"$size") == 268435456 && $(priority) == 100 ]]
    zramctl "$device"
}

rynctl start zram0.swap
check_active
[[ $(awk 'END { print NR }' /proc/swaps) == 2 ]]
pid1_before=$(pid_starttime 1)
rynctl --quiet is-active zram-driver.service
rynctl --quiet is-active zram-lab.target
driver_pid_before=$(property zram-driver.service MainPID)
[[ $driver_pid_before =~ ^[1-9][0-9]*$ ]]
driver_start_before=$(pid_starttime "$driver_pid_before")
driver_restarts_before=$(property zram-driver.service NRestarts)
device_before=$(stat -c '%t:%T' "$device")
sysfs_before=$(readlink -f /sys/class/block/zram0)
swap_before=$(swap_signature)
[[ $swap_before =~ ^[1-9][0-9]*:100$ ]]
[[ $(property zram0.swap SwapActive) == 1 ]]
rynctl daemon-reexec
[[ $(pid_starttime 1) == "$pid1_before" ]]
rynctl --quiet is-active zram-driver.service
rynctl --quiet is-active zram-lab.target
[[ $(property zram-driver.service MainPID) == "$driver_pid_before" ]]
[[ $(pid_starttime "$driver_pid_before") == "$driver_start_before" ]]
[[ $(property zram-driver.service NRestarts) == "$driver_restarts_before" ]]
[[ $(stat -c '%t:%T' "$device") == "$device_before" ]]
[[ $(readlink -f /sys/class/block/zram0) == "$sysfs_before" ]]
check_active
[[ $(property zram0.swap SwapActive) == 1 ]]
[[ $(swap_signature) == "$swap_before" ]]
echo RYNIT_REEXEC_ZRAM_SUCCESS pid1_same=1 service_same=1 device_same=1 swap_active=1 target_active=1 restarts_same=1
timeout 10 /usr/lib/rynit/guest-zram-pageout
echo RYNIT_REEXEC_ZRAM_PAGEOUT_SUCCESS verified=1
rynctl stop zram0.swap
[[ $(<"$size") == 0 && -z $(priority) ]]

# An administrator-created, initialized device belongs to its creator.
printf "%s\n" 16777216 >"$size"
! rynctl start zram0.swap
[[ $(<"$size") == 16777216 && -z $(priority) ]]
printf "%s\n" 1 >/sys/block/zram0/reset
rynctl start zram0.swap
check_active
echo RYNIT_ZRAM_TEST_COMPLETE
rynctl poweroff
