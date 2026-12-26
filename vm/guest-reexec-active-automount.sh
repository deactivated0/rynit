#!/usr/bin/bash
set -Eeuo pipefail

base=/run/rynit-reexec-active-automount
data=$base/data
mount_unit=reexec-active-data.mount
automount_unit=reexec-active-data.automount

serial() {
    printf '%s\r\n' "$*" >/dev/ttyS0
}

fail() {
    if [[ $1 == expiry ]]; then
        serial "DEBUG_AUTOMOUNT_STATE $(/usr/bin/rynctl show "$automount_unit" | tr '\n' ' ')"
        serial "DEBUG_BACKING_STATE $(/usr/bin/rynctl show "$mount_unit" | tr '\n' ' ')"
        serial "DEBUG_AUTOMOUNT_LOGS $(/usr/bin/rynlog -u "$automount_unit" 2>&1 | tr '\n' ' ')"
    fi
    serial "RYNIT_REEXEC_AUTOMOUNT_ACTIVE_FAILED stage=$1 detail=$2"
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

property() {
    /usr/bin/rynctl show "$1" |
        awk -F= -v key="$2" '$1 == key { print $2; found=1; exit } END { if (!found) exit 1 }'
}

mkdir -p "$base/source"
printf 'active-autofs-handoff\n' >"$base/source/probe"
/usr/bin/rynctl is-active "$automount_unit" >/dev/null 2>&1 ||
    fail setup 'automount unit did not become active'
[[ $(/usr/bin/rynctl is-active "$mount_unit" || true) == inactive ]] ||
    fail setup 'backing mount was active before trigger access'

reply=$(timeout 5 cat "$data/probe") || fail activation 'access did not activate backing mount'
[[ $reply == active-autofs-handoff ]] || fail activation 'backing mount data was unexpected'
/usr/bin/rynctl is-active "$mount_unit" >/dev/null 2>&1 ||
    fail activation 'backing mount did not become active'

automount_id_before=$(property "$automount_unit" MountID) ||
    fail identity 'automount identity is unavailable before re-exec'
mount_id_before=$(property "$mount_unit" MountID) ||
    fail identity 'backing mount identity is unavailable before re-exec'
timeout_us=$(property "$automount_unit" TimeoutIdleUSec) ||
    fail expiry 'idle expiry timeout is unavailable before re-exec'
[[ $automount_id_before =~ ^[1-9][0-9]*$ && $mount_id_before =~ ^[1-9][0-9]*$ ]] ||
    fail identity 'mount identities are invalid before re-exec'
[[ $timeout_us == 8000000 ]] || fail expiry 'idle expiry timeout is not configured for eight seconds'
pid1_before=$(pid1_starttime) || fail pid1-before 'could not read PID 1 start time'

/usr/bin/rynctl daemon-reexec >/run/rynit-reexec-active-automount.out 2>&1 || {
    detail=$(tr '\n' ' ' </run/rynit-reexec-active-automount.out)
    fail daemon-reexec "$detail"
}

pid1_after=$(pid1_starttime) || fail pid1-after 'could not read PID 1 start time'
[[ $pid1_before == "$pid1_after" ]] || fail pid1-identity 'PID 1 start time changed'
/usr/bin/rynctl is-active "$automount_unit" >/dev/null 2>&1 ||
    fail restored 'automount is not active after re-exec'
/usr/bin/rynctl is-active "$mount_unit" >/dev/null 2>&1 ||
    fail restored 'backing mount is not active after re-exec'
automount_id_after=$(property "$automount_unit" MountID) ||
    fail restored 'automount identity is unavailable after re-exec'
mount_id_after=$(property "$mount_unit" MountID) ||
    fail restored 'backing mount identity is unavailable after re-exec'
[[ $automount_id_before == "$automount_id_after" ]] ||
    fail restored 'automount identity changed after re-exec'
[[ $mount_id_before == "$mount_id_after" ]] ||
    fail restored 'backing mount identity changed after re-exec'
[[ $(timeout 5 cat "$data/probe") == active-autofs-handoff ]] ||
    fail restored 'mounted data changed after re-exec'

# The post-reexec read refreshes the kernel autofs idle clock. The manager's
# restored deadline can therefore make one early expiry attempt; allow a
# second full idle interval for the kernel to issue the expiry request.
sleep 20
[[ $(/usr/bin/rynctl is-active "$mount_unit" || true) == inactive ]] ||
    fail expiry 'backing mount did not expire after its restored idle deadline'
[[ $(timeout 5 cat "$data/probe") == active-autofs-handoff ]] ||
    fail reactivation 'expired automount did not activate the backing mount again'
/usr/bin/rynctl is-active "$mount_unit" >/dev/null 2>&1 ||
    fail reactivation 'backing mount did not become active after reactivation'

serial 'RYNIT_REEXEC_AUTOMOUNT_ACTIVE_SUCCESS pid1_same=1 automount_id_same=1 backing_id_same=1 data_same=1 expiry_restored=1 reactivated=1'
/usr/bin/rynctl poweroff >/dev/null 2>&1 || true
