#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_SWAPFILE_TEST_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]

unit=reexec-swapfile.swap
service=swapfile-driver.service
target=swapfile-lab.target
swapfile=/var/lib/rynit/reexec-swapfile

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

signature() {
    local path
    path=$(readlink -f "$swapfile")
    awk -v path="$path" '$1 == path { print $3 ":" $5; found=1 }
        END { if (!found) exit 1 }' /proc/swaps
}

check_active() {
    rynctl --quiet is-active "$unit"
    [[ $(property "$unit" SwapActive) == 1 ]]
    [[ $(stat -c '%u:%a' "$swapfile") == 0:600 ]]
    [[ $(signature) =~ ^[1-9][0-9]*:90$ ]]
}

[[ $(stat -c '%s' "$swapfile") == 33554432 ]]
rynctl start "$unit"
check_active
[[ $(awk 'END { print NR }' /proc/swaps) == 2 ]]
rynctl --quiet is-active "$service"
rynctl --quiet is-active "$target"

pid1_before=$(pid_starttime 1)
service_pid_before=$(property "$service" MainPID)
[[ $service_pid_before =~ ^[1-9][0-9]*$ ]]
service_start_before=$(pid_starttime "$service_pid_before")
restarts_before=$(property "$service" NRestarts)
file_identity_before=$(stat -c '%d:%i:%u:%a:%s' "$swapfile")
swap_signature_before=$(signature)

rynctl daemon-reexec

[[ $(pid_starttime 1) == "$pid1_before" ]]
rynctl --quiet is-active "$service"
rynctl --quiet is-active "$target"
[[ $(property "$service" MainPID) == "$service_pid_before" ]]
[[ $(pid_starttime "$service_pid_before") == "$service_start_before" ]]
[[ $(property "$service" NRestarts) == "$restarts_before" ]]
[[ $(stat -c '%d:%i:%u:%a:%s' "$swapfile") == "$file_identity_before" ]]
check_active
[[ $(signature) == "$swap_signature_before" ]]
echo RYNIT_REEXEC_SWAPFILE_SUCCESS pid1_same=1 service_same=1 file_same=1 swap_active=1 target_active=1 restarts_same=1

timeout 10 /usr/lib/rynit/guest-swapfile-pageout SWAPFILE
echo RYNIT_REEXEC_SWAPFILE_PAGEOUT_SUCCESS verified=1
rynctl stop "$unit"
! awk -v path="$(readlink -f "$swapfile")" '$1 == path { found=1 } END { exit !found }' /proc/swaps
[[ $(rynctl is-active "$unit" || true) == inactive ]]
echo RYNIT_SWAPFILE_TEST_COMPLETE
rynctl poweroff
