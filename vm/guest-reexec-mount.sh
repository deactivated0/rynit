#!/usr/bin/bash
set -Eeuo pipefail

data=/run/rynit-reexec-mount/data

serial() {
    printf '%s\r\n' "$*" >/dev/ttyS0
}

fail() {
    serial "RYNIT_REEXEC_MOUNT_FAILED stage=$1 detail=$2"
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

mount_id() {
    /usr/bin/rynctl show reexec-data.mount |
        awk -F= '$1 == "MountID" { print $2; found=1; exit } END { if (!found) exit 1 }'
}

mount_entries() {
    awk -v path="$data" '$5 == path { n++ } END { print n+0 }' /proc/self/mountinfo
}

[[ $(/usr/bin/rynctl is-active reexec-data.mount || true) == active ]] ||
    fail setup 'mount unit did not become active'
[[ $(mount_entries) == 1 ]] || fail setup 'mount target is absent or duplicated'
mount_id_before=$(mount_id) || fail setup 'mount identity is unavailable before re-exec'
[[ $mount_id_before =~ ^[1-9][0-9]*$ ]] || fail setup 'mount identity is invalid before re-exec'
printf 'reexec-mount-data\n' >"$data/persistence-check"
pid1_before=$(pid1_starttime) || fail pid1-before 'could not read PID 1 start time'

/usr/bin/rynctl daemon-reexec >/run/rynit-reexec-mount.out 2>&1 || {
    detail=$(tr '\n' ' ' </run/rynit-reexec-mount.out)
    fail daemon-reexec "$detail"
}

pid1_after=$(pid1_starttime) || fail pid1-after 'could not read PID 1 start time'
[[ $pid1_before == "$pid1_after" ]] || fail pid1-identity 'PID 1 start time changed'
[[ $(/usr/bin/rynctl is-active reexec-data.mount || true) == active ]] ||
    fail restored 'mount unit is not active after re-exec'
mount_id_after=$(mount_id) || fail restored 'mount identity is unavailable after re-exec'
[[ $mount_id_before == "$mount_id_after" ]] ||
    fail restored 'mount identity changed after re-exec'
[[ $(mount_entries) == 1 ]] || fail restored 'mount target changed after re-exec'
[[ $(<"$data/persistence-check") == reexec-mount-data ]] ||
    fail restored 'tmpfs data did not survive re-exec'

/usr/bin/rynctl stop reexec-data.mount >/run/rynit-reexec-mount-stop.out 2>&1 || {
    detail=$(tr '\n' ' ' </run/rynit-reexec-mount-stop.out)
    fail stop "$detail"
}
[[ $(/usr/bin/rynctl is-active reexec-data.mount || true) == inactive ]] ||
    fail stop 'mount unit did not become inactive'
[[ $(mount_entries) == 0 ]] || fail stop 'mount target remained mounted'

serial "RYNIT_REEXEC_MOUNT_SUCCESS pid1_same=1 restored=1 identity_same=1 data_same=1 stopped=1"
/usr/bin/rynctl poweroff >/dev/null 2>&1 || true
