#!/usr/bin/bash
set -Eeuo pipefail

base=/run/rynit-reexec-autofs-refusal
data=$base/data
gate=/run/rynit-vm-mount-worker-gate
mount_unit=reexec-refusal-data.mount
automount_unit=reexec-refusal-data.automount

serial() {
    printf '%s\r\n' "$*" >/dev/ttyS0
}

fail() {
    serial "RYNIT_REEXEC_AUTOMOUNT_REFUSAL_FAILED stage=$1 detail=$2"
    /usr/bin/rynctl show "$automount_unit" 2>&1 | tr '\n' ' ' >/run/rynit-reexec-autofs-refusal-automount.debug || true
    /usr/bin/rynctl show "$mount_unit" 2>&1 | tr '\n' ' ' >/run/rynit-reexec-autofs-refusal-mount.debug || true
    /usr/bin/rynlog -u "$automount_unit" 2>&1 | tail -n 20 >/run/rynit-reexec-autofs-refusal-logs.debug || true
    /usr/bin/rynctl poweroff >/dev/null 2>&1 || true
    exit 1
}

process_starttime() {
    local stat remainder
    stat=$(</proc/"$1"/stat) || return 1
    remainder=${stat##*) }
    read -r -a fields <<<"$remainder"
    [[ ${#fields[@]} -gt 19 ]] || return 1
    printf '%s\n' "${fields[19]}"
}

pid1_starttime() {
    process_starttime 1
}

property() {
    /usr/bin/rynctl show "$1" |
        awk -F= -v key="$2" '$1 == key { print $2; found=1; exit } END { if (!found) exit 1 }'
}

wait_for_path() {
    local path=$1
    for ((attempt = 0; attempt < 300; attempt++)); do
        [[ -e $path ]] && return 0
        sleep 0.1
    done
    return 1
}

wait_mount_inactive() {
    for ((attempt = 0; attempt < 300; attempt++)); do
        [[ $(/usr/bin/rynctl is-active "$mount_unit" 2>/dev/null || true) == inactive ]] && return 0
        sleep 0.1
    done
    return 1
}

refuse_reexec() {
    local label=$1 pid1_before service_before
    pid1_before=$(pid1_starttime) || fail "$label" 'cannot read PID 1 identity before refusal'
    service_before=$(process_starttime "$$") || fail "$label" 'cannot read client-service identity before refusal'
    if /usr/bin/rynctl daemon-reexec >"$base/$label.reexec" 2>&1; then
        fail "$label" 'daemon-reexec unexpectedly succeeded with an outstanding worker/request'
    fi
    grep -qi 're-exec' "$base/$label.reexec" ||
        fail "$label" 'refusal did not identify the re-exec operation'
    [[ $(pid1_starttime) == "$pid1_before" ]] || fail "$label" 'PID 1 identity changed after refusal'
    [[ $(process_starttime "$$") == "$service_before" ]] ||
        fail "$label" 'fixture-service identity changed after refusal'
    /usr/bin/rynctl status >/dev/null 2>&1 || fail "$label" 'manager IPC stopped responding after refusal'
    /usr/bin/rynctl is-active "$automount_unit" >/dev/null 2>&1 ||
        fail "$label" 'automount stopped responding after refusal'
}

mkdir -p "$base/source" "$gate"
chmod 700 "$gate"
printf 'autofs-refusal-handoff\n' >"$base/source/probe"
/usr/bin/rynctl is-active "$automount_unit" >/dev/null 2>&1 ||
    fail setup 'automount did not become active'
[[ $(/usr/bin/rynctl is-active "$mount_unit" || true) == inactive ]] ||
    fail setup 'backing mount was active before its first trigger'

# Hold a real Attach worker after the automount request has been consumed.
mkfifo -m 600 "$gate/attach.fifo"
timeout 30 cat "$data/probe" >"$base/read-result" &
reader=$!
wait_for_path "$gate/attach.entered" || fail attach 'mount worker did not reach its test gate'
[[ $(/usr/bin/rynctl show "$mount_unit" | awk -F= '$1 == "MainPID" {print $2; exit}') =~ ^[1-9][0-9]*$ ]] ||
    fail attach 'backing Mount unit does not expose its live worker PID'
refuse_reexec attach
printf R >"$gate/attach.fifo"
wait "$reader" || fail attach 'the blocked automount lookup did not complete after worker release'
rm -f "$gate/attach.fifo" "$gate/attach.entered"
[[ $(<"$base/read-result") == autofs-refusal-handoff ]] ||
    fail attach 'mounted data did not reach the blocked lookup'
/usr/bin/rynctl is-active "$mount_unit" >/dev/null 2>&1 ||
    fail attach 'backing Mount did not become active after worker release'

automount_id_before=$(property "$automount_unit" MountID) || fail stable 'automount identity is unavailable'
mount_id_before=$(property "$mount_unit" MountID) || fail stable 'backing Mount identity is unavailable'
timeout_us=$(property "$automount_unit" TimeoutIdleUSec) || fail stable 'idle timeout is unavailable'
[[ $timeout_us == 8000000 ]] || fail stable 'expected an eight-second idle timeout'
pid1_before=$(pid1_starttime) || fail stable 'cannot read PID 1 identity before stable re-exec'
service_before=$(process_starttime "$$") || fail stable 'cannot read client identity before stable re-exec'
/usr/bin/rynctl daemon-reexec >"$base/stable.reexec" 2>&1 ||
    fail stable "settled automount state was not re-executable: $(tr '\n' ' ' <"$base/stable.reexec")"
[[ $(pid1_starttime) == "$pid1_before" ]] || fail stable 'PID 1 identity changed across settled re-exec'
[[ $(process_starttime "$$") == "$service_before" ]] || fail stable 'client-service identity changed across settled re-exec'
[[ $(property "$automount_unit" MountID) == "$automount_id_before" ]] ||
    fail stable 'automount identity changed across settled re-exec'
[[ $(property "$mount_unit" MountID) == "$mount_id_before" ]] ||
    fail stable 'backing Mount identity changed across settled re-exec'

# Hold the detach worker after the kernel has issued an expiry request. At
# this point the autofs request and the worker state are both live in PID 1.
timeout 5 cat "$data/probe" >"$base/read-after-reexec" ||
    fail expiry-setup 'active backing mount could not be read after stable re-exec'
mkfifo -m 600 "$gate/detach.fifo"
wait_for_path "$gate/detach.entered" || fail expiry 'autofs idle expiry did not reach the detach worker'
[[ $(/usr/bin/rynctl show "$mount_unit" | awk -F= '$1 == "MainPID" {print $2; exit}') =~ ^[1-9][0-9]*$ ]] ||
    fail expiry 'backing Mount unit does not expose its live detach worker PID'
refuse_reexec expiry
printf R >"$gate/detach.fifo"
rm -f "$gate/detach.fifo" "$gate/detach.entered"
wait_mount_inactive || fail expiry 'backing mount did not expire after detach-worker release'
[[ $(timeout 5 cat "$data/probe") == autofs-refusal-handoff ]] ||
    fail reactivation 'expired autofs trigger did not reactivate the backing mount'
/usr/bin/rynctl is-active "$mount_unit" >/dev/null 2>&1 ||
    fail reactivation 'backing Mount did not become active after reactivation'

serial 'RYNIT_REEXEC_AUTOMOUNT_REFUSAL_SUCCESS pid1_same=1 service_same=1 attach_refused=1 manager_responsive=1 mount_completed=1 stable_reexec=1 expiry_refused=1 expiry_completed=1 reactivated=1'
/usr/bin/rynctl poweroff >/dev/null 2>&1 || true
