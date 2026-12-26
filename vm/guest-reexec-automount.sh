#!/usr/bin/bash
set -Eeuo pipefail

base=/run/rynit-automount
data=$base/data

serial() {
    printf '%s\r\n' "$*" >/dev/ttyS0
}

fail() {
    serial "RYNIT_REEXEC_AUTOMOUNT_FAILED stage=$1 detail=$2"
    /usr/bin/rynctl poweroff >/dev/null 2>&1 || true
    exit 1
}

pid1_starttime() {
    local stat remainder
    stat=$(</proc/1/stat)
    remainder=${stat##*) }
    read -r -a fields <<<"$remainder"
    [[ ${#fields[@]} -gt 19 ]] || return 1
    printf '%s\n' "${fields[19]}"
}

at_path() {
    awk -v path="$1" '$5 == path {n++} END {print n+0}' /proc/self/mountinfo
}

mkdir -p "$base/source"
printf 'handoff-ok\n' >"$base/source/probe"
/usr/bin/rynctl is-active auto-data.automount >/dev/null 2>&1 ||
    fail setup 'automount unit did not become active before re-exec'
[[ $(/usr/bin/rynctl is-active auto-data.mount || true) == inactive ]] ||
    fail setup 'backing mount was active before re-exec'
[[ $(at_path "$data") == 1 ]] || fail setup 'autofs trigger mount is missing'

pid1_before=$(pid1_starttime) || fail pid1-before 'could not read PID 1 start time'
/usr/bin/rynctl daemon-reexec >/run/rynit-automount-reexec.out 2>&1 || {
    detail=$(tr '\n' ' ' </run/rynit-automount-reexec.out)
    fail daemon-reexec "$detail"
}
pid1_after=$(pid1_starttime) || fail pid1-after 'could not read PID 1 start time'
[[ $pid1_before == "$pid1_after" ]] || fail pid1-identity 'PID 1 start time changed'
/usr/bin/rynctl is-active auto-data.automount >/dev/null 2>&1 ||
    fail restored-watch 'automount unit is not active after re-exec'
[[ $(at_path "$data") == 1 ]] || fail restored-watch 'autofs trigger mount changed after re-exec'
[[ $(/usr/bin/rynctl is-active auto-data.mount || true) == inactive ]] ||
    fail restored-watch 'backing mount started before access after re-exec'

reply=$(timeout 5 cat "$data/probe") || fail activation 'access did not activate backing mount'
[[ $reply == handoff-ok ]] || fail activation "unexpected backing mount response: $reply"
/usr/bin/rynctl is-active auto-data.mount >/dev/null 2>&1 ||
    fail activation 'backing mount did not become active'

serial 'RYNIT_REEXEC_AUTOMOUNT_SUCCESS pid1_same=1 restored=1 activated=1'
/usr/bin/rynctl poweroff >/dev/null 2>&1 || true
