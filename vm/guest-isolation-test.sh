#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_ISOLATION_TEST_FAILED line=$LINENO' ERR
[[ $(rynctl is-active isolation-old) == active ]]
[[ $(rynctl is-active isolation-extra) == active ]]
rm -f /run/rynit-isolation-stop-post-started /run/rynit-isolation-arrival-triggered /run/rynit-isolation-new-ready /run/rynit-isolation-recovery-ready
rynctl isolate isolation-destination.target >/run/rynit-isolation-command.log 2>&1 &
isolate_pid=$!
deadline=$((SECONDS + 10))
until [[ -e /run/rynit-isolation-stop-post-started ]]; do
    (( SECONDS < deadline ))
    kill -0 "$isolate_pid"
    sleep 0.02
done
touch /run/rynit-isolation-arrival-during
wait "$isolate_pid"
[[ $(rynctl is-active isolation-new) == active ]]
[[ $(rynctl is-active isolation-driver) == active ]]
[[ $(rynctl is-active isolation-old || true) == inactive ]]
[[ $(rynctl is-active isolation-extra || true) == inactive ]]
[[ $(rynctl is-active default.target || true) == inactive ]]
[[ -e /run/rynit-isolation-new-ready ]]
sleep 0.1
[[ ! -e /run/rynit-isolation-arrival-triggered ]]
if rynctl isolate isolation-broken.target >/run/rynit-isolation-broken.log 2>&1; then
    echo unexpected isolation success for deliberately failing target >&2
    exit 1
fi
[[ $(rynctl is-active isolation-driver) == active ]]
[[ $(rynctl is-failed isolation-fail) == failed ]]
[[ $(rynctl is-failed isolation-broken.target) == failed ]]
system_state=$(rynctl is-system-running || true)
echo "RYNIT_ISOLATION_FAILED_DESTINATION state=$system_state"
rynctl status >/dev/null
rynctl isolate isolation-recovery.target
[[ $(rynctl is-active isolation-driver) == active ]]
[[ -e /run/rynit-isolation-recovery-ready ]]
rynctl reset-failed isolation-fail
rynctl reset-failed isolation-broken.target
system_state=$(rynctl is-system-running || true)
echo "RYNIT_ISOLATION_RECOVERED_STATE state=$system_state"
cat > /etc/rynit/system/rescue.target <<'UNIT'
[Unit]
Description=Rynit rescue mode with the command audit driver retained
Requires=local-fs.service hostname.service loopback.service rescue-getty.service isolation-driver.service
After=local-fs.service hostname.service loopback.service rescue-getty.service isolation-driver.service
UNIT
cat > /etc/rynit/system/emergency.target <<'UNIT'
[Unit]
Description=Rynit emergency mode with the command audit driver retained
Requires=local-fs.service emergency-getty.service isolation-driver.service
After=local-fs.service emergency-getty.service isolation-driver.service
UNIT
rynctl daemon-reload
rynctl rescue
[[ $(rynctl is-active rescue.target) == active ]]
echo RYNIT_RESCUE_COMMAND_COMPLETE
rynctl emergency
[[ $(rynctl is-active emergency.target) == active ]]
echo RYNIT_EMERGENCY_COMMAND_COMPLETE
echo RYNIT_ISOLATION_RECOVERY_VERIFIED
echo RYNIT_ISOLATION_TEST_COMPLETE
rynctl poweroff
