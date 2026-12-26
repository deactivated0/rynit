#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_MIGRATION_TEST_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(readlink /proc/1/exe) == /usr/bin/rynit ]]

for unit in default explicit background; do
    rynctl show "$unit.service" | grep -q '^LoadState=loaded$'
    rynctl cat "$unit.service" > "/run/rynit-dinit-$unit.native"
done
grep -Fx 'RestartSec=200ms' /run/rynit-dinit-default.native
grep -Fx 'RestartSec=375ms' /run/rynit-dinit-explicit.native
grep -Fx 'Type=forking' /run/rynit-dinit-background.native
grep -Fx 'PIDFile=/run/rynit-dinit-migration-background.pid' /run/rynit-dinit-background.native
grep -Fx 'Type=oneshot' /etc/rynit/system/environment.service
grep -Fx 'WorkingDirectory=/etc/rynit-dinit-env' /etc/rynit/system/environment.service
grep -Fx 'User=root' /etc/rynit/system/environment.service
grep -Fx 'EnvironmentFile=/etc/rynit-dinit-env/daemon.env' /etc/rynit/system/environment.service

verify_restart_delay() {
    local unit=$1 log=$2 configured_ns=$3 lower_ns=$4 upper_ns=$5 restarts=0
    local -a starts=()
    rynctl start "$unit.service"
    for _ in {1..200}; do
        restarts=$(rynctl show "$unit.service" | sed -n 's/^NRestarts=//p')
        if [[ $restarts =~ ^[0-9]+$ ]] && (( restarts >= 1 )) \
            && [[ -f $log ]] && (( $(wc -l < "$log") >= 2 )); then
            break
        fi
        sleep 0.02
    done
    [[ $restarts =~ ^[0-9]+$ ]] && (( restarts >= 1 ))
    if [[ ! -f $log ]] || (( $(wc -l < "$log") < 2 )); then
        echo "migration restart evidence incomplete: unit=$unit restarts=$restarts"
        rynctl status "$unit.service" || true
        rynctl show "$unit.service" || true
        rynlog -u "$unit.service" || true
        ls -l /usr/bin/date /usr/lib/rynit/guest-dinit-migration-fail-* "$log" 2>&1 || true
        return 1
    fi
    rynctl stop "$unit.service"
    mapfile -t starts < "$log"
    local delta=$(( starts[1] - starts[0] ))
    (( delta >= lower_ns && delta <= upper_ns ))
    printf 'RYNIT_DINIT_MIGRATE_RESTART unit=%s configured_delay_ns=%s observed_delay_ns=%s\n' \
        "$unit" "$configured_ns" "$delta"
}

verify_restart_delay default /run/rynit-dinit-default-starts 200000000 150000000 1500000000
verify_restart_delay explicit /run/rynit-dinit-explicit-starts 375000000 300000000 2000000000
rynctl start environment.service
grep -Fx 'preserved:/etc/rynit-dinit-env' /run/rynit-dinit-migration-environment.log
echo RYNIT_DINIT_MIGRATE_TEST_COMPLETE
rynctl poweroff
