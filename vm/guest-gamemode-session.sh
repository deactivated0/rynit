#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_GAMEMODE_SESSION_FAILED line=$LINENO' ERR

export HOME=/home/rynitgame
export XDG_STATE_HOME="$HOME/.local/state"
unset LD_PRELOAD
gamemoded --version

status=$(gamemoded --status 2>&1)
grep -Fq 'gamemode is inactive' <<<"$status"
echo RYNIT_GAMEMODE_REAL_DAEMON_DBus_READY
rynctl gaming on
rynctl gaming profile performance
rm -f "$XDG_STATE_HOME/rynit/gamemode-probe.pid" "$XDG_STATE_HOME/rynit/gamemode-probe.cgroup"
rynctl gaming run --gamemode -- /usr/bin/bash /usr/lib/rynit/guest-gamemode-held-probe &
runner=$!
cleanup() {
    kill "$runner" 2>/dev/null || true
    wait "$runner" 2>/dev/null || true
}
trap cleanup EXIT

for _ in {1..100}; do
    [[ -s $XDG_STATE_HOME/rynit/gamemode-probe.pid && -s $XDG_STATE_HOME/rynit/gamemode-probe.cgroup ]] && break
    kill -0 "$runner"
    sleep 0.05
done
pid=$(<"$XDG_STATE_HOME/rynit/gamemode-probe.pid")
group=$(<"$XDG_STATE_HOME/rynit/gamemode-probe.cgroup")
[[ $pid =~ ^[1-9][0-9]*$ ]]
[[ $group =~ ^/rynit/gaming-[^/]+/rynit-game-[^/]+$ ]]
group_path="/sys/fs/cgroup$group"
[[ $(<"$group_path/cpu.weight") == 300 ]]
if [[ -f $group_path/io.weight ]]; then
    [[ $(<"$group_path/io.weight") == 'default 200' ]]
fi
printf 'RYNIT_GAMEMODE_ACTIVE_PROBE pid=%s cgroup=%s cpu=%s\n' "$pid" "$group" "$(<"$group_path/cpu.weight")"

status=$(env -u LD_PRELOAD gamemoded "--status=$pid" 2>&1)
grep -Fq "gamemode is active and [$pid] registered" <<<"$status"
echo RYNIT_GAMEMODE_REAL_CLIENT_REGISTERED
wait "$runner"
trap - EXIT

status=$(env -u LD_PRELOAD gamemoded --status 2>&1)
grep -Fq 'gamemode is inactive' <<<"$status"
rynctl gaming off
echo RYNIT_GAMEMODE_DAEMON_AND_RYNIT_LIFECYCLE_COMPLETE
