#!/usr/bin/env bash
set -Eeuo pipefail
control=/run/rynit/control
trap 'chmod 600 "$control" 2>/dev/null || true; echo RYNIT_SOCKET_TEST_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]

socket=/run/rynit/sockets/lab-echo
address=127.0.0.1:49491
fixture=/usr/lib/rynit/lab-fixture

[[ -S $socket && $(stat -c '%a' "$socket") == 666 ]]
[[ $(rynctl is-active socket-echo || true) == inactive ]]
listing=$(rynctl list-sockets --json)
[[ $listing == *'"listen":"tcp:127.0.0.1:49491"'* && $listing == *'"listen":"udp:127.0.0.1:49491"'* ]]
if runuser -u nobody -- rynctl show socket-echo >/dev/null 2>&1; then
    echo RYNIT_SOCKET_TEST_FAILED unauthorized-control-client
    exit 1
fi
chmod 666 "$control"
if runuser -u nobody -- rynctl show socket-echo >/dev/null 2>&1; then
    chmod 600 "$control"
    echo RYNIT_SOCKET_TEST_FAILED unauthorized-peer-accepted
    exit 1
fi
chmod 600 "$control"
[[ $(rynctl is-active socket-echo || true) == inactive ]]
rynctl --quiet is-system-running >/dev/null
echo 'Verified PID 1 rejects kernel-authenticated non-root IPC peers and remains responsive'
[[ $(runuser -u nobody -- "$fixture" socket-client unix "$socket") == socket-echo.socket ]]
[[ $("$fixture" socket-client tcp "$address") == socket-tcp.socket ]]
[[ $("$fixture" socket-client udp "$address") == socket-udp.socket ]]
pid=$(rynctl show socket-echo | sed -n 's/^MainPID=//p')
[[ $pid =~ ^[1-9][0-9]*$ && $pid != 1 ]]
[[ $(awk '/^Uid:/{print $2}' "/proc/$pid/status") == 65534 ]]
echo 'Verified Unix, TCP and UDP activation with an unprivileged workload and protected IPC'

# This is the fixture PID in the disposable guest, confirmed above.
kill -KILL "$pid"
timeout 5 bash -c 'until rynctl --quiet is-failed socket-echo; do sleep .02; done'
rynctl reset-failed socket-echo
[[ $("$fixture" socket-client udp "$address") == socket-udp.socket ]]
rynctl restart socket-tcp.socket
[[ $(rynctl is-active socket-echo || true) == inactive ]]
[[ $("$fixture" socket-client tcp "$address") == socket-tcp.socket ]]
rynctl stop socket-tcp.socket
[[ $(rynctl is-active socket-echo || true) == inactive ]]
if "$fixture" socket-client tcp "$address" >/dev/null 2>&1; then
    echo RYNIT_SOCKET_TEST_FAILED stopped-listener-still-open
    exit 1
fi
[[ $("$fixture" socket-client unix "$socket") == socket-echo.socket ]]
echo 'Verified failure reset, listener restart and service drain before port release'

accepted=/run/rynit/sockets/accept-echo
[[ -S $accepted ]]
reply=$("$fixture" socket-echo-client "$accepted" 'Artix accepted stream')
[[ $reply == 'Artix accepted stream' ]]
[[ $(rynctl is-active socket-accept || true) == inactive ]]
echo 'Verified Accept=yes launches a supervised per-connection service with connected stdin/stdout'

echo RYNIT_SOCKET_TEST_COMPLETE
rynctl poweroff
