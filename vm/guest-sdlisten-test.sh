#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_SDLISTEN_TEST_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]

unit=sdlisten-echo.service
socket=/run/rynit/sockets/sdlisten-echo
address=127.0.0.1:49781
fixture=/usr/lib/rynit/lab-fixture
service_pid() { rynctl show "$unit" | sed -n 's/^MainPID=//p'; }

[[ -S $socket && $(stat -c '%a' "$socket") == 666 ]]
[[ $(rynctl is-active "$unit" || true) == inactive ]]
[[ $(runuser -u nobody -- "$fixture" socket-client unix "$socket") == sdlisten-unix.socket ]]
[[ $("$fixture" socket-client tcp "$address") == sdlisten-tcp.socket ]]
[[ $("$fixture" socket-client udp "$address") == sdlisten-udp.socket ]]
timeout 5 bash -c 'until rynctl --quiet is-active sdlisten-echo; do sleep .02; done'
pid=$(service_pid)
[[ $pid =~ ^[1-9][0-9]*$ && $pid != 1 ]]
[[ $(readlink "/proc/$pid/exe") == "$fixture" ]]
[[ $(awk '/^Uid:/{print $2}' "/proc/$pid/status") == 65534 ]]
[[ $(rynlog -u "$unit") == *"RYNIT_SDLISTEN_CONSUMER pid=$pid count=3"* ]]
echo "Verified libelogind named Unix, TCP and UDP activation, native readiness and direct exec pid=$pid"

kill -KILL "$pid"
timeout 5 bash -c 'until rynctl --quiet is-failed sdlisten-echo; do sleep .02; done'
rynctl reset-failed "$unit"
[[ $("$fixture" socket-client udp "$address") == sdlisten-udp.socket ]]
timeout 5 bash -c 'until rynctl --quiet is-active sdlisten-echo; do sleep .02; done'
new_pid=$(service_pid)
[[ $new_pid =~ ^[1-9][0-9]*$ && $new_pid != "$pid" ]]
[[ $(rynlog -u "$unit") == *"RYNIT_SDLISTEN_CONSUMER pid=$new_pid count=3"* ]]
rynctl restart sdlisten-tcp.socket
[[ $(rynctl is-active "$unit" || true) == inactive ]]
[[ $("$fixture" socket-client tcp "$address") == sdlisten-tcp.socket ]]
echo 'Verified reactivation after SIGKILL, failure reset and listener restart'

rynctl stop "$unit"
[[ $("$fixture" socket-client unix /run/rynit/sockets/sdlisten-native) == sdlisten-native-unix.socket ]]
rynctl stop sdlisten-native.service
"$fixture" socket-activation-latency

echo RYNIT_SDLISTEN_TEST_COMPLETE
rynctl poweroff
