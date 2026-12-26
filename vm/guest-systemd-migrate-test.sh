#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_MIGRATION_TEST_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(readlink /proc/1/exe) == /usr/bin/rynit ]]

rynctl show echo.socket | grep -q '^LoadState=loaded$'
rynctl show echo.service | grep -q '^LoadState=loaded$'
rynctl cat echo.socket > /run/rynit-migrated-echo.socket
rynctl cat echo.service > /run/rynit-migrated-echo.service
grep -Fx 'Accept=yes' /run/rynit-migrated-echo.socket
grep -Fx 'Service=echo.service' /run/rynit-migrated-echo.socket
grep -Fx 'Backlog=8' /run/rynit-migrated-echo.socket
grep -Fx 'ExecStart=/usr/bin/cat' /run/rynit-migrated-echo.service

rynctl start default-oneshot.service
test -e /run/migrate-default-started
! rynctl --quiet is-active default-oneshot.service
rynctl start retained-oneshot.service
test -e /run/migrate-retained-started
rynctl --quiet is-active retained-oneshot.service
rynctl stop retained-oneshot.service
test -e /run/migrate-retained-stopped
! rynctl --quiet is-active retained-oneshot.service
rynctl start mainpid-stop.service
mainpid=$(rynctl show mainpid-stop.service | sed -n 's/^MainPID=//p')
[[ $mainpid =~ ^[1-9][0-9]*$ ]]
kill -0 "$mainpid"
rynctl stop mainpid-stop.service
! rynctl --quiet is-active mainpid-stop.service
for _ in {1..100}; do
    [[ ! -e /proc/$mainpid/stat ]] && break
    sleep .01
done
[[ ! -e /proc/$mainpid/stat ]]
echo RYNIT_SYSTEMD_MIGRATE_ONESHOT_STOP_HOOKS_OK

python3 - <<'PY'
import socket

path = "/run/rynit/sockets/systemd-migrate-echo"
payload = b"systemd migration socket roundtrip\n"
client = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
client.settimeout(3)
client.connect(path)
client.sendall(payload)
client.shutdown(socket.SHUT_WR)
reply = bytearray()
while True:
    chunk = client.recv(256)
    if not chunk:
        break
    reply.extend(chunk)
client.close()
if bytes(reply) != payload:
    raise SystemExit(f"socket reply mismatch: {reply!r}")
print(f"RYNIT_SYSTEMD_MIGRATE_SOCKET_ROUNDTRIP bytes={len(reply)}")
PY
[[ ! -e /run/migrate-timer-fired && ! -e /run/migrate-path-fired ]]
rynctl start migrate-input.path
rynctl start migrate-timer.timer
[[ ! -e /run/migrate-path-fired ]]
touch /run/migrate-input
for event in timer path; do
    timeout 3 bash -c 'until [[ -e $1 ]]; do sleep 0.02; done' _ "/run/migrate-$event-fired"
done
rynctl stop migrate-input.path
rynctl stop migrate-timer.timer
echo RYNIT_SYSTEMD_MIGRATE_WATCHERS_OK
echo RYNIT_SYSTEMD_MIGRATE_TEST_COMPLETE
rynctl poweroff
