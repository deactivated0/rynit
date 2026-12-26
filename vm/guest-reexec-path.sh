#!/usr/bin/bash
set -Eeuo pipefail

root=/run/rynit-reexec-path

serial() {
    printf '%s\r\n' "$*" >/dev/ttyS0
}

fail() {
    serial "RYNIT_REEXEC_PATH_FAILED stage=$1 detail=$2"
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

for unit in \
    reexec-path.target \
    reexec-path-exists.path \
    reexec-path-modified.path \
    reexec-path-glob.path \
    reexec-path-empty.path; do
    /usr/bin/rynctl is-active "$unit" >/dev/null 2>&1 ||
        fail target "$unit did not become active before re-exec"
done

for marker in exists-fired modified-fired glob-fired empty-fired; do
    [[ ! -e "$root/$marker" ]] || fail fixture "$marker existed before re-exec"
done

pid1_before=$(pid1_starttime) || fail pid1-before 'could not read PID 1 start time'
/usr/bin/rynctl daemon-reexec >/run/rynit-path-reexec.out 2>&1 || {
    detail=$(tr '\n' ' ' </run/rynit-path-reexec.out)
    fail daemon-reexec "$detail"
}
pid1_after=$(pid1_starttime) || fail pid1-after 'could not read PID 1 start time'
[[ $pid1_before == "$pid1_after" ]] || fail pid1-identity 'PID 1 start time changed'

for unit in \
    reexec-path-exists.path \
    reexec-path-modified.path \
    reexec-path-glob.path \
    reexec-path-empty.path; do
    /usr/bin/rynctl is-active "$unit" >/dev/null 2>&1 ||
        fail restored-watch "$unit is not active after re-exec"
done

touch "$root/created"
printf 'after\n' >>"$root/modified"
touch "$root/jobs/job.ready"
touch "$root/empty/item"

deadline=$((SECONDS + 8))
until [[ -e "$root/exists-fired" && -e "$root/modified-fired" \
    && -e "$root/glob-fired" && -e "$root/empty-fired" ]]; do
    ((SECONDS < deadline)) ||
        fail activation 'one or more restored path watches did not activate'
    sleep 0.01
done

serial "RYNIT_REEXEC_PATH_SUCCESS pid1_same=1 exists=1 modified=1 glob=1 directory=1"
/usr/bin/rynctl poweroff >/dev/null 2>&1 || true
