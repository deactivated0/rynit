#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_FORKING_TEST_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]

base=/run/rynit-forking
pidfile=$base/private/daemon.pid
install -d -m755 "$base"
install -d -m750 -o 65534 -g 65534 "$base/private"

property() {
    rynctl show "$1" | sed -n "s/^$2=//p"
}
assert_gone() {
    local pid=$1
    [[ $pid =~ ^[1-9][0-9]*$ && $pid != 1 ]]
    timeout 3 bash -c 'until [[ ! -e /proc/$1 ]]; do sleep .02; done' _ "$pid"
}

rynctl start fork-consumer.service
pid=$(property fork-daemon MainPID)
sidecar=$(<"$pidfile.sidecar")
[[ $pid =~ ^[1-9][0-9]*$ && $pid != 1 && $pid == "$(<"$pidfile")" ]]
[[ $(awk '/^PPid:/{print $2}' "/proc/$pid/status") == 1 ]]
[[ $(awk '/^Uid:/{print $2}' "/proc/$pid/status") == 65534 ]]
[[ -d /proc/$sidecar ]]
grep -Fqx '0::/rynit/fork-daemon.service' "/proc/$pid/cgroup"
[[ $(property fork-daemon Type) == forking ]]
echo 'Verified double-fork readiness, PID 1 adoption and unprivileged credentials'

kill -USR1 "$pid"
timeout 8 bash -c 'until rynctl --quiet is-active fork-daemon && [[ $(<"$1") != "$2" ]]; do sleep .03; done' _ "$pidfile" "$pid"
current=$(property fork-daemon MainPID)
[[ $current != "$pid" && $current == "$(<"$pidfile")" ]]
assert_gone "$pid"
assert_gone "$sidecar"
[[ $(property fork-daemon NRestarts) == 1 ]]
rynctl stop fork-daemon
[[ $(<"$pidfile.term") == "$current" ]]
assert_gone "$current"
echo 'Verified daemon crash restart, cgroup cleanup and graceful TERM'

rynctl start fork-daemon
new=$(property fork-daemon MainPID)
[[ $new != "$current" && $new == "$(<"$pidfile")" ]]
if rynctl start fork-block; then
    echo RYNIT_FORKING_TEST_FAILED launcher-timeout
    exit 1
fi
[[ $(property fork-block Result) == 'startup timed out' ]]
assert_gone "$(<"$base/block.pid")"
assert_gone "$(<"$base/block.pid.sidecar")"

sleep 120 &
decoy=$!
echo "$decoy" > "$base/decoy"
if rynctl start fork-foreign; then
    echo RYNIT_FORKING_TEST_FAILED foreign-process-accepted
    exit 1
fi
[[ $(property fork-foreign Result) == *'outside the service cgroup'* ]]
kill -0 "$decoy"
kill "$decoy"
wait "$decoy" || true

echo "$new" > "$base/stale.pid"
if rynctl start fork-stale; then
    echo RYNIT_FORKING_TEST_FAILED stale-file-accepted
    exit 1
fi
[[ $(property fork-stale Result) == *'did not refresh PIDFile'* ]]
rm "$base/stale.pid"
ln -s "$pidfile" "$base/stale.pid"
if rynctl start fork-stale; then
    echo RYNIT_FORKING_TEST_FAILED symlink-accepted
    exit 1
fi
rm "$base/stale.pid"
mkfifo "$base/stale.pid"
if rynctl start fork-stale; then
    echo RYNIT_FORKING_TEST_FAILED fifo-accepted
    exit 1
fi
rynctl --quiet is-active fork-daemon
echo 'Verified timeout cleanup and rejection of foreign, stale, symlink and FIFO PID files'

rynctl start fork-socket.socket
[[ $(rynctl is-active fork-socket || true) == inactive ]]
[[ $(timeout 5 /usr/lib/rynit/lab-fixture socket-client unix /run/rynit/sockets/forking-test) == fork-socket.socket ]]
timeout 3 bash -c 'until rynctl --quiet is-active fork-socket; do sleep .03; done'
socket_pid=$(property fork-socket MainPID)
[[ $(awk '/^PPid:/{print $2}' "/proc/$socket_pid/status") == 1 ]]
rynctl stop fork-socket.socket
assert_gone "$socket_pid"
echo 'Verified that a listener survives launcher exit and is served by the adopted daemon'

if [[ $(pacman -Q rynit-migrate 2>/dev/null || true) == 'rynit-migrate 0.1.0-2' ]]; then
    mkdir "$base/dinit" "$base/systemd"
    cat > "$base/dinit/forked" <<'EOF'
type = bgprocess
command = /usr/lib/rynit/lab-fixture forking /run/rynit-forking/migrated.pid
pid-file = /run/rynit-forking/migrated.pid
EOF
    cat > "$base/systemd/forked.service" <<'EOF'
[Unit]
[Service]
Type=forking
ExecStart=/usr/lib/rynit/lab-fixture forking /run/rynit-forking/migrated.pid
PIDFile=/run/rynit-forking/migrated.pid
EOF
    for format in dinit systemd; do
        rynctl migrate "$format" --source "$base/$format" --dry-run
        rynctl migrate "$format" --source "$base/$format" --output "$base/native-$format"
        rynalyze verify --config "$base/native-$format"
    done
    diff -u <(sort -u "$base/native-dinit/forked.service") <(sort -u "$base/native-systemd/forked.service")
    existing=$(property fork-daemon MainPID)
    install -m644 "$base/native-dinit/forked.service" /etc/rynit/system/forked.service
    rynctl daemon-reload
    [[ $(property fork-daemon MainPID) == "$existing" ]]
    rynctl start forked.service
    [[ $(property forked MainPID) == "$(<"$base/migrated.pid")" ]]
    rynctl stop forked.service
    echo RYNIT_FORKING_MIGRATION_VERIFIED
fi

echo RYNIT_FORKING_TEST_COMPLETE
rynctl poweroff
