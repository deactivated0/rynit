#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_ACTIVATION_TEST_FAILED line=$LINENO' ERR
[[ $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]
base=/run/rynit-activation
mkdir "$base"
wait_lines() {
    timeout 8 bash -c 'until [[ -f $1 ]] && [[ $(wc -l < "$1") -ge $2 ]]; do sleep .025; done' _ "$1" "$2"
}
rynctl start act-periodic.timer
rynctl list-timers --json | grep -q '"activates":"act-periodic.service"'
wait_lines "$base/periodic" 3
rynctl stop act-periodic.timer
sleep .2
periodic=$(wc -l < "$base/periodic")
sleep .4
[[ $(wc -l < "$base/periodic") == "$periodic" ]]
printf 'Confirmed %s recurring timer invocations and cancellation\n' "$periodic"

# A stored calendar occurrence two hours old must cause one immediate catch-up.
date -u -s '2035-01-01 11:14:00' >/dev/null
install -d -m 700 /var/lib/rynit/timers
old_stamp=$(( ($(date -u +%s) - 7200) * 1000000000 ))
printf '%s\n' "$old_stamp" > /var/lib/rynit/timers/act-persistent.timer.stamp
chmod 600 /var/lib/rynit/timers/act-persistent.timer.stamp
rynctl start act-persistent.timer
wait_lines "$base/persistent" 1
stored=$(cat /var/lib/rynit/timers/act-persistent.timer.stamp)
[[ $stored -gt $old_stamp ]]
sleep .2
[[ $(wc -l < "$base/persistent") == 1 ]]
rynctl stop act-persistent.timer
printf 'Confirmed one missed calendar occurrence was restored at %s\n' "$stored"

rynctl start act-arrival.path
[[ ! -e $base/arrival ]]
mkdir -p "$base/tree/sub"
touch "$base/tree/sub/ready"
wait_lines "$base/arrival" 1
mv "$base/tree" "$base/moved"
ln -s "$base/moved" "$base/tree"
echo ignored >> "$base/moved/sub/ready"
sleep .2
[[ $(wc -l < "$base/arrival") == 1 ]]
rm "$base/tree"
mkdir -p "$base/tree/sub"
touch "$base/tree/sub/ready"
wait_lines "$base/arrival" 2
touch "$base/alternate"
wait_lines "$base/arrival" 3
mkdir -p "$base/outside/nested"
touch "$base/outside/nested/ignored.ready"
ln -s "$base/outside" "$base/glob-linked"
mkdir -p "$base/glob-new/nested"
touch "$base/glob-new/nested/ignored.tmp"
sleep .2
[[ $(wc -l < "$base/arrival") == 3 ]]
touch "$base/glob-new/nested/matched.ready"
wait_lines "$base/arrival" 4
rynctl stop act-arrival.path
printf 'Confirmed multiple path triggers, nested reattachment, PathExistsGlob and symlink rejection\n'

# The RTC belongs to this disposable KVM guest. Stepping it tests an explicit
# list of daily hours plus timerfd cancellation and rescheduling.
date -u -s '2035-01-01 11:14:00' >/dev/null
rynctl start act-calendar.timer
date -u -s '2035-01-02 17:59:58' >/dev/null
wait_lines "$base/calendar" 1
read -r calendar < "$base/calendar"
[[ $calendar == 2035-01-02T18:00:0* ]]
[[ $(wc -l < "$base/calendar") == 1 ]]
rynctl stop act-calendar.timer
printf 'Confirmed explicit calendar hours and wall-clock jump handling at %s UTC\n' "$calendar"

# Verify subsecond realtime timerfd scheduling against the disposable guest RTC.
date -u -s '2035-01-01 11:14:00' >/dev/null
rynctl start act-fractional.timer
date -u -s '2035-01-02 17:59:59' >/dev/null
wait_lines "$base/fractional" 1
fractional=$(cat "$base/fractional")
[[ $(wc -l < "$base/fractional") == 1 ]]
fraction=${fractional##*.}
fraction_ns=$((10#$fraction))
delta_ns=$((fraction_ns - 375000000))
(( delta_ns < 0 )) && delta_ns=$((-delta_ns))
(( delta_ns <= 250000000 ))
rynctl stop act-fractional.timer
printf 'Confirmed fractional calendar firing at %s UTC (%s ns offset)\n' "$fractional" "$delta_ns"

# Verify last-day matching in both a common year and a leap year.
date -u -s '2035-01-01 11:14:00' >/dev/null
rynctl start act-last-day.timer
date -u -s '2035-02-27 23:59:59' >/dev/null
wait_lines "$base/last-day" 1
last_day=$(tail -n 1 "$base/last-day")
[[ $last_day == 2035-02-28T00:00:00 ]]
rynctl stop act-last-day.timer
date -u -s '2036-01-01 11:14:00' >/dev/null
rynctl start act-last-day.timer
date -u -s '2036-02-28 23:59:59' >/dev/null
wait_lines "$base/last-day" 2
last_day=$(tail -n 1 "$base/last-day")
[[ $last_day == 2036-02-29T00:00:00 ]]
rynctl stop act-last-day.timer
printf 'Confirmed last-day calendar firing in common and leap years\n'
echo RYNIT_ACTIVATION_TEST_COMPLETE
rynctl poweroff
