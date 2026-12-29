#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_LAUNCH_TEST_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]
path=/run/rynit-launch-gate
fixture=/usr/lib/rynit/lab-fixture
install -d -m700 "$path"
install -m755 /usr/bin/sleep "$path/blocked"
if ! rynctl start launch-gate; then
    rynlog -u launch-gate.service
    echo RYNIT_LAUNCH_TEST_FAILED fanotify-driver
    exit 1
fi

pending() {
    timeout 5 bash -c 'until [[ -f $1 ]] && read -r seq pid < "$1" && [[ $seq == "$2" && $pid -gt 1 ]]; do sleep .02; done' _ "$path/event" "$1"
}
release() { "$fixture" launch-gate-release "$1"; }

rynctl --no-block start launch-slow
pending 1
if [[ $(</proc/cmdline) == *'rynit.launch=sync'* ]]; then
    # Type=exec uses the event-driven handshake even in this mode. The
    # oneshot probe exercises the synchronous launcher without changing it.
    preexec=$(timeout 2 rynctl show launch-slow)
    grep -qx 'ActiveState=starting' <<<"$preexec"
    grep -qx 'Ready=no' <<<"$preexec"
    release a
    rynctl start launch-slow
    rynctl stop launch-slow

    rynctl --no-block start launch-sync-probe
    pending 2
    if timeout .5 rynctl show launch-sync-probe; then
        echo RYNIT_LAUNCH_TEST_FAILED synchronous-control-did-not-stall
        exit 1
    else
        [[ $? == 124 ]]
    fi
    release a
    rynctl stop launch-sync-probe
    echo 'Verified Type=exec remained responsive and a synchronous oneshot stalled during exec'
else
    preexec=$(timeout 2 rynctl show launch-slow)
    grep -qx 'ActiveState=starting' <<<"$preexec"
    grep -qx 'Ready=no' <<<"$preexec"
    timeout 2 rynctl start launch-independent
    [[ $(</run/rynit-launch-independent) == ran ]]
    cat > /etc/rynit/system/aaa-reload-during-launch.service <<'UNIT'
[Service]
Type=oneshot
ExecStart=/usr/bin/true
UNIT
    timeout 2 rynctl daemon-reload
    grep -qx 'ActiveState=starting' <<<"$(timeout 2 rynctl show launch-slow)"
    release a
    rynctl start launch-slow
    read -r _ held_pid < "$path/event"
    [[ $(readlink "/proc/$held_pid/exe") == "$path/blocked" ]]
    echo 'Verified concurrent service launch, IPC, reload remapping and exec-confirmed readiness'

    rynctl --no-block start launch-cancel
    pending 2
    timeout 3 rynctl stop launch-cancel
    grep -qx 'ActiveState=inactive' <<<"$(rynctl show launch-cancel)"
    release a
    echo 'Verified stop while child exec was blocked'

    rynctl --no-block start launch-timeout
    pending 3
    timeout 4 bash -c 'until rynctl --quiet is-failed launch-timeout; do sleep .02; done'
    grep -qx 'Result=startup timed out' <<<"$(rynctl show launch-timeout)"
    release a
    echo 'Verified startup deadline includes time blocked before exec'

    rynctl --no-block start launch-denied
    pending 4
    release d
    timeout 4 bash -c 'until rynctl --quiet is-failed launch-denied; do sleep .02; done'
    denied=$(rynctl show launch-denied | sed -n 's/^Result=//p')
    printf 'Denied executable result %s\n' "$denied"
    [[ $denied == 'spawn: Operation not permitted (os error 1)' ]]
    echo 'Verified errno propagation from the kernel through the exec handshake'
fi
if ! timeout 4 rynctl start launch-identity; then
    rynlog -u launch-identity.service
    exit 1
fi
if ! timeout 4 rynctl start launch-groups-only; then
    rynlog -u launch-groups-only.service
    exit 1
fi
echo 'Verified child user, primary group, and supplementary group transitions'
rynctl stop launch-slow
echo RYNIT_LAUNCH_TEST_COMPLETE
rynctl poweroff
