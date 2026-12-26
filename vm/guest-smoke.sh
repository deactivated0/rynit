#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_SMOKE_FAILED line=$LINENO' ERR
[[ $(cat /sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]
for spec in devtmpfs:/dev proc:/proc sysfs:/sys tmpfs:/run devpts:/dev/pts tmpfs:/dev/shm cgroup2:/sys/fs/cgroup; do
    findmnt --noheadings --mountpoint "${spec#*:}" --types "${spec%%:*}" >/dev/null
done
echo RYNIT_EARLY_MOUNTS_VERIFIED
rynctl is-active --quiet default.target
[[ $(</proc/sys/kernel/hostname) == rynit-lab ]]
rynctl --help | grep -q 'reload-or-restart'
rynctl --help | grep -q 'Optional helper commands (when installed): migrate, gaming'
rynlog --help | grep -q -- '--vacuum-size'
rynalyze --help | grep -q 'critical-chain'
[[ $(rynctl is-system-running) == running ]]
rynctl status --json | grep -q '"system_state":"running"'
rynctl status default.target --json | grep -q '"ActiveState":"active"'
if grep -qw 'rynit.learn=1' /proc/cmdline; then
    training=$(rynalyze learn)
    if [[ $training =~ ^Recorded\ [0-9]+\ startup\ durations\ for\ smoke.target\ \( || $training == 'Startup samples from this boot are already recorded' ]]; then
        printf 'RYNIT_ANALYZER_LEARN_COMPLETE %s\n' "$training"
    else
        printf 'RYNIT_ANALYZER_LEARN_UNEXPECTED %s\n' "$training" >&2
        exit 1
    fi
else
    if rynalyze learn >/run/rynalyze-learn-disabled.log 2>&1; then
        echo RYNIT_ANALYZER_LEARN_UNEXPECTED_SUCCESS >&2
        exit 1
    fi
    grep -Fx 'rynalyze: boot samples unavailable; start with learning enabled before reloading' /run/rynalyze-learn-disabled.log
    echo RYNIT_ANALYZER_LEARN_DISABLED_STATUS=1
fi
unit_json=$(rynctl list-units --all --type=target --state=active --json --no-pager)
[[ $unit_json == *'default.target'* ]]
[[ $(tr -cd '{' <<<"$unit_json" | wc -c) == $(tr -cd '}' <<<"$unit_json" | wc -c) ]]
rynctl list-units --all --full | grep -q 'default.target'
rynctl list-unit-files --type=target --no-pager | grep -q 'default.target'
rynctl list-dependencies default.target --no-pager | grep -q 'default.target'
rynctl list-dependencies --full | grep -q 'default.target'
rynctl list-timers --all --json | grep -q '^\['
rynctl list-sockets --all --json | grep -q '^\['
rynctl show default.target --json | grep -q '"Id":"default.target"'
rynctl cat default.target | grep -q '^\[Unit\]'
mkdir -p /run/rynctl-command-bin
cat > /run/rynctl-command-bin/loginctl <<'LOGINCTL'
#!/usr/bin/sh
printf '%s\n' "$*" > /run/rynctl-loginctl-request
exit 37
LOGINCTL
chmod 700 /run/rynctl-command-bin/loginctl
for sleep_command in suspend hibernate; do
    if PATH="/run/rynctl-command-bin:$PATH" rynctl "$sleep_command"; then
        echo "RYNCTL_SLEEP_EXIT_STATUS_MISSING command=$sleep_command"
        exit 1
    else
        [[ $? == 37 ]]
    fi
    [[ $(</run/rynctl-loginctl-request) == "$sleep_command" ]]
done
! rynctl --user suspend
echo RYNIT_RYNCTL_READ_COMMANDS_VERIFIED
pid1_starttime() {
    sed 's/^.*) //' /proc/1/stat | awk '{print $20}'
}
pid1_before=$(pid1_starttime)
rynctl daemon-reexec
[[ $(pid1_starttime) == "$pid1_before" ]]
rynctl is-active --quiet default.target
echo RYNIT_DAEMON_REEXEC_LIVE_STATE_PRESERVED
cat > /run/rynctl-system-editor <<'EDITOR'
#!/usr/bin/sh
printf '\n# Edited through the system-scope rynctl integration test\n' >> "$1"
EDITOR
chmod 700 /run/rynctl-system-editor
unset VISUAL
EDITOR=/run/rynctl-system-editor rynctl edit default.target
grep -qx '# Edited through the system-scope rynctl integration test' /etc/rynit/system/default.target
echo RYNIT_SYSTEM_EDIT_VERIFIED
rynctl status
echo RYNIT_TIMELINE_BEGIN
rynalyze plot
echo RYNIT_TIMELINE_END
echo RYNIT_REPORT_BEGIN
rynalyze --json time
echo RYNIT_REPORT_END
rynalyze latency
echo RYNIT_ANALYZER_LATENCY_COMPLETE
rynalyze optimize
echo RYNIT_ANALYZER_OPTIMIZE_COMPLETE
if rynalyze overhead > /run/rynalyze-overhead 2>&1; then
    if grep -Eq '^Cumulative CPU time: user [0-9]+ ms, system [0-9]+ ms, total [0-9]+ ms$' /run/rynalyze-overhead && \
        grep -Eq '^Page faults: minor [0-9]+, major [0-9]+$' /run/rynalyze-overhead; then
        echo RYNIT_ANALYZER_OVERHEAD_COMPLETE
    elif grep -Eq '^Manager PID [0-9]+$' /run/rynalyze-overhead && \
        grep -Eq '^VmRSS:[[:space:]]+[0-9]+ kB$' /run/rynalyze-overhead && \
        grep -Eq '^Pss:[[:space:]]+[0-9]+ kB$' /run/rynalyze-overhead; then
        echo RYNIT_ANALYZER_OVERHEAD_LEGACY
    else
        cat /run/rynalyze-overhead >&2
        false
    fi
elif grep -Fqx 'rynalyze: unsupported command overhead' /run/rynalyze-overhead; then
    echo RYNIT_ANALYZER_OVERHEAD_UNAVAILABLE
else
    cat /run/rynalyze-overhead >&2
    false
fi
cat > /etc/rynit/system/lab-start-pre.service <<'UNIT'
[Service]
Type=oneshot
ExecStartPre=/usr/bin/sh -c 'echo pre-1 >> /run/rynit-start-pre-order; cat /proc/self/cgroup > /run/rynit-start-pre-cgroup-1'
ExecStartPre=/usr/bin/sh -c 'echo pre-2 >> /run/rynit-start-pre-order; cat /proc/self/cgroup > /run/rynit-start-pre-cgroup-2'
ExecStart=/usr/bin/sh -c 'echo main >> /run/rynit-start-pre-order; cat /proc/self/cgroup > /run/rynit-start-pre-cgroup-main'
UNIT
cat > /etc/rynit/system/lab-start-pre-failure.service <<'UNIT'
[Service]
ExecStartPre=/usr/bin/false
ExecStart=/usr/bin/touch /run/rynit-start-pre-main-ran
UNIT
cat > /etc/rynit/system/lab-start-pre-timeout.service <<'UNIT'
[Service]
ExecStartPre=/usr/bin/sleep 5
ExecStart=/usr/bin/touch /run/rynit-start-pre-main-ran
TimeoutStartSec=100ms
UNIT
cat > /etc/rynit/system/lab-start-pre-total-timeout.service <<'UNIT'
[Service]
Type=oneshot
ExecStartPre=/usr/bin/sleep 0.10
ExecStart=/usr/bin/sleep 0.10
TimeoutStartSec=150ms
UNIT
cat > /etc/rynit/system/lab-start-pre-cancel.service <<'UNIT'
[Service]
ExecStartPre=/usr/bin/sh -c 'touch /run/rynit-start-pre-cancel-started; sleep 5'
ExecStart=/usr/bin/touch /run/rynit-start-pre-main-ran
TimeoutStopSec=1s
UNIT
rynctl daemon-reload
rynctl start lab-start-pre
[[ $(</run/rynit-start-pre-order) == $'pre-1\npre-2\nmain' ]]
for path in /run/rynit-start-pre-cgroup-{1,2,main}; do
    [[ $(<"$path") == '0::/rynit/lab-start-pre.service' ]]
done
[[ $(</run/rynit-start-pre-cgroup-1) == "$(</run/rynit-start-pre-cgroup-2)" ]]
[[ $(</run/rynit-start-pre-cgroup-1) == "$(</run/rynit-start-pre-cgroup-main)" ]]
rynctl stop lab-start-pre
! rynctl start lab-start-pre-failure
rynctl --quiet is-failed lab-start-pre-failure
[[ ! -e /run/rynit-start-pre-main-ran ]]
rynctl reset-failed lab-start-pre-failure
! rynctl start lab-start-pre-timeout
rynctl --quiet is-failed lab-start-pre-timeout
[[ ! -e /run/rynit-start-pre-main-ran ]]
rynctl reset-failed lab-start-pre-timeout
! rynctl start lab-start-pre-total-timeout
rynctl --quiet is-failed lab-start-pre-total-timeout
rynctl show lab-start-pre-total-timeout | grep -q '^Result=startup timed out$'
rynctl reset-failed lab-start-pre-total-timeout
rynctl start --no-block lab-start-pre-cancel
timeout 5 bash -c 'until [[ -e /run/rynit-start-pre-cancel-started ]]; do sleep .05; done'
rynctl stop lab-start-pre-cancel
cancel_state=$(rynctl is-active lab-start-pre-cancel || true)
echo "RYNIT_EXEC_START_PRE_CANCEL_STATE=$cancel_state"
if [[ $cancel_state != inactive ]]; then
    rynctl show lab-start-pre-cancel
    exit 1
fi
[[ ! -e /run/rynit-start-pre-main-ran ]]
rm /etc/rynit/system/lab-start-pre{,-failure,-timeout,-total-timeout,-cancel}.service
rynctl daemon-reload
echo RYNIT_EXEC_START_PRE_VERIFIED
cat > /etc/rynit/system/lab-start-post.service <<'UNIT'
[Service]
Type=simple
ExecStart=/usr/bin/sh -c 'echo main >> /run/rynit-start-post-order; exec /usr/bin/sleep 5'
ExecStartPost=/usr/bin/sh -c 'while ! grep -q main /run/rynit-start-post-order; do sleep .01; done; echo post-1 >> /run/rynit-start-post-order; cat /proc/self/cgroup > /run/rynit-start-post-cgroup-1'
ExecStartPost=/usr/bin/sh -c 'echo post-2 >> /run/rynit-start-post-order; cat /proc/self/cgroup > /run/rynit-start-post-cgroup-2'
UNIT
cat > /etc/rynit/system/lab-start-post-failure.service <<'UNIT'
[Service]
Type=simple
ExecStart=/usr/bin/sleep 5
ExecStartPost=/usr/bin/false
UNIT
cat > /etc/rynit/system/lab-start-post-timeout.service <<'UNIT'
[Service]
Type=simple
ExecStart=/usr/bin/sleep 5
ExecStartPost=/usr/bin/sleep 5
TimeoutStartSec=100ms
UNIT
cat > /etc/rynit/system/lab-start-post-cancel.service <<'UNIT'
[Service]
Type=simple
ExecStart=/usr/bin/sleep 30
ExecStartPost=/usr/bin/sh -c 'touch /run/rynit-start-post-cancel-started; exec /usr/bin/sleep 30'
TimeoutStopSec=1s
UNIT
rynctl daemon-reload
rynctl start lab-start-post
[[ $(</run/rynit-start-post-order) == $'main\npost-1\npost-2' ]]
for path in /run/rynit-start-post-cgroup-{1,2}; do
    [[ $(<"$path") == '0::/rynit/lab-start-post.service' ]]
done
rynctl stop lab-start-post
if rynctl start lab-start-post-failure; then
    echo RYNIT_EXEC_START_POST_FAILED expected-hook-failure
    exit 1
fi
rynctl show lab-start-post-failure | grep -q '^Result=ExecStartPost exited with status 1$'
rynctl reset-failed lab-start-post-failure
if rynctl start lab-start-post-timeout; then
    echo RYNIT_EXEC_START_POST_FAILED expected-hook-timeout
    exit 1
fi
rynctl show lab-start-post-timeout | grep -q '^Result=startup timed out$'
rynctl reset-failed lab-start-post-timeout
rynctl start --no-block lab-start-post-cancel
timeout 5 bash -c '
while :; do
    mapfile -t pids < <(cat /sys/fs/cgroup/rynit/lab-start-post-cancel.service/cgroup.procs 2>/dev/null || true)
    ready=1
    (( ${#pids[@]} >= 2 )) || ready=0
    for pid in "${pids[@]}"; do
        [[ -r /proc/$pid/exe && $(readlink "/proc/$pid/exe") == /usr/bin/sleep ]] || ready=0
    done
    (( ready )) && exit 0
    sleep .01
done'
if rynctl stop lab-start-post-cancel >/run/rynit-start-post-stop.log 2>&1; then
    start_post_stop_status=0
else
    start_post_stop_status=$?
fi
if (( start_post_stop_status != 0 )); then
    cat /run/rynit-start-post-stop.log
    rynctl show lab-start-post-cancel || true
    rynctl status || true
    echo "RYNIT_EXEC_START_POST_STOP_FAILED status=$start_post_stop_status"
    exit 1
fi
start_post_cancel_state=$(rynctl is-active lab-start-post-cancel || true)
if [[ $start_post_cancel_state != inactive ]]; then
    echo "RYNIT_EXEC_START_POST_STOP_STATE=$start_post_cancel_state"
    rynctl show lab-start-post-cancel || true
    rynctl status || true
    exit 1
fi
rm /etc/rynit/system/lab-start-post{,-failure,-timeout,-cancel}.service
rynctl daemon-reload
echo RYNIT_EXEC_START_POST_VERIFIED
cat > /etc/rynit/system/lab-stop-post.service <<'UNIT'
[Service]
Type=simple
ExecStart=/usr/bin/sh -c 'echo main >> /run/rynit-stop-post-order; exec /usr/bin/sleep 5'
ExecStopPost=/usr/bin/sh -c 'echo post-1 >> /run/rynit-stop-post-order; cat /proc/self/cgroup > /run/rynit-stop-post-cgroup-1'
ExecStopPost=/usr/bin/sh -c 'echo post-2 >> /run/rynit-stop-post-order; cat /proc/self/cgroup > /run/rynit-stop-post-cgroup-2'
TimeoutStopSec=2s
UNIT
cat > /etc/rynit/system/lab-stop-post-failure.service <<'UNIT'
[Service]
Type=simple
ExecStart=/usr/bin/sleep 5
ExecStopPost=/usr/bin/false
UNIT
cat > /etc/rynit/system/lab-stop-post-timeout.service <<'UNIT'
[Service]
Type=simple
ExecStart=/usr/bin/sleep 5
ExecStopPost=/usr/bin/sleep 5
TimeoutStopSec=100ms
UNIT
rynctl daemon-reload
rynctl start lab-stop-post
timeout 5 bash -c 'until grep -q "^main$" /run/rynit-stop-post-order; do sleep .02; done'
rynctl stop lab-stop-post
echo RYNIT_STOP_POST_EVENTS_BEGIN
cat /run/rynit-stop-post-order || true
echo RYNIT_STOP_POST_EVENTS_END
rynctl show lab-stop-post || true
[[ $(</run/rynit-stop-post-order) == $'main\npost-1\npost-2' ]]
[[ $(</run/rynit-stop-post-cgroup-1) == '0::/rynit/lab-stop-post.service.stop-post-0' ]]
[[ $(</run/rynit-stop-post-cgroup-2) == '0::/rynit/lab-stop-post.service.stop-post-1' ]]
rynctl start lab-stop-post-failure
if rynctl stop lab-stop-post-failure; then
    echo RYNIT_EXEC_STOP_POST_FAILED expected-hook-failure
    exit 1
fi
rynctl --quiet is-failed lab-stop-post-failure
rynctl reset-failed lab-stop-post-failure
rynctl start lab-stop-post-timeout
if rynctl stop lab-stop-post-timeout; then
    echo RYNIT_EXEC_STOP_POST_FAILED expected-hook-timeout
    exit 1
fi
rynctl show lab-stop-post-timeout | grep -q '^Result=ExecStopPost timed out$'
rm /etc/rynit/system/lab-stop-post{,-failure,-timeout}.service
rynctl daemon-reload
echo RYNIT_EXEC_STOP_POST_VERIFIED
rynctl start lab-notify
rynctl is-active --quiet lab-notify
rynctl show lab-notify | grep -q '^ControlGroup=/sys/fs/cgroup/rynit/lab-notify.service$'
rynctl show lab-notify | grep -q '^TasksCurrent=1$'
rynlog -u lab-notify | grep -q 'fixture accepted readiness'
rm -f /run/rynit-cli-reload
rynctl reload lab-notify
[[ -e /run/rynit-cli-reload ]]
rm /run/rynit-cli-reload
rynctl reload-or-restart lab-notify
[[ -e /run/rynit-cli-reload ]]
rynctl restart lab-notify
rynctl is-active --quiet lab-notify
rynctl stop lab-notify
! rynctl is-active --quiet lab-notify
rynctl start lab-watchdog-dependent
watchdog_pid=$(rynctl show lab-watchdog | sed -n 's/^MainPID=//p')
[[ $watchdog_pid =~ ^[1-9][0-9]*$ ]]
deadline=$((SECONDS + 8))
until rynctl --quiet is-failed lab-watchdog; do
    (( SECONDS < deadline ))
    sleep 0.05
done
rynctl show lab-watchdog | grep -q '^Result=watchdog timed out$'
! kill -0 "$watchdog_pid" 2>/dev/null
! rynctl --quiet is-active lab-watchdog-dependent
rynctl --quiet is-active default.target
echo RYNIT_WATCHDOG_FAILURE_VERIFIED

rynctl start lab-watchdog-recover
first_pid=$(rynctl show lab-watchdog-recover | sed -n 's/^MainPID=//p')
deadline=$((SECONDS + 8))
while :; do
    state=$(rynctl show lab-watchdog-recover)
    current_pid=$(sed -n 's/^MainPID=//p' <<< "$state")
    if [[ $state == *$'ActiveState=active\n'* && $state == *$'NRestarts=1\n'* && $current_pid != "$first_pid" && $current_pid != 0 ]]; then
        break
    fi
    (( SECONDS < deadline ))
    sleep 0.05
done
! kill -0 "$first_pid" 2>/dev/null
rynlog -u lab-watchdog-recover | grep -q 'watchdog fixture ready resumed=true'
sleep 1.2
state=$(rynctl show lab-watchdog-recover)
[[ $state == *$'ActiveState=active\n'* && $state == *$'NRestarts=1\n'* ]]
[[ $(sed -n 's/^MainPID=//p' <<< "$state") == "$current_pid" ]]
rynctl stop lab-watchdog-recover
! kill -0 "$current_pid" 2>/dev/null
echo RYNIT_WATCHDOG_RESTART_VERIFIED
rynctl start lab-task-limit
limited_pid=$(rynctl show lab-task-limit | sed -n 's/^MainPID=//p')
[[ $limited_pid =~ ^[1-9][0-9]*$ ]]
[[ $(</sys/fs/cgroup/rynit/lab-task-limit.service/pids.current) == 8 ]]
[[ $(</sys/fs/cgroup/rynit/lab-task-limit.service/pids.max) == 8 ]]
awk '$1 == "max" && $2 >= 1 {found=1} END {exit !found}' /sys/fs/cgroup/rynit/lab-task-limit.service/pids.events
rynctl --quiet is-active default.target
rynctl start lab-notify
rynctl --quiet is-active lab-notify
rynctl stop lab-notify
rynctl stop lab-task-limit
! kill -0 "$limited_pid" 2>/dev/null
[[ ! -d /sys/fs/cgroup/rynit/lab-task-limit.service ]]
echo RYNIT_TASK_LIMIT_VERIFIED
rynctl start lab-resource-limit
limited_pid=$(rynctl show lab-resource-limit | sed -n 's/^MainPID=//p')
[[ $limited_pid =~ ^[1-9][0-9]*$ ]]
awk '$1 == "Max" && $2 == "open" && $3 == "files" && $4 == 32 && $5 == 48 {found=1} END {exit !found}' "/proc/$limited_pid/limits"
awk '$1 == "Max" && $2 == "core" && $3 == "file" && $4 == "size" && $5 == 0 && $6 == 0 {found=1} END {exit !found}' "/proc/$limited_pid/limits"
awk '$1 == "Max" && $2 == "address" && $3 == "space" && $4 == 268435456 && $5 == 268435456 {found=1} END {exit !found}' "/proc/$limited_pid/limits"
awk '$1 == "Max" && $2 == "processes" && $3 == 64 && $4 == 128 {found=1} END {exit !found}' "/proc/$limited_pid/limits"
rynctl stop lab-resource-limit
! kill -0 "$limited_pid" 2>/dev/null
rynctl --quiet is-active default.target
echo RYNIT_RESOURCE_LIMIT_VERIFIED
cat > /etc/rynit/system/lab-resource-invalid.service <<'EOF'
[Service]
ExecStart=/usr/bin/true
LimitNOFILE=infinity
CPUWeight=200
EOF
cat > /etc/rynit/system/lab-missing-exec.service <<'EOF'
[Service]
Type=exec
ExecStart=/usr/lib/rynit/no-such-executable
CPUWeight=200
EOF
rynctl daemon-reload
initial_fds=$(find /proc/1/fd -mindepth 1 -maxdepth 1 | wc -l)
for _ in {1..12}; do
    for service in lab-resource-invalid lab-missing-exec; do
        ! rynctl start "$service"
        if ! rynctl --quiet is-failed "$service"; then
            echo "RYNIT_FAILURE_CLEANUP_STATE service=$service"
            rynctl show "$service" || true
            rynctl status || true
            exit 1
        fi
        [[ ! -d /sys/fs/cgroup/rynit/$service.service ]]
        rynctl reset-failed "$service"
    done
done
final_fds=$(find /proc/1/fd -mindepth 1 -maxdepth 1 | wc -l)
(( final_fds <= initial_fds + 1 ))
rynctl --quiet is-active default.target
rm /etc/rynit/system/lab-{resource-invalid,missing-exec}.service
rynctl daemon-reload
echo RYNIT_START_FAILURE_CLEANUP_VERIFIED
cat > /etc/rynit/system/lab-affinity.service <<'EOF'
[Service]
Type=notify
ExecStart=/usr/lib/rynit/lab-fixture tree-parent
CPUAffinity=0
EOF
cat > /etc/rynit/system/lab-affinity-invalid.service <<'EOF'
[Service]
ExecStart=/usr/bin/true
CPUAffinity=0,1023
EOF
cat > /etc/rynit/system/lab-affinity-pair.service <<'EOF'
[Service]
ExecStart=/usr/lib/rynit/lab-fixture idle
CPUAffinity=0-1
EOF
rynctl daemon-reload
rynctl start lab-affinity
affinity_pid=$(rynctl show lab-affinity | sed -n 's/^MainPID=//p')
[[ $affinity_pid =~ ^[1-9][0-9]*$ ]]
awk '$1 == "Cpus_allowed_list:" && $2 == "0" {found=1} END {exit !found}' "/proc/$affinity_pid/status"
affinity_child=$(</run/rynit-tree-child)
[[ $affinity_child =~ ^[1-9][0-9]*$ && $affinity_child != "$affinity_pid" ]]
awk '$1 == "Cpus_allowed_list:" && $2 == "0" {found=1} END {exit !found}' "/proc/$affinity_child/status"
rynctl stop lab-affinity
! kill -0 "$affinity_pid" 2>/dev/null
! kill -0 "$affinity_child" 2>/dev/null
rm /run/rynit-tree-child
rynctl start lab-affinity-invalid
for _ in {1..100}; do
    if rynctl --quiet is-failed lab-affinity-invalid; then
        break
    fi
    sleep 0.02
done
rynctl --quiet is-failed lab-affinity-invalid
[[ ! -d /sys/fs/cgroup/rynit/lab-affinity-invalid.service ]]
if [[ -e /sys/devices/system/cpu/cpu1/online && $(</sys/devices/system/cpu/cpu1/online) == 1 ]]; then
    rynctl start lab-affinity-pair
    affinity_pid=$(rynctl show lab-affinity-pair | sed -n 's/^MainPID=//p')
    awk '$1 == "Cpus_allowed_list:" && $2 == "0-1" {found=1} END {exit !found}' "/proc/$affinity_pid/status"
    rynctl stop lab-affinity-pair
else
    ! rynctl start lab-affinity-pair
    rynctl --quiet is-failed lab-affinity-pair
    [[ ! -d /sys/fs/cgroup/rynit/lab-affinity-pair.service ]]
fi
rynctl --quiet is-active default.target
rm /etc/rynit/system/lab-affinity{,-invalid,-pair}.service
rynctl daemon-reload
echo RYNIT_CPU_AFFINITY_VERIFIED
printf allowed > /run/rynit-group-allowed
printf denied > /run/rynit-group-denied
chown 0:23456 /run/rynit-group-allowed
chown 0:0 /run/rynit-group-denied
chmod 640 /run/rynit-group-{allowed,denied}
: > /run/rynit-group-actual
chown 65534:65534 /run/rynit-group-actual
chmod 600 /run/rynit-group-actual
if ! rynctl start lab-groups; then
    printf 'RYNIT_GROUPS_ACTUAL %s\n' "$(</run/rynit-group-actual)"
    false
fi
[[ $(</run/rynit-group-actual) == '[12345, 23456, 65534]' ]]
group_pid=$(rynctl show lab-groups | sed -n 's/^MainPID=//p')
[[ $group_pid =~ ^[1-9][0-9]*$ ]]
awk '$1 == "Uid:" && $2 == 65534 && $3 == 65534 && $4 == 65534 && $5 == 65534 {found=1} END {exit !found}' "/proc/$group_pid/status"
awk '$1 == "Gid:" && $2 == 65534 && $3 == 65534 && $4 == 65534 && $5 == 65534 {found=1} END {exit !found}' "/proc/$group_pid/status"
# lab-fixture compares getgroups(2) to the exact effective group set before
# sending READY=1; this also works on kernels whose procfs omits Groups:.
awk '$1 == "CapEff:" && $2 == "0000000000000000" {found=1} END {exit !found}' "/proc/$group_pid/status"
awk '$1 == "NoNewPrivs:" && $2 == 1 {found=1} END {exit !found}' "/proc/$group_pid/status"
rynctl stop lab-groups
! kill -0 "$group_pid" 2>/dev/null
rm /run/rynit-group-{allowed,denied}
rynctl --quiet is-active default.target
echo RYNIT_SUPPLEMENTARY_GROUPS_VERIFIED
cat > /etc/rynit/system/lab-orphan-reaper.service <<'EOF'
[Service]
Type=oneshot
ExecStart=/usr/lib/rynit/lab-fixture orphan-parent
TimeoutStartSec=5s
EOF
rm -f /run/rynit-orphan-{child,release,exited}
rynctl daemon-reload
rynctl start lab-orphan-reaper &
orphan_start_client=$!
deadline=$((SECONDS + 8))
until [[ -s /run/rynit-orphan-child ]]; do
    (( SECONDS < deadline ))
    sleep 0.02
done
orphan_pid=$(</run/rynit-orphan-child)
[[ $orphan_pid =~ ^[1-9][0-9]*$ ]]
until awk '$1 == "PPid:" && $2 == 1 {found=1} END {exit !found}' "/proc/$orphan_pid/status" 2>/dev/null; do
    (( SECONDS < deadline ))
    [[ -e /proc/$orphan_pid/status ]]
    sleep 0.02
done
touch /run/rynit-orphan-release
deadline=$((SECONDS + 8))
until [[ -f /run/rynit-orphan-exited ]]; do
    (( SECONDS < deadline ))
    sleep 0.02
done
until [[ ! -e /proc/$orphan_pid ]]; do
    (( SECONDS < deadline ))
    sleep 0.02
done
wait "$orphan_start_client"
rynctl stop lab-orphan-reaper
rm -f /etc/rynit/system/lab-orphan-reaper.service /run/rynit-orphan-{child,release,exited}
rynctl daemon-reload
rynctl --quiet is-active default.target
echo RYNIT_ORPHAN_ADOPTION_REAP_VERIFIED
mkfifo /run/rynit-memory-trigger
rynctl start lab-cgroup-resources
cg=/sys/fs/cgroup/rynit/lab-cgroup-resources.service
[[ $(<"$cg/cpu.weight") == 250 ]]
grep -Fxq 'default 300' "$cg/io.weight"
[[ $(<"$cg/memory.max") == 50331648 ]]
[[ $(<"$cg/memory.high") == 67108864 ]]
[[ $(<"$cg/memory.low") == 4194304 ]]
[[ $(<"$cg/memory.swap.max") == 0 ]]
printf x > /run/rynit-memory-trigger
deadline=$((SECONDS + 12))
until [[ -f /run/rynit-memory-oom-verified ]]; do
    (( SECONDS < deadline ))
    sleep 0.05
done
awk '$1 == "oom_kill" && $2 >= 1 {found=1} END {exit !found}' "$cg/memory.events"
rynctl --quiet is-active lab-cgroup-resources
rynctl --quiet is-active default.target
rynctl stop lab-cgroup-resources
[[ ! -d $cg ]]
rm /run/rynit-memory-trigger /run/rynit-memory-oom-verified
echo RYNIT_CGROUP_CONTROLS_VERIFIED
cat > /etc/rynit/system/lab-cgroup-reused.service <<'EOF'
[Service]
ExecStart=/usr/lib/rynit/lab-fixture idle
EOF
rynctl daemon-reload
reused=/sys/fs/cgroup/rynit/lab-cgroup-reused.service
mkdir "$reused"
echo 250 > "$reused/cpu.weight"
echo 300 > "$reused/io.weight"
echo 50331648 > "$reused/memory.max"
echo 4194304 > "$reused/memory.low"
rynctl start lab-cgroup-reused
[[ $(<"$reused/cpu.weight") == 100 ]]
grep -Fxq 'default 100' "$reused/io.weight"
[[ $(<"$reused/memory.max") == max ]]
[[ $(<"$reused/memory.low") == 0 ]]
rynctl stop lab-cgroup-reused
[[ ! -d $reused ]]
rm /etc/rynit/system/lab-cgroup-reused.service
rynctl daemon-reload
echo RYNIT_CGROUP_REUSE_VERIFIED
existing_group=/sys/fs/cgroup/rynit/lab-existing-cgroup.service
mkdir "$existing_group"
echo 64 > "$existing_group/pids.max"
echo 333 > "$existing_group/cpu.weight"
echo 67108864 > "$existing_group/memory.max"
bash -c 'echo "$BASHPID" > "$1/cgroup.procs"; exec /usr/bin/sleep 30' _ "$existing_group" &
existing_pid=$!
deadline=$((SECONDS + 5))
until [[ $(<"$existing_group/pids.current") == 1 ]]; do
    (( SECONDS < deadline ))
    sleep 0.05
done
! rynctl start lab-existing-cgroup
rynctl show lab-existing-cgroup | grep -q '^Result=spawn: previous service cgroup still populated$'
[[ $(<"$existing_group/pids.max") == 64 ]]
[[ $(<"$existing_group/cpu.weight") == 333 ]]
[[ $(<"$existing_group/memory.max") == 67108864 ]]
kill -0 "$existing_pid"
kill "$existing_pid"
wait "$existing_pid" || true
rmdir "$existing_group"
echo RYNIT_EXISTING_CGROUP_VERIFIED
tree_group=/sys/fs/cgroup/rynit/lab-detached-tree.service
tree_file=/run/rynit-tree-child
rynctl start lab-detached-tree
parent=$(rynctl show lab-detached-tree | sed -n 's/^MainPID=//p')
descendant=$(<"$tree_file")
[[ $parent =~ ^[1-9][0-9]*$ && $descendant =~ ^[1-9][0-9]*$ && $parent != "$descendant" ]]
[[ $(ps -o sid= -p "$parent" | xargs) != "$(ps -o sid= -p "$descendant" | xargs)" ]]
grep -Fxq '0::/rynit/lab-detached-tree.service' "/proc/$descendant/cgroup"
rynctl stop lab-detached-tree
! kill -0 "$parent" 2>/dev/null
! kill -0 "$descendant" 2>/dev/null
[[ ! -d $tree_group ]]
rm "$tree_file"
echo RYNIT_DETACHED_TREE_STOP_VERIFIED

rynctl start lab-detached-tree
parent=$(rynctl show lab-detached-tree | sed -n 's/^MainPID=//p')
descendant=$(<"$tree_file")
kill -KILL "$parent"
deadline=$((SECONDS + 8))
until rynctl --quiet is-failed lab-detached-tree; do
    (( SECONDS < deadline ))
    sleep 0.05
done
! kill -0 "$parent" 2>/dev/null
! kill -0 "$descendant" 2>/dev/null
[[ ! -d $tree_group ]]
rm "$tree_file"
rynctl --quiet is-active default.target
echo RYNIT_DETACHED_TREE_CRASH_VERIFIED
! rynctl start lab-dependent
rynctl --failed list-units --type=service --json | grep -q 'lab-timeout.service'
rynctl is-failed --quiet lab-timeout
rynctl show lab-timeout | grep -q '^Result=startup timed out$'
rynctl show lab-dependent | grep -q '^Result=required unit lab-timeout.service did not start$'
! rynctl start lab-crash
rynctl show lab-crash | grep -q '^NRestarts=6$'
rynctl show lab-crash | grep -q '^Result=restart budget exhausted (exit status 23)$'
rynctl reset-failed lab-crash
! rynctl is-failed --quiet lab-crash
rynctl daemon-reload
rynctl mask lab-timeout
! rynctl start lab-timeout
rynctl unmask lab-timeout
rynctl enable --now lab-notify
rynctl is-enabled --quiet lab-notify
rynctl disable --now lab-notify
! rynctl is-active --quiet lab-notify
! rynctl is-enabled --quiet lab-notify
rynctl set-default default.target
[[ $(rynctl get-default) == default.target ]]
! runuser -u nobody -- rynctl status
rynalyze verify
rynalyze security --config /usr/lib/rynit/system --config /etc/rynit/migrated --config /etc/rynit/system >/run/rynalyze-security
grep -q 'Findings describe unit configuration' /run/rynalyze-security
rynalyze graph >/run/rynalyze-graph.dot
grep -q '^digraph rynit {' /run/rynalyze-graph.dot
rynalyze blame >/run/rynalyze-blame
rynalyze critical-chain >/run/rynalyze-critical-chain
rynalyze bottlenecks >/run/rynalyze-bottlenecks
rynalyze overhead
if [[ -x /usr/lib/rynit/compat/systemctl ]]; then
    /usr/lib/rynit/compat/systemctl is-active --quiet default.target
    ! /usr/lib/rynit/compat/systemctl list-jobs
fi
if [[ -x /usr/lib/rynit/rynit-migrate ]]; then
    mkdir -p /run/dinit-fixture
    printf 'type = process\ncommand = /usr/bin/sleep 30\n' > /run/dinit-fixture/worker
    rynctl migrate dinit --source /run/dinit-fixture --output /run/converted
    rynalyze verify --config /run/converted
fi
if [[ -f /usr/lib/rynit/system/gaming-control.socket && -f /usr/lib/rynit/system/gaming-control.service ]]; then
    assert_gaming_inactive() {
        local unit status cmdline process_arg active_state
        for unit in gaming-control.socket gaming-control.service; do
            status=0
            active_state=$(rynctl --system is-active "$unit" 2>&1) || status=$?
            echo "RYNIT_GAMING_INACTIVE_PROBE unit=$unit status=$status state=${active_state//$'\n'/ }"
            [[ $status == 3 ]]
        done
        for cmdline in /proc/[0-9]*/cmdline; do
            [[ -r $cmdline ]] || continue
            process_arg=
            IFS= read -r -d '' process_arg < "$cmdline" || true
            if [[ ${process_arg##*/} == rynit-gaming ]]; then
                echo RYNIT_GAMING_INACTIVE_BROKER_PRESENT
                return 1
            fi
        done
        echo RYNIT_GAMING_INACTIVE_READY
    }
    assert_gaming_inactive
    delegate=/sys/fs/cgroup/rynit-game-lab
    echo +cpu > /sys/fs/cgroup/cgroup.subtree_control
    grep -qw memory /sys/fs/cgroup/cgroup.controllers
    echo +memory > /sys/fs/cgroup/cgroup.subtree_control
    mkdir "$delegate"
    echo +cpu > "$delegate/cgroup.subtree_control"
    echo +memory > "$delegate/cgroup.subtree_control"
    mkdir "$delegate/session"
    chown nobody "$delegate" "$delegate/cgroup.procs" "$delegate/cgroup.subtree_control"
    install -d -m700 -o nobody /run/rynit-gaming-home
    rynctl --system start gaming-control.socket
    gaming() (
        echo 0 > "$delegate/session/cgroup.procs"
        exec runuser -u nobody -- env XDG_STATE_HOME=/run/rynit-gaming-home RYNIT_GAMING_CGROUP="$delegate" rynctl gaming "$@"
    )
    gaming on
    gaming profile latency
    if result=$(gaming run -- /usr/bin/bash -ec '
        group=$(cut -d: -f3 /proc/self/cgroup)
        test "$(cat "/sys/fs/cgroup$group/cpu.weight")" = 600
        test "$(cat "/sys/fs/cgroup$group/memory.low")" -gt 0
        (sleep .1; echo detached-child-finished) &
        exit 23
    '); then
        false
    else
        result_status=$?
        printf 'RYNIT_GAMING_SMOKE_RESULT status=%s output=<%s>\n' "$result_status" "$result"
        [[ $result_status == 23 && $result == detached-child-finished ]]
    fi
    [[ -z $(find "$delegate" -mindepth 1 -type d -name 'rynit-game-*' -print -quit) ]]
    gaming off
    echo RYNIT_GAMING_SMOKE_COMPLETE
fi
echo RYNIT_SMOKE_COMPLETE
rynctl start --no-block shutdown-interrupt.target
