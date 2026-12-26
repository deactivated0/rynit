#!/usr/bin/bash
set -Eeuo pipefail

timer=reexec-live-calendar.timer
trigger=reexec-live-calendar.service
marker=/run/rynit-reexec-calendar-fired
stamp=/var/lib/rynit/timers/reexec-live-calendar.timer.stamp

serial() {
    printf '%s\r\n' "$*" > /dev/ttyS0
}

fail() {
    if [[ $1 == timer-start ]]; then
        {
            printf 'RYNIT_REEXEC_CALENDAR_TIMER_DIAGNOSTICS_BEGIN\n'
            /usr/bin/rynctl list-timers || true
            /usr/bin/rynctl status "$timer" || true
            /usr/bin/rynctl status "$trigger" || true
            /usr/bin/rynctl status reexec-calendar.target || true
            printf 'RYNIT_REEXEC_CALENDAR_TIMER_DIAGNOSTICS_END\n'
        } >/dev/ttyS0 2>&1
    fi
    serial "RYNIT_REEXEC_CALENDAR_FAILED stage=$1 detail=$2"
    /usr/bin/rynctl poweroff >/dev/null 2>&1 || true
    exit 1
}

timer_remaining_ms() {
    local row state remaining
    row=$(/usr/bin/rynctl list-timers | /usr/bin/awk -v unit="$timer" '$1 == unit { print $2, $3; exit }') || return 1
    read -r state remaining <<<"$row"
    [[ $state == active && $remaining =~ ^([0-9]+)ms$ ]] || return 1
    printf '%s\n' "${BASH_REMATCH[1]}"
}

read_stamp() {
    local value
    [[ -s $stamp ]] || return 1
    value=$(<"$stamp")
    [[ $value =~ ^[0-9]{1,20}$ ]] || return 1
    printf '%s\n' "$value"
}

deadline=$((SECONDS + 10))
until [[ -e $marker ]]; do
    (( SECONDS < deadline )) || fail timer-start "calendar trigger service did not run"
    sleep 0.01
done

# Wait until the next realtime occurrence is far enough away to cross the
# handoff. Require the previous occurrence's persistent stamp and marker to
# remain stable across a short observation window before requesting re-exec.
safe=0
deadline=$((SECONDS + 25))
while (( SECONDS < deadline )); do
    rm -f -- "$marker"
    before_ms=$(timer_remaining_ms) || fail timer-list "calendar timer is not active"
    before_stamp=$(read_stamp) || fail timer-stamp "persistent stamp is missing or invalid"
    sleep 0.05
    after_ms=$(timer_remaining_ms) || fail timer-list "calendar timer is not active"
    after_stamp=$(read_stamp) || fail timer-stamp "persistent stamp is missing or invalid"
    expected_ms=$(( before_ms > 50 ? before_ms - 50 : 0 ))
    delta_ms=$(( after_ms > expected_ms ? after_ms - expected_ms : expected_ms - after_ms ))
    if [[ ! -e $marker && $before_stamp == "$after_stamp" ]] && (( after_ms > 1500 && before_ms > 1550 && delta_ms <= 150 )); then
        before_ms=$after_ms
        stamp_before=$after_stamp
        safe=1
        break
    fi
done
(( safe == 1 )) || fail timer-stability "could not observe an unexpired stable calendar deadline"

started_ms=$(/usr/bin/date +%s%3N)
if ! /usr/bin/rynctl daemon-reexec >/run/rynit-calendar-reexec.out 2>&1; then
    detail=$(tr '\n' ' ' </run/rynit-calendar-reexec.out)
    fail daemon-reexec "$detail"
fi
finished_ms=$(/usr/bin/date +%s%3N)
elapsed_ms=$(( finished_ms - started_ms ))
after_ms=$(timer_remaining_ms) || fail timer-restore "calendar timer disappeared after re-exec"
stamp_after=$(read_stamp) || fail timer-stamp "persistent stamp disappeared after re-exec"
expected_ms=$(( before_ms > elapsed_ms ? before_ms - elapsed_ms : 0 ))
delta_ms=$(( after_ms > expected_ms ? after_ms - expected_ms : expected_ms - after_ms ))
marker_state=absent
[[ ! -e $marker ]] || marker_state=present
[[ $marker_state == absent && $stamp_before == "$stamp_after" ]] || fail timer-restore "marker=${marker_state} stamp_before=${stamp_before} stamp_after=${stamp_after} remaining_before=${before_ms} remaining_after=${after_ms} elapsed=${elapsed_ms}"
(( after_ms > 0 && delta_ms <= 150 )) || fail timer-deadline "before=${before_ms} after=${after_ms} elapsed=${elapsed_ms} expected=${expected_ms} delta=${delta_ms}"

deadline=$((SECONDS + 7))
until [[ -e $marker ]]; do
    (( SECONDS < deadline )) || fail timer-expiry "restored calendar timer did not activate its service"
    sleep 0.01
done
stamp_fired=$(read_stamp) || fail timer-stamp "persistent stamp is invalid after activation"
(( stamp_fired > stamp_before )) || fail timer-stamp "calendar occurrence did not advance the persistent stamp"

serial "RYNIT_REEXEC_CALENDAR_SUCCESS before_ms=$before_ms after_ms=$after_ms elapsed_ms=$elapsed_ms stamp_before=$stamp_before stamp_after=$stamp_fired fired=1"
/usr/bin/rynctl poweroff >/dev/null 2>&1 || true
