#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_DELEGATION_TEST_FAILED line=$LINENO' ERR
deadline=$((SECONDS + 10))
while [[ ! -e /tmp/rynit-delegation-ready ]]; do
    (( SECONDS < deadline ))
    sleep 0.02
done
base=/sys/fs/cgroup/rynit/delegate-lab.service
[[ $(rynctl is-active delegate-lab.service) == active ]]
[[ -n $(<"$base/delegate/worker/cgroup.procs") ]]
[[ $(cat "$base/delegate/worker/cpu.weight") == 200 ]]
rynctl daemon-reexec
[[ $(rynctl is-active delegate-lab.service) == active ]]
[[ -n $(<"$base/delegate/worker/cgroup.procs") ]]
rynctl stop delegate-lab.service
[[ $(rynctl is-active delegate-lab.service || true) == inactive ]]
[[ ! -e $base ]]
echo RYNIT_DELEGATION_CLEANUP_VERIFIED
echo RYNIT_DELEGATION_TEST_COMPLETE
rynctl poweroff
