#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_SEATD_TEST_FAILED line=$LINENO' ERR
[[ $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]
socket=/run/seatd.sock
client=/usr/lib/rynit/guest-seatd-client

seat_client() {
    timeout 8 runuser -u "$1" -- env LIBSEAT_BACKEND=seatd SEATD_SOCK="$socket" "$client"
}

rynctl start seatd
[[ -S $socket && $(stat -c '%U:%G:%a' "$socket") == root:seat:770 ]]
pid=$(rynctl show seatd | sed -n 's/^MainPID=//p')
[[ $pid =~ ^[1-9][0-9]*$ && $(readlink "/proc/$pid/exe") == /usr/bin/seatd ]]
seat_client rynit-seat-client | grep -E '^uid=[1-9][0-9]* seat=seat0$'
denied=0
seat_client rynit-seat-denied || denied=$?
[[ $denied == 1 ]]
rynctl stop seatd
[[ ! -e $socket && ! -e /proc/$pid ]]
rynctl start seatd
seat_client rynit-seat-client | grep -E '^uid=[1-9][0-9]* seat=seat0$'
echo RYNIT_SEATD_TEST_COMPLETE
rynctl poweroff
