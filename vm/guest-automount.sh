#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_AUTOMOUNT_TEST_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]
base=/run/rynit-automount
data=$base/data
retry=$base/retry

at_path() {
    awk -v path="$1" '$5 == path {n++} END {print n+0}' /proc/self/mountinfo
}

[[ $(at_path "$data") == 1 && $(at_path "$retry") == 1 ]]
[[ $(rynctl is-active auto-data.mount || true) == inactive ]]
[[ $(rynctl show auto-data.automount --json) == *'"Triggers":"auto-data.mount"'* ]]
mkdir "$base/source"
echo deferred > "$base/source/probe"
for file in {1..4}; do
    timeout 5 runuser -u nobody -- cat "$data/probe" > "$base/read-$file" &
done
wait
for file in {1..4}; do
    [[ $(<"$base/read-$file") == deferred ]]
done
[[ $(at_path "$data") == 2 ]]
echo 'Verified lazy filesystem access and concurrent unprivileged readers'

( cd "$data"; echo ready > "$base/held"; exec sleep 20 ) &
holder=$!
timeout 5 bash -c 'until [[ -f $1 ]]; do sleep .03; done' _ "$base/held"
sleep 2.2
[[ $(at_path "$data") == 2 ]]
kill "$holder"
wait "$holder" || true
timeout 7 bash -c 'until [[ $(rynctl is-active auto-data.mount || true) == inactive ]]; do sleep .05; done'
[[ $(at_path "$data") == 1 ]]
[[ $(timeout 5 cat "$data/probe") == deferred ]]
[[ $(at_path "$data") == 2 ]]
echo 'Verified idle expiry after a busy mount drained and remount on access'

result=0
timeout 5 cat "$retry/probe" || result=$?
[[ $result != 0 && $result != 124 ]]
rynctl --quiet is-failed auto-retry.mount
mkdir "$base/later"
echo recovered > "$base/later/probe"
timeout 5 bash -c 'until [[ $(cat "$1" 2>/dev/null) == recovered ]]; do sleep .08; done' _ "$retry/probe"
[[ $(at_path "$retry") == 2 ]]
rynctl restart auto-retry.automount
[[ $(at_path "$retry") == 1 && $(rynctl is-active auto-retry.mount || true) == inactive ]]
[[ $(timeout 5 cat "$retry/probe") == recovered ]]
before=$(rynctl show auto-retry.mount | sed -n 's/^MountID=//p')
umount "$retry"
timeout 5 bash -c 'until [[ $(cat "$1" 2>/dev/null) == recovered ]]; do sleep .08; done' _ "$retry/probe"
after=$(rynctl show auto-retry.mount | sed -n 's/^MountID=//p')
[[ $before =~ ^[1-9][0-9]*$ && $after =~ ^[1-9][0-9]*$ && $after != "$before" ]]

( cd "$retry"; echo ready > "$base/retry-held"; exec sleep 20 ) &
holder=$!
timeout 5 bash -c 'until [[ -f $1 ]]; do sleep .03; done' _ "$base/retry-held"
if rynctl stop auto-retry.automount; then
    echo RYNIT_AUTOMOUNT_TEST_FAILED stopped-busy-trigger
    exit 1
fi
[[ $(at_path "$retry") == 2 ]]
kill "$holder"
wait "$holder" || true
rynctl stop auto-retry.automount
[[ $(at_path "$retry") == 0 ]]
echo 'Verified prompt failure, retry, covered-trigger restart, external removal recovery and busy stop'

[[ $(timeout 5 cat "$data/probe") == deferred ]]
echo RYNIT_AUTOMOUNT_TEST_COMPLETE
rynctl poweroff
