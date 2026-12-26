#!/usr/bin/env bash
set -Eeuo pipefail
schedule_failure() {
    status=$?
    trap - ERR
    echo "RYNIT_SCHEDULE_TEST_FAILED line=$LINENO status=$status"
    rynctl status schedule-pressure.service || true
    rynctl status schedule-lab.target || true
    rynctl poweroff || true
    exit "$status"
}
trap schedule_failure ERR
[[ $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]
# The report process can exec before the outer target's readiness transition.
target=${1:-schedule-lab.target}
rynctl start "$target"
if grep -qw 'rynit.scheduler-train=1' /proc/cmdline; then
    rynalyze learn
fi
if grep -qw 'rynit.scheduler-pressure=memory' /proc/cmdline; then
    baseline=$(</run/rynit/schedule-memory-psi-baseline)
    current=$(awk '$1 == "some" { for (i = 2; i <= NF; i++) if ($i ~ /^total=/) { sub(/^total=/, "", $i); print $i; exit } }' /proc/pressure/memory)
    [[ $baseline =~ ^[0-9]+$ && $current =~ ^[0-9]+$ ]]
    delta=$((current - baseline))
    printf 'RYNIT_MEMORY_PRESSURE some_total_delta_us=%s\n' "$delta"
fi
/usr/lib/rynit/schedule-work drain-console
printf '\nRYNIT_SCHEDULE_REPORT_BEGIN\n'
rynalyze --json time
printf 'RYNIT_SCHEDULE_REPORT_END\nRYNIT_SCHEDULE_TEST_COMPLETE\n'
/usr/lib/rynit/schedule-work drain-console
rynctl poweroff
