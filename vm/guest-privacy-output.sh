#!/usr/bin/bash
set -Eeuo pipefail
trap 'echo RYNIT_PRIVACY_OUTPUT_FAILED line=$LINENO >/dev/ttyS0' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]

await_active() {
    timeout 10 bash -c 'until rynctl --quiet is-active "$1"; do sleep .05; done' _ "$1"
}

await_active privacy-output.target

plain_unit=$(rynctl cat privacy-secret.service)
[[ $plain_unit == *'RYNIT_PRIVACY_TEST_TOKEN=fixture-secret-value'* ]]
redacted_unit=$(rynctl cat --redact privacy-secret.service)
[[ $redacted_unit == *'RYNIT_PRIVACY_TEST_TOKEN=[REDACTED]'* ]]
[[ $redacted_unit != *'fixture-secret-value'* ]]
properties=$(rynctl show privacy-secret.service)
[[ $properties != *'fixture-secret-value'* ]]

main_pid() { rynctl show "$1" | sed -n 's/^MainPID=//p'; }
count_pipes() {
    local fd name count=0
    for fd in /proc/1/fd/*; do
        name=$(readlink "$fd" 2>/dev/null) || continue
        if [[ $name == pipe:* ]]; then
            count=$((count + 1))
        fi
    done
    printf '%d\n' "$count"
}

before=$(count_pipes)
rynctl start privacy-discard.service
[[ $(count_pipes) == "$before" ]]
rynctl start privacy-capture.service
[[ $(count_pipes) == "$((before + 2))" ]]
discard_pid=$(main_pid privacy-discard.service)
capture_pid=$(main_pid privacy-capture.service)
[[ $discard_pid -gt 1 && $capture_pid -gt 1 ]]
for fd in 1 2; do
    [[ $(readlink "/proc/$discard_pid/fd/$fd") == /dev/null ]]
    [[ $(readlink "/proc/$capture_pid/fd/$fd") == pipe:* ]]
done

timeout 10 bash -c 'until rynlog -b -u privacy-capture.service | grep -q "capture-stderr"; do sleep .05; done'
[[ -z $(rynlog -b -u privacy-discard.service) ]]
[[ ! -d /var/lib/rynit/log ]]
rynalyze time >/dev/null
rynalyze critical-chain >/dev/null
/usr/lib/rynit/compat/systemctl is-active privacy-discard.service >/dev/null
runuser -u nobody -- env XDG_STATE_HOME=/run/rynit-privacy-nobody rynctl gaming status >/dev/null
rynctl migrate --help >/dev/null

rynctl daemon-reexec
[[ $(main_pid privacy-discard.service) == "$discard_pid" ]]
[[ $(main_pid privacy-capture.service) == "$capture_pid" ]]
[[ $(count_pipes) == "$((before + 2))" ]]
[[ -z $(rynlog -b -u privacy-discard.service) ]]

if logger_start=$(rynctl start privacy-logger.service 2>&1); then
    :
else
    logger_status=$?
    logger_detail=$(rynctl status --json privacy-logger.service 2>&1 || :)
    logger_log=$(rynlog -b -u privacy-logger.service 2>&1 || :)
    printf 'RYNIT_PRIVACY_LOGGER_START_FAILED status=%d output=%s status_json=%s recent_logs=%s\n' \
        "$logger_status" "$logger_start" "$logger_detail" "$logger_log" >/dev/ttyS0
    exit "$logger_status"
fi
timeout 10 bash -c 'until [[ -n $(find /var/lib/rynit/log -name "*.open" -print -quit) ]]; do sleep .05; done'
rynctl stop privacy-logger.service
grep -F 'capture-stderr' /var/lib/rynit/log/*.rlog >/dev/null
if grep -F 'discard-stderr' /var/lib/rynit/log/*.rlog; then
    exit 1
fi
trace=/sys/kernel/tracing
echo 0 > "$trace/tracing_on"
if grep -E 'sys_socket\(|sys_enter_socket:' "$trace/trace"; then
    exit 1
fi
echo 'RYNIT_PRIVACY_OUTPUT_COMPLETE discard_pipes=0 capture_pipes=2 cat_redaction=passed reexec=passed archive=passed inet_sockets=0' >/dev/ttyS0
rynctl poweroff
