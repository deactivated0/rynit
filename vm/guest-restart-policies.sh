#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_RESTART_POLICIES_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]

restart_count() {
    rynctl show "$1" | sed -n 's/^NRestarts=//p'
}

wait_for_restart() {
    local unit=$1 count
    for ((attempt = 0; attempt < 200; attempt++)); do
        count=$(restart_count "$unit")
        if [[ $count =~ ^[0-9]+$ ]] && ((count > 0)); then
            return 0
        fi
        sleep 0.02
    done
    rynctl status "$unit" || true
    rynlog -u "$unit" || true
    return 1
}

stop_after_restart() {
    wait_for_restart "$1"
    rynctl stop "$1"
}

rynctl start restart-success.service
stop_after_restart restart-success.service
echo RYNIT_RESTART_ON_SUCCESS_VERIFIED

rynctl start restart-failure-clean.service
sleep 0.2
[[ $(restart_count restart-failure-clean.service) == 0 ]]
rynctl stop restart-failure-clean.service
echo RYNIT_RESTART_ON_FAILURE_CLEAN_EXIT_SUPPRESSED

rynctl start restart-failure-error.service
stop_after_restart restart-failure-error.service
echo RYNIT_RESTART_ON_FAILURE_VERIFIED

for unit in restart-abnormal.service restart-abort.service restart-watchdog.service; do
    rynctl start "$unit"
    stop_after_restart "$unit"
done
echo RYNIT_RESTART_SIGNAL_AND_WATCHDOG_VERIFIED

memory_psi_total() {
    awk '$1 == "some" { for (i = 2; i <= NF; i++) if ($i ~ /^total=/) { sub(/^total=/, "", $i); print $i; exit } }' \
        /proc/pressure/memory
}

rynctl --no-block start schedule-pressure.service
pressure_active=0
for ((attempt = 0; attempt < 300; attempt++)); do
    if rynctl --quiet is-active schedule-pressure.service >/dev/null 2>&1; then
        pressure_active=1
        break
    fi
    sleep 0.01
done
[[ $pressure_active == 1 ]]
pressure_baseline=$(</run/rynit/schedule-memory-psi-baseline)
[[ $pressure_baseline =~ ^[0-9]+$ ]]

fd_count() {
    local -a descriptors
    shopt -s nullglob
    descriptors=(/proc/1/fd/*)
    shopt -u nullglob
    printf '%s' "${#descriptors[@]}"
}

pid1_start=$(awk '{print $22}' /proc/1/stat)
pid1_fds=$(fd_count)
for index in 01 02 03 04 05 06 07 08; do
    cat > "/etc/rynit/system/restart-stress-${index}.service" <<'UNIT'
[Unit]
Description=Concurrent bounded restart storm fixture
[Service]
Type=exec
ExecStart=/usr/bin/sh -c 'exit 1'
Restart=on-failure
RestartSec=1ms
UNIT
done
rynctl daemon-reload

for index in 01 02 03 04 05 06 07 08; do
    rynctl --no-block start "restart-stress-${index}.service"
done

complete=0
for ((attempt = 0; attempt < 300; attempt++)); do
    complete=1
    for index in 01 02 03 04 05 06 07 08; do
        if ! rynctl --quiet is-failed "restart-stress-${index}.service" >/dev/null 2>&1; then
            complete=0
            break
        fi
    done
    rynctl --quiet list-units --json >/dev/null
    (( complete == 1 )) && break
    sleep 0.01
done
[[ $complete == 1 ]]

for index in 01 02 03 04 05 06 07 08; do
    properties=$(rynctl show "restart-stress-${index}.service")
    [[ $(sed -n 's/^ActiveState=//p' <<<"$properties") == failed ]]
    [[ $(sed -n 's/^NRestarts=//p' <<<"$properties") == 6 ]]
    [[ $(sed -n 's/^Result=//p' <<<"$properties") == *'restart budget exhausted'* ]]
done
pressure_now=$(memory_psi_total)
[[ $pressure_now =~ ^[0-9]+$ && $pressure_now -ge $pressure_baseline ]]
pressure_delta=$((pressure_now - pressure_baseline))
[[ $pressure_delta -gt 0 ]]
[[ $(awk '{print $22}' /proc/1/stat) == "$pid1_start" ]]
[[ $(fd_count) == "$pid1_fds" ]]
rynctl --quiet list-units --json >/dev/null
echo "RYNIT_RESTART_STORM_VERIFIED units=8 retries_each=6 manager_responsive=1 pid1_fds_stable=1 pid1_same=1 memory_pressure=1 memory_psi_delta_us=$pressure_delta"

echo RYNIT_RESTART_POLICIES_TEST_COMPLETE
rynctl poweroff
