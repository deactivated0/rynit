#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_TYPE_SEMANTICS_TEST_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(readlink /proc/1/exe) == /usr/bin/rynit ]]

cat > /etc/rynit/system/type-simple-fails.service <<'UNIT'
[Unit]
Description=Type simple returns ready after process creation
[Service]
Type=simple
ExecStart=/run/rynit-type-semantics/no-such-executable
UNIT

cat > /etc/rynit/system/type-exec-fails.service <<'UNIT'
[Unit]
Description=Type exec waits for successful execve
[Service]
Type=exec
ExecStart=/run/rynit-type-semantics/no-such-executable
UNIT

cat > /etc/rynit/system/type-exec-dependent.service <<'UNIT'
[Unit]
Description=Must not run when its exec dependency cannot execute
Requires=type-exec-fails.service
[Service]
Type=oneshot
ExecStart=/usr/bin/touch /run/rynit-type-semantics/dependent-ran
UNIT

cat > /etc/rynit/system/type-exec-ready.service <<'UNIT'
[Unit]
Description=Type exec reports readiness after executing the program
[Service]
Type=exec
ExecStart=/usr/bin/sleep 30
UNIT

mkdir -p /run/rynit-type-semantics

cat > /etc/rynit/system/type-default-oneshot.service <<'UNIT'
[Service]
Type=oneshot
ExecStart=/usr/bin/touch /run/rynit-type-semantics/default-oneshot
UNIT

cat > /etc/rynit/system/type-oneshot-dependent.service <<'UNIT'
[Unit]
Requires=type-default-oneshot.service
After=type-default-oneshot.service
[Service]
Type=oneshot
ExecStart=/usr/bin/touch /run/rynit-type-semantics/oneshot-dependent
UNIT

cat > /etc/rynit/system/type-retained-oneshot.service <<'UNIT'
[Service]
Type=oneshot
RemainAfterExit=yes
ExecStart=/usr/bin/touch /run/rynit-type-semantics/retained-start
ExecStop=/usr/bin/touch /run/rynit-type-semantics/retained-stop
UNIT

cat > /etc/rynit/system/type-stop-hook.service <<'UNIT'
[Service]
Type=simple
ExecStart=/usr/bin/sleep 30
ExecStop=/usr/bin/sh -c 'test "$MAINPID" -gt 1 && test -e "/proc/$MAINPID" && /usr/bin/touch /run/rynit-type-semantics/stop-hook'
TimeoutStopSec=2s
UNIT

rynctl daemon-reload
rynctl show type-simple-fails.service | grep -qx 'Type=simple'
rynctl show type-exec-fails.service | grep -qx 'Type=exec'

# A simple service becomes ready once fork succeeds, even if execve fails
# immediately afterward. The failed process must still be observed and reaped.
rynctl start type-simple-fails.service
for _ in {1..100}; do
    if rynctl --quiet is-failed type-simple-fails.service; then
        break
    fi
    sleep 0.02
done
rynctl --quiet is-failed type-simple-fails.service
rynctl reset-failed type-simple-fails.service

# An exec service and anything requiring it must wait for execve success.
if rynctl start type-exec-fails.service; then
    echo 'Type=exec incorrectly reported successful start for a missing executable' >&2
    exit 1
fi
rynctl --quiet is-failed type-exec-fails.service
if rynctl start type-exec-dependent.service; then
    echo 'dependent incorrectly started after its Type=exec dependency failed' >&2
    exit 1
fi
[[ ! -e /run/rynit-type-semantics/dependent-ran ]]
rynctl reset-failed type-exec-dependent.service
rynctl reset-failed type-exec-fails.service

# A successfully executed foreground process must be active before start returns.
rynctl start type-exec-ready.service
rynctl --quiet is-active type-exec-ready.service
rynctl stop type-exec-ready.service
if rynctl --quiet is-active type-exec-ready.service; then
    echo 'Type=exec service remained active after stop completed' >&2
    exit 1
fi

# Default oneshots complete their start job but transition back to inactive;
# their successful start still satisfies the same dependency transaction.
rynctl start type-default-oneshot.service
if rynctl --quiet is-active type-default-oneshot.service; then
    echo 'default Type=oneshot unexpectedly remained active' >&2
    exit 1
fi
[[ -e /run/rynit-type-semantics/default-oneshot ]]
rynctl start type-oneshot-dependent.service
[[ -e /run/rynit-type-semantics/oneshot-dependent ]]

# RemainAfterExit retains oneshot state, and ExecStop runs before termination
# with the manager-provided MAINPID available to the command.
rynctl start type-retained-oneshot.service
rynctl --quiet is-active type-retained-oneshot.service
rynctl stop type-retained-oneshot.service
[[ -e /run/rynit-type-semantics/retained-stop ]]
rynctl start type-stop-hook.service
rynctl stop type-stop-hook.service
[[ -e /run/rynit-type-semantics/stop-hook ]]

rm -f /etc/rynit/system/type-{simple-fails,exec-fails,exec-dependent,exec-ready,default-oneshot,oneshot-dependent,retained-oneshot,stop-hook}.service
rynctl daemon-reload
echo RYNIT_TYPE_SEMANTICS_TEST_COMPLETE
rynctl poweroff
