#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_CLONE3_VERIFY_FAILED line=$LINENO' ERR

pid_for() {
    local properties pid
    properties=$(/usr/bin/rynctl --system show "$1")
    pid=$(sed -n 's/^MainPID=//p' <<<"$properties")
    [[ $pid =~ ^[1-9][0-9]*$ ]]
    printf '%s\n' "$pid"
}

simple_pid=$(pid_for clone3-simple.service)
exec_pid=$(pid_for clone3-exec.service)
for unit in clone3-simple.service clone3-exec.service; do
    [[ $(/usr/bin/rynctl --system is-active "$unit") == active ]]
done

# Type=simple readiness is intentionally the successful fork boundary. Give
# its immediately execing child a bounded window to reach the known probe.
for _ in {1..100}; do
    if [[ $(</proc/$simple_pid/comm) == sleep && $(</proc/$exec_pid/comm) == sleep ]]; then
        break
    fi
    kill -0 "$simple_pid"
    kill -0 "$exec_pid"
    sleep 0.01
done
[[ $(</proc/$simple_pid/comm) == sleep ]]
[[ $(</proc/$exec_pid/comm) == sleep ]]

/usr/lib/rynit/clone3-primitive --pairs 30 --iterations 1000
printf 'RYNIT_CLONE3_SERVICES_LIVE simple_pid=%s exec_pid=%s\n' "$simple_pid" "$exec_pid"
