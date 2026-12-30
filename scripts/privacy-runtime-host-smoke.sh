#!/usr/bin/env bash
set -euo pipefail

if [[ $# -lt 1 || $# -gt 2 ]]; then
    printf 'usage: %s BIN_DIR [GAMES2_STATE_DIR]\n' "$0" >&2
    exit 2
fi

bin_dir=$1
state_dir=${2:-/mnt/Games2/rynit/vm/state}
if [[ $bin_dir != /mnt/Games2/* ]]; then
    printf 'binary directory must be under /mnt/Games2\n' >&2
    exit 2
fi
if [[ $state_dir != /mnt/Games2/* ]]; then
    printf 'state directory must be under /mnt/Games2\n' >&2
    exit 2
fi
if ! python3 - "$bin_dir" "$state_dir" <<'PY'
import os
import sys

bin_dir = os.path.abspath(sys.argv[1])
path = os.path.abspath(sys.argv[2])
if not bin_dir.startswith("/mnt/Games2/"):
    raise SystemExit("binary directory must resolve below /mnt/Games2")
if not os.path.isdir(bin_dir) or os.path.realpath(bin_dir) != bin_dir:
    raise SystemExit("binary directory must exist and contain no symlink components")
if not path.startswith("/mnt/Games2/"):
    raise SystemExit("state directory must resolve below /mnt/Games2")
if not os.path.isdir(path) or os.path.realpath(path) != path:
    raise SystemExit("state directory must exist and contain no symlink components")
games_device = os.stat("/mnt/Games2").st_dev
if os.stat(path).st_dev != games_device or os.stat(bin_dir).st_dev != games_device:
    raise SystemExit("state directory is not on the Games2 filesystem")
PY
then
    exit 2
fi

for binary in rynit rynctl rynlog rynlogd rynalyze systemctl rynit-gaming rynit-migrate; do
    if [[ ! -x "$bin_dir/$binary" ]]; then
        printf 'missing executable: %s/%s\n' "$bin_dir" "$binary" >&2
        exit 2
    fi
done

root=$(mktemp -d "$state_dir/privacy-runtime-host.XXXXXXXX")
manager=
cleanup() {
    if [[ -n $manager ]] && kill -0 "$manager" 2>/dev/null; then
        XDG_RUNTIME_DIR="$root/runtime" XDG_STATE_HOME="$root/state" \
            "$bin_dir/rynctl" --user exit >/dev/null 2>&1 || kill "$manager" 2>/dev/null || true
        wait "$manager" 2>/dev/null || true
    fi
    rm -rf "$root"
}
trap cleanup EXIT INT TERM

chmod 700 "$root"
mkdir -m 700 "$root/units" "$root/runtime" "$root/state" "$root/config"
export PATH="$bin_dir:$PATH"
export XDG_RUNTIME_DIR="$root/runtime"
export XDG_STATE_HOME="$root/state"
export XDG_CONFIG_HOME="$root/config"

cat >"$root/units/default.target" <<'UNIT'
[Unit]
Description=Offline privacy audit target
UNIT
cat >"$root/units/audit-log.service" <<UNIT
[Unit]
Description=Offline log worker
[Service]
Type=simple
ExecStart=$bin_dir/rynlogd --user
CaptureOutput=no
TimeoutStopSec=1s
UNIT

"$bin_dir/rynit" --user --config "$root/units" >"$root/manager.log" 2>&1 &
manager=$!
for _ in {1..250}; do
    if [[ -S "$XDG_RUNTIME_DIR/rynit/control" ]]; then
        break
    fi
    if ! kill -0 "$manager" 2>/dev/null; then
        cat "$root/manager.log" >&2
        exit 1
    fi
    sleep 0.02
done
[[ -S "$XDG_RUNTIME_DIR/rynit/control" ]]

"$bin_dir/rynctl" --user status default.target >"$root/status.txt"
"$bin_dir/rynctl" --user list-units --all --no-pager >"$root/list.txt"
"$bin_dir/rynctl" --user daemon-reload >"$root/reload.txt"
"$bin_dir/rynctl" --user start audit-log.service >"$root/log-start.txt"
"$bin_dir/rynlog" --user --json >"$root/logs.jsonl"
"$bin_dir/rynalyze" --user time >"$root/time.txt"
"$bin_dir/systemctl" --help >"$root/compat-help.txt"
"$bin_dir/rynit-gaming" status >"$root/gaming.txt"
"$bin_dir/rynit-migrate" --help >"$root/migrate-help.txt"
"$bin_dir/rynctl" --user stop audit-log.service >"$root/log-stop.txt"
"$bin_dir/rynctl" --user exit >"$root/exit.txt"
wait "$manager"
manager=
printf 'PRIVACY_SCENARIO_OK manager=rynit helpers=rynctl,rynlog,rynlogd,rynalyze,rynit-gaming,rynit-migrate,systemctl-help\n'
