#!/usr/bin/env bash
set -Eeuo pipefail
state="${XDG_STATE_HOME:-$HOME/.local/state}/rynit"
mkdir -p "$state"
pid_tmp="$state/.gamemode-probe.pid.$BASHPID"
cgroup_tmp="$state/.gamemode-probe.cgroup.$BASHPID"
printf '%s\n' "$BASHPID" > "$pid_tmp"
awk -F: '$1 == "0" { print $3; found = 1 } END { if (!found) exit 1 }' /proc/self/cgroup > "$cgroup_tmp"
mv "$pid_tmp" "$state/gamemode-probe.pid"
mv "$cgroup_tmp" "$state/gamemode-probe.cgroup"
sleep 5
