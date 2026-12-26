#!/usr/bin/env bash
set -Eeuo pipefail
unit=sdnotify-reject.service
failure() {
    rynctl show "$unit" || true
    rynlog -u "$unit" || true
    echo "RYNIT_SDNOTIFY_TEST_FAILED line=$1"
}
trap 'failure "$LINENO"' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]

fixture=/usr/lib/rynit/lab-fixture
main_pid() { rynctl show "$1" | sed -n 's/^MainPID=//p'; }
membership_file() { sed -n 's|^0::|/sys/fs/cgroup|p' "/proc/$1/cgroup"; }

if rynctl start sdnotify-reject; then
    echo RYNIT_SDNOTIFY_TEST_FAILED unexpected-readiness
    exit 1
fi
grep -qx 'Result=startup timed out' <<<"$(rynctl show sdnotify-reject)"
grep -q 'RYNIT_SDNOTIFY_FOREIGN_READY_SENT' <<<"$(rynlog -u sdnotify-reject.service)"
echo 'Verified rejection of foreign, malformed and oversized readiness datagrams'

unit=sdnotify-ready.service
rynctl start sdnotify-ready
pid=$(main_pid sdnotify-ready)
[[ $(readlink "/proc/$pid/exe") == "$fixture" ]]
grep -q "RYNIT_SDNOTIFY_CONSUMER pid=$pid" <<<"$(rynlog -u sdnotify-ready.service)"
group=$(membership_file "$pid")
timeout 5 bash -c 'while [[ $(<"$1/cgroup.procs") != "$2" ]]; do sleep .02; done' _ "$group" "$pid"
[[ -z $(<"/proc/$pid/task/$pid/children") ]]
kill -KILL "$pid"
timeout 5 bash -c 'until rynctl --quiet is-failed sdnotify-ready; do sleep .02; done'
rynctl restart sdnotify-ready
[[ $(main_pid sdnotify-ready) != "$pid" ]]
rynctl stop sdnotify-ready
echo 'Verified direct execution, short-lived relay cleanup, and readiness after crash and restart'

unit=sdnotify-watchdog.service
rynctl start sdnotify-watchdog
pid=$(main_pid sdnotify-watchdog)
group=$(membership_file "$pid")
grep -q 'RYNIT_SDNOTIFY_WATCHDOG usec=600000' <<<"$(rynlog -u sdnotify-watchdog.service)"
sleep 1.3
rynctl --quiet is-active sdnotify-watchdog
relay=
while read -r member; do
    if [[ $(readlink "/proc/$member/exe") == /usr/lib/rynit/compat/rynit-sd-notify ]]; then
        [[ -z $relay ]]
        relay=$member
    fi
done < "$group/cgroup.procs"
[[ -n $relay ]]
relay_pss=$(awk '/^Pss:/{print $2}' "/proc/$relay/smaps_rollup")
[[ $relay_pss =~ ^[1-9][0-9]*$ ]]
echo "RYNIT_SDNOTIFY_RELAY_PSS_KIB=$relay_pss"
touch /run/rynit-sdnotify-stop
timeout 5 bash -c 'until rynctl --quiet is-failed sdnotify-watchdog; do sleep .02; done'
grep -qx 'Result=watchdog timed out' <<<"$(rynctl show sdnotify-watchdog)"
log=$(rynlog -u sdnotify-watchdog.service)
[[ $log == *RYNIT_SDNOTIFY_MAIN_HEARTBEAT_PAUSED* && ! -e $group ]]
echo 'Verified trusted keep-alives, expiry despite foreign keep-alives, and cgroup cleanup'

unit=sdnotify-combined.service
[[ $(runuser -u nobody -- "$fixture" socket-client unix /run/rynit/sockets/sdnotify-combined) == sdnotify-combined-unix.socket ]]
[[ $("$fixture" socket-client tcp 127.0.0.1:49783) == sdnotify-combined-tcp.socket ]]
[[ $("$fixture" socket-client udp 127.0.0.1:49783) == sdnotify-combined-udp.socket ]]
rynctl start sdnotify-combined
pid=$(main_pid sdnotify-combined)
[[ $(readlink "/proc/$pid/exe") == "$fixture" ]]
group=$(membership_file "$pid")
timeout 5 bash -c 'while [[ $(<"$1/cgroup.procs") != "$2" ]]; do sleep .02; done' _ "$group" "$pid"
echo 'Verified combined notification and named socket activation without a lingering relay'

unit=sdnotify-migrated.service
mkdir -m700 /run/rynit-sdnotify-source
cat > "/run/rynit-sdnotify-source/$unit" <<'UNIT'
[Service]
Type=notify
NotifyAccess=main
User=65534
Group=65534
TimeoutStartSec=2s
ExecStart=/usr/lib/rynit/lab-fixture sd-notify ready
UNIT
rynctl migrate systemd --source /run/rynit-sdnotify-source --dry-run
rynctl migrate systemd --source /run/rynit-sdnotify-source --output /run/rynit-sdnotify-native
install -m644 "/run/rynit-sdnotify-native/$unit" /etc/rynit/system/
rynctl daemon-reload
rynctl start "$unit"
pid=$(main_pid "$unit")
[[ $(readlink "/proc/$pid/exe") == "$fixture" ]]
rynctl stop "$unit"
echo 'Verified staged systemd Type=notify migration through native startup'

echo RYNIT_SDNOTIFY_TEST_COMPLETE
rynctl poweroff
