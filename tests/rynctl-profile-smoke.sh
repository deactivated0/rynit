#!/usr/bin/env bash
set -euo pipefail

default=${1:?usage: rynctl-profile-smoke.sh DEFAULT_RYNCTL COMPACT_RYNCTL RYNIT}
compact=${2:?usage: rynctl-profile-smoke.sh DEFAULT_RYNCTL COMPACT_RYNCTL RYNIT}
manager_binary=${3:?usage: rynctl-profile-smoke.sh DEFAULT_RYNCTL COMPACT_RYNCTL RYNIT}
[[ -x $default && -x $compact && -x $manager_binary ]]

repo_root=$(cd -- "$(dirname -- "$0")/.." && pwd -P)
scratch_root=${RYNIT_TEST_TMPDIR:-$repo_root/vm/state/tmp}
mkdir -p -- "$scratch_root"
umask 077
work=$(mktemp -d "$scratch_root/rynctl-profile.XXXXXXXX")
mkdir -m700 "$work/units" "$work/runtime" "$work/state" "$work/home"
cat >"$work/units/default.target" <<'UNIT'
[Unit]
Requires=probe.service
UNIT
cat >"$work/units/probe.service" <<'UNIT'
[Service]
Type=oneshot
ExecStart=/usr/bin/true
RemainAfterExit=yes
UNIT

run_cli() {
    local binary=$1
    shift
    env -i PATH=/usr/bin:/bin LANG=C HOME="$work/home" \
        XDG_RUNTIME_DIR="$work/runtime" XDG_STATE_HOME="$work/state" \
        XDG_CONFIG_HOME="$work/config" "$binary" "$@"
}

manager_log=$work/manager.log
env -i PATH=/usr/bin:/bin LANG=C HOME="$work/home" \
    XDG_RUNTIME_DIR="$work/runtime" XDG_STATE_HOME="$work/state" \
    XDG_CONFIG_HOME="$work/config" \
    "$manager_binary" --user --config "$work/units" >"$manager_log" 2>&1 &
manager_pid=$!

cleanup() {
    run_cli "$default" --user exit >/dev/null 2>&1 || true
    for ((attempt = 0; attempt < 200; attempt++)); do
        kill -0 "$manager_pid" 2>/dev/null || break
        sleep 0.01
    done
    if kill -0 "$manager_pid" 2>/dev/null; then
        kill "$manager_pid" 2>/dev/null || true
    fi
    wait "$manager_pid" 2>/dev/null || true
    rm -rf -- "$work"
}
trap cleanup EXIT

ready=0
for ((attempt = 0; attempt < 800; attempt++)); do
    if run_cli "$default" --user is-active default.target >/dev/null 2>&1; then
        ready=1
        break
    fi
    if ! kill -0 "$manager_pid" 2>/dev/null; then
        cat "$manager_log" >&2
        exit 1
    fi
    sleep 0.01
done
if [[ $ready != 1 ]]; then
    cat "$manager_log" >&2
    printf 'rynctl profile smoke manager did not become ready\n' >&2
    exit 1
fi

compare_output() {
    local label=$1
    shift
    local default_status compact_status
    if run_cli "$default" "$@" >"$work/default.out" 2>"$work/default.err"; then
        default_status=0
    else
        default_status=$?
    fi
    if run_cli "$compact" "$@" >"$work/compact.out" 2>"$work/compact.err"; then
        compact_status=0
    else
        compact_status=$?
    fi
    if [[ $default_status != "$compact_status" ]] \
        || ! cmp -s "$work/default.out" "$work/compact.out" \
        || ! cmp -s "$work/default.err" "$work/compact.err"; then
        printf 'rynctl profile mismatch for %s (exit %s vs %s)\n' \
            "$label" "$default_status" "$compact_status" >&2
        diff -u "$work/default.out" "$work/compact.out" >&2 || true
        diff -u "$work/default.err" "$work/compact.err" >&2 || true
        return 1
    fi
}

compare_output version --version
compare_output help --help
compare_output unsupported-option --not-a-supported-option
compare_output missing-type-value --type
compare_output is-active --user is-active default.target
compare_output is-failed --user is-failed default.target
compare_output status --user status default.target
compare_output status-json --user --json status default.target
compare_output show --user show default.target
compare_output list-units --user list-units --all
compare_output list-units-json --user --json list-units --all
compare_output list-unit-files --user list-unit-files
compare_output list-dependencies --user list-dependencies default.target
compare_output list-timers --user list-timers
compare_output list-sockets --user list-sockets
compare_output cat --user cat probe.service
compare_output get-default --user get-default
compare_output system-state --user is-system-running
compare_output reset-failed --user reset-failed
compare_output daemon-reload --user daemon-reload

printf 'rynctl compiler-profile output and exit-code checks passed\n'
