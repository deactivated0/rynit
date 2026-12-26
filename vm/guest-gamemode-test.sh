#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_GAMEMODE_TEST_FAILED test-line=$LINENO' ERR

[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(pacman -Q gamemode | awk '{print $2}') ]]
grep -Fxq 'apply_gpu_optimisations=0' /etc/gamemode.ini
rynctl --system enable --now gaming-control.socket
runuser -u rynitgame -- /usr/bin/dbus-run-session -- /usr/lib/rynit/guest-gamemode-session

for _ in {1..100}; do
    if ! pgrep -x rynit-gaming >/dev/null; then break; fi
    sleep 0.05
done
! pgrep -x rynit-gaming >/dev/null
! compgen -G '/sys/fs/cgroup/rynit/gaming-*/rynit-game-*' >/dev/null
rynctl --system disable --now gaming-control.socket
echo RYNIT_GAMEMODE_TEST_COMPLETE
rynctl poweroff
