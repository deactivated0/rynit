#!/usr/bin/bash
set -Eeuo pipefail

socket=/run/rynit/sockets/reexec-handoff
accept_socket=/run/rynit/sockets/reexec-accepted
datagram_socket=/run/rynit/sockets/reexec-datagram
hold_client=
queued_client=

serial() {
    printf '%s\r\n' "$*" >/dev/ttyS0
}

fail() {
    serial "RYNIT_REEXEC_SOCKET_FAILED stage=$1 detail=$2"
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

cleanup_clients() {
    local client
    for client in "$hold_client" "$queued_client"; do
        [[ -n $client ]] || continue
        kill "$client" 2>/dev/null || true
        wait "$client" 2>/dev/null || true
    done
}
trap cleanup_clients EXIT

/usr/bin/rynctl is-active reexec-socket.socket >/dev/null 2>&1 ||
    fail setup 'socket unit did not become active before re-exec'
[[ -S $socket ]] || fail setup 'Unix listener path is missing before re-exec'
/usr/bin/rynctl is-active reexec-socket-accept.socket >/dev/null 2>&1 ||
    fail setup 'Accept=yes socket unit did not become active before re-exec'
[[ -S $accept_socket ]] || fail setup 'Accept=yes Unix listener path is missing before re-exec'
/usr/bin/rynctl is-active reexec-socket-datagram.socket >/dev/null 2>&1 ||
    fail setup 'Unix datagram socket unit did not become active before re-exec'
[[ -S $datagram_socket ]] || fail setup 'Unix datagram listener path is missing before re-exec'

datagram_reply=$(/usr/lib/rynit/lab-fixture socket-client unix-datagram "$datagram_socket") ||
    fail setup 'client could not activate the Unix datagram service'
[[ $datagram_reply == reexec-socket-datagram.socket ]] ||
    fail setup "unexpected pre-reexec datagram response: $datagram_reply"
/usr/bin/rynctl is-active reexec-socket-datagram.service >/dev/null 2>&1 ||
    fail setup 'Unix datagram service did not become active'

socket_fd_count() {
    local fd target count=0
    for fd in /proc/1/fd/*; do
        target=$(readlink "$fd" 2>/dev/null) || continue
        if [[ $target == socket:* ]]; then
            count=$((count + 1))
        fi
    done
    printf '%d\n' "$count"
}

baseline_socket_fds=$(socket_fd_count)
/usr/lib/rynit/lab-fixture socket-accept-queue-client "$accept_socket" hold \
    >/run/rynit-accepted-hold.out 2>&1 &
hold_client=$!
for _ in {1..100}; do
    if /usr/bin/rynctl is-active reexec-socket-accept.service >/dev/null 2>&1; then
        break
    fi
    sleep 0.05
done
/usr/bin/rynctl is-active reexec-socket-accept.service >/dev/null 2>&1 ||
    fail setup 'first accepted connection did not start its service'

/usr/lib/rynit/lab-fixture socket-accept-queue-client "$accept_socket" queued \
    >/run/rynit-accepted-queued.out 2>&1 &
queued_client=$!
queue_ready=0
for _ in {1..200}; do
    socket_fds=$(socket_fd_count)
    if (( socket_fds >= baseline_socket_fds + 1 )); then
        queue_ready=1
        break
    fi
    sleep 0.05
done
[[ $queue_ready == 1 ]] || fail setup 'second accepted connection did not enter the manager queue'

pid1_before=$(pid1_starttime) || fail pid1-before 'could not read PID 1 start time'
/usr/bin/rynctl daemon-reexec >/run/rynit-socket-reexec.out 2>&1 || {
    detail=$(tr '\n' ' ' </run/rynit-socket-reexec.out)
    fail daemon-reexec "$detail"
}
pid1_after=$(pid1_starttime) || fail pid1-after 'could not read PID 1 start time'
[[ $pid1_before == "$pid1_after" ]] || fail pid1-identity 'PID 1 start time changed'
/usr/bin/rynctl is-active reexec-socket.socket >/dev/null 2>&1 ||
    fail restored-watch 'socket unit is not active after re-exec'
[[ -S $socket ]] || fail restored-watch 'Unix listener path disappeared after re-exec'
/usr/bin/rynctl is-active reexec-socket-accept.socket >/dev/null 2>&1 ||
    fail restored-watch 'Accept=yes socket unit is not active after re-exec'
/usr/bin/rynctl is-active reexec-socket-datagram.socket >/dev/null 2>&1 ||
    fail restored-watch 'Unix datagram socket unit is not active after re-exec'
/usr/bin/rynctl is-active reexec-socket-datagram.service >/dev/null 2>&1 ||
    fail restored-service 'active Unix datagram service did not survive re-exec'
/usr/bin/rynctl is-active reexec-socket-accept.service >/dev/null 2>&1 ||
    fail restored-service 'active Accept=yes service did not survive re-exec'
socket_fds=$(socket_fd_count)
[[ $socket_fds == $((baseline_socket_fds + 1)) ]] ||
    fail restored-queue "queued accepted descriptor count changed: $baseline_socket_fds -> $socket_fds"

reply=$(/usr/lib/rynit/lab-fixture socket-client unix "$socket") ||
    fail activation 'client could not complete socket activation after re-exec'
[[ $reply == reexec-socket.socket ]] ||
    fail activation "unexpected socket response: $reply"
datagram_reply=$(/usr/lib/rynit/lab-fixture socket-client unix-datagram "$datagram_socket") ||
    fail datagram-activation 'client could not complete Unix datagram activation after re-exec'
[[ $datagram_reply == reexec-socket-datagram.socket ]] ||
    fail datagram-activation "unexpected datagram response: $datagram_reply"

kill "$hold_client" 2>/dev/null || true
wait "$hold_client" 2>/dev/null || true
wait "$queued_client" || fail queued-activation 'queued connection did not start after the active service exited'
queued_reply=$(</run/rynit-accepted-queued.out)
[[ $queued_reply == queued-connection-restored ]] ||
    fail queued-reply "unexpected queued connection response: $queued_reply"

serial 'RYNIT_REEXEC_SOCKET_SUCCESS pid1_same=1 listener_reply=1 accepted_queue=1 datagram_reply=1'
/usr/bin/rynctl poweroff >/dev/null 2>&1 || true
