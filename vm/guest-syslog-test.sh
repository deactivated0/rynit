#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_SYSLOG_TEST_FAILED line=$LINENO' ERR
[[ $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]
receiver=/run/rynit-lab-syslog
output=/run/rynit-syslog.received
archive=/var/lib/rynit/log

start_receiver() {
    rynctl start lab-syslog
    timeout 8 bash -c 'until [[ -S $1 ]]; do sleep .05; done' _ "$receiver"
}
send_message() {
    printf '%s\n' "$1" >/run/rynit-syslog.payload
    rynctl restart lab-syslog-message
}
wait_received() {
    timeout 8 bash -c 'until grep -sFxq "$1" "$2"; do sleep .05; done' _ "$1" "$output"
}

rynctl is-active --quiet rynlogd
writer=$(rynctl show rynlogd | sed -n 's/^MainPID=//p')
[[ $writer =~ ^[1-9][0-9]*$ ]]
start_receiver
send_message 'ready-π'
wait_received 'user|info|rynit|lab-syslog-message.service: ready-π'
wait_received 'user|err|rynit|lab-syslog-message.service: ready-π'
rynctl stop lab-syslog
rm -f "$receiver"
send_message 'receiver-offline'
timeout 8 bash -c 'until grep -qh receiver-offline "$1"/*.{rlog,open} 2>/dev/null; do sleep .05; done' _ "$archive"
start_receiver
send_message 'receiver-restored'
wait_received 'user|info|rynit|lab-syslog-message.service: receiver-restored'
wait_received 'user|err|rynit|lab-syslog-message.service: receiver-restored'
if grep -Fq receiver-offline "$output"; then exit 1; fi
[[ $writer == "$(rynctl show rynlogd | sed -n 's/^MainPID=//p')" ]]
cat "$output"
echo RYNIT_SYSLOG_TEST_COMPLETE
rynctl poweroff
