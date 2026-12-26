#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_RELOAD_TEST_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]
events=/run/rynit-reload-events
script=/run/rynit-reloadable
reload_script=/run/rynit-exec-reload
: > "$events"
cat > "$script" <<'SERVICE'
#!/usr/bin/bash
echo start >> /run/rynit-reload-events
trap 'echo hup >> /run/rynit-reload-events' HUP
while :; do /usr/bin/sleep 0.05; done
SERVICE
chmod 700 "$script"
cat > "$reload_script" <<'RELOAD'
#!/usr/bin/bash
[[ $MAINPID =~ ^[1-9][0-9]*$ && $MAINPID == "$RYNIT_MAINPID" ]]
echo "exec-$MAINPID" >> /run/rynit-reload-events
sleep 0.3
kill -HUP "$MAINPID"
RELOAD
chmod 700 "$reload_script"
cat > /etc/rynit/system/reloadable.service <<UNIT
[Unit]
Description=ExecReload test service
[Service]
ExecStart=$script
ExecReload=$reload_script
TimeoutStopSec=2s
UNIT
rynctl daemon-reload
if rynctl reload reloadable; then
    echo RYNIT_RELOAD_TEST_FAILED inactive-reload-succeeded
    exit 1
fi
rynctl start reloadable
timeout 5 bash -c 'until [[ $(cat "$1") == start ]]; do sleep .05; done' _ "$events"
main_pid=$(rynctl show reloadable | sed -n 's/^MainPID=//p')
# A rejected transactional reload must leave the committed graph and live
# services usable. Repair the definition on disk, reload again, and activate it.
invalid_unit=/etc/rynit/system/reload-recovery.service
cat > "$invalid_unit" <<'UNIT'
[Unit]
Description=Deliberately malformed reload recovery fixture
[Service]
Type=exec
ExecStart=/usr/bin/sleep 30
UnknownRecoveryDirective=yes
UNIT
if rynctl daemon-reload >/run/rynit-reload-invalid-diagnostic 2>&1; then
    echo RYNIT_RELOAD_TEST_FAILED malformed-reload-accepted
    exit 1
fi
[[ -s /run/rynit-reload-invalid-diagnostic ]]
if ! grep -Fq 'unsupported or invalid directive [Service] UnknownRecoveryDirective' /run/rynit-reload-invalid-diagnostic; then
    cat /run/rynit-reload-invalid-diagnostic
    echo RYNIT_RELOAD_TEST_FAILED malformed-directive-diagnostic-missing
    exit 1
fi
cat /run/rynit-reload-invalid-diagnostic
echo RYNIT_RELOAD_CONFIG_DIAGNOSTIC unknown_directive=1
[[ $(rynctl is-active reloadable) == active ]]
[[ $(rynctl show reloadable | sed -n 's/^MainPID=//p') == "$main_pid" ]]
if rynctl --quiet is-active reload-recovery; then
    echo RYNIT_RELOAD_TEST_FAILED invalid-unit-entered-graph
    exit 1
fi
cat > "$invalid_unit" <<'UNIT'
[Unit]
Description=Repaired reload recovery fixture
[Service]
Type=exec
ExecStart=/usr/bin/sleep 30
UNIT
rynctl daemon-reload
rynctl start reload-recovery
[[ $(rynctl is-active reload-recovery) == active ]]
[[ $(rynctl is-active reloadable) == active ]]
[[ $(rynctl show reloadable | sed -n 's/^MainPID=//p') == "$main_pid" ]]
rynctl stop reload-recovery
echo RYNIT_RELOAD_CONFIG_RECOVERY invalid_rejected=1 prior_active=1 pid_preserved=1 repaired_reload=1 repaired_unit_active=1

rynctl reload reloadable
timeout 5 bash -c 'until grep -qx "exec-$1" "$2"; do sleep .05; done' _ "$main_pid" "$events"
timeout 5 bash -c 'until grep -qx hup "$1"; do sleep .05; done' _ "$events"
[[ $(rynctl show reloadable | sed -n 's/^MainPID=//p') == "$main_pid" ]]
rynctl reload-or-restart reloadable
timeout 5 bash -c 'until [[ $(grep -c "^exec-" "$1") == 2 ]]; do sleep .05; done' _ "$events"
[[ $(rynctl show reloadable | sed -n 's/^MainPID=//p') == "$main_pid" ]]
[[ $(rynctl is-active reloadable) == active ]]
reload_count=$(grep -c '^exec-' "$events")
rynctl --no-block reload reloadable
if rynctl --quiet reload reloadable; then
    echo RYNIT_RELOAD_TEST_FAILED overlapping-hook-accepted
    exit 1
fi
timeout 5 bash -c 'until [[ $(grep -c "^exec-" "$1") == $2 ]]; do sleep .05; done' _ "$events" "$((reload_count + 1))"
[[ $(rynctl show reloadable | sed -n 's/^MainPID=//p') == "$main_pid" ]]
echo RYNIT_RELOAD_NO_BLOCK_TEST_COMPLETE
rynctl stop reloadable
if rynctl --quiet is-active reloadable; then
    inactive_status=0
else
    inactive_status=$?
fi
echo "RYNIT_RELOAD_INACTIVE_STATUS=$inactive_status"
[[ $inactive_status == 3 ]]
rynctl reload-or-restart reloadable
timeout 5 bash -c 'until [[ $(grep -c "^start$" "$1") == 2 ]]; do sleep .05; done' _ "$events"
[[ $(rynctl is-active reloadable) == active ]]
rynctl stop reloadable
echo RYNIT_RELOAD_TEST_COMPLETE
