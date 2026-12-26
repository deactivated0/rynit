#!/usr/bin/env bash
set -Eeuo pipefail
[[ $EUID == 65534 ]]
base=${RYNIT_CGROUP:?Rynit did not provide its delegated cgroup path}
[[ -d $base && -w $base && -w $base/cgroup.procs && -w $base/cgroup.subtree_control ]]
[[ ! -w $base/cgroup.max.depth ]]
[[ $(cat "$base/cgroup.max.depth") == 4 ]]
[[ $(cat "$base/cgroup.max.descendants") == 16 ]]
for controller in cpu io memory pids; do
    grep -qw "$controller" "$base/cgroup.controllers"
done
mkdir "$base/worker"
[[ -w $base/worker/cpu.weight && -w $base/worker/memory.max && -w $base/worker/pids.max ]]
printf '200' > "$base/worker/cpu.weight"
printf 'max' > "$base/worker/memory.max"
printf '4' > "$base/worker/pids.max"
printf '%s' "$BASHPID" > "$base/worker/cgroup.procs"
touch /tmp/rynit-delegation-ready
exec /usr/bin/sleep 300
