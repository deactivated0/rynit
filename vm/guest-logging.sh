#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_LOG_TEST_FAILED line=$LINENO' ERR
[[ $(cat /sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]
log=/var/lib/rynit/log
phase=/var/lib/rynit/lab-log-test-boot
current=$(</proc/sys/kernel/random/boot_id)
rynctl is-active --quiet rynlogd
if [[ ! -e $phase ]]; then
    /usr/lib/rynit/lab-fixture syslog-receiver &
    receiver=$!
    trap 'kill "$receiver" 2>/dev/null || true' EXIT
    timeout 5 bash -c 'until [[ -S /run/rynit-lab-syslog ]]; do sleep .05; done'
    # Verify one output line arrives after starting the follower, then reap it
    # explicitly because it waits for new input even when downstream is idle.
    mkfifo /run/rynit-log-follow
    rynlog -f -u log-event >/run/rynit-log-follow &
    follower=$!
    exec 9</run/rynit-log-follow
    rynctl start log-event
    IFS= read -r -t 8 follow_line <&9
    [[ $follow_line == *rynit-follow-event ]]
    timeout 5 bash -c 'until [[ -s /run/rynit-lab-syslog-packet ]]; do sleep .05; done'
    [[ $(</run/rynit-lab-syslog-packet) == '<14>1 - - rynit - - - '$'\ufeff''log-event.service: rynit-follow-event' ]]
    kill "$follower"
    wait "$follower" || [[ $? == 143 ]]
    exec 9<&-
    rynctl start log-burst
    timeout 10 bash -c 'until grep -qh rynit-archive-burst-23 "$1"/*.{rlog,open} 2>/dev/null; do sleep .05; done' _ "$log"
    rynlog -b -u log-burst -p err --json | grep -q '"message":"rynit-archive-error"'
    rynlog -u log-burst.service --since today | grep -q rynit-archive-burst-23
    rynlog --since "1 hour ago" -u log-burst.service | grep -q rynit-archive-burst-23
    echo RYNIT_LOG_TIME_FILTERS_VERIFIED
    kill "$receiver"
    wait "$receiver" || [[ $? == 143 ]]
    trap - EXIT
    rm /run/rynit-lab-syslog
    echo RYNIT_SYSLOG_FORWARD_VERIFIED
    [[ $(find "$log" -name '*.rlog' | wc -l) -ge 2 ]]
    writer=$(rynctl show rynlogd | sed -n 's/^MainPID=//p')
    [[ $writer =~ ^[0-9]+$ && $writer -gt 1 ]]
    kill -STOP "$writer"
    for _ in {1..7}; do rynctl restart log-burst; done
    rynctl is-active --quiet logging.target
    kill -CONT "$writer"
    timeout 10 bash -c 'until grep -qh "records fell out of the supervisor ring" "$1"/*.{rlog,open} 2>/dev/null; do sleep .05; done' _ "$log"
    # Kill the worker in its active segment, then rely on its restart policy
    # to recover the checkpoint and archive the next record exactly once.
    pid=$(rynctl show rynlogd | sed -n 's/^MainPID=//p')
    [[ $pid =~ ^[0-9]+$ && $pid -gt 1 ]]
    kill -KILL "$pid"
    timeout 10 bash -c 'until rynctl is-active --quiet rynlogd && ! kill -0 "$1" 2>/dev/null; do sleep .05; done' _ "$pid"
    rynctl start log-after-crash
    timeout 10 bash -c 'until grep -qh rynit-after-writer-crash "$1"/*.{rlog,open} 2>/dev/null; do sleep .05; done' _ "$log"
    [[ $(rynlog -b -u log-after-crash | grep -c 'rynit-after-writer-crash') == 1 ]]
    # Recreate an interrupted open segment with a torn final record while no
    # writer is running, then verify startup truncates it to the valid prefix.
    rynctl stop rynlogd
    sealed=$(find "$log" -maxdepth 1 -type f -name '*.rlog' -printf '%f\n' | sort | tail -n1)
    [[ $sealed =~ ^[0-9]{20}\.rlog$ ]]
    active=${sealed%.rlog}.open
    mv "$log/$sealed" "$log/$active"
    printf '999999\t999999\t1\tinfo\tfixture.service\tRYNIT_TORN_LOG_TAIL' >> "$log/$active"
    rynctl start rynlogd
    timeout 10 bash -c 'until rynctl is-active --quiet rynlogd; do sleep .05; done'
    [[ $(rynlog -b -u log-after-crash | grep -c 'rynit-after-writer-crash') == 1 ]]
    ! grep -qh 'RYNIT_TORN_LOG_TAIL' "$log"/*.{rlog,open}
    [[ -f $log/${sealed%.rlog}.rlog ]]
    cat > /etc/rynit/system/log-after-tail-recovery.service <<'UNIT'
[Unit]
Description=Verify the log writer resumes after a torn tail

[Service]
Type=oneshot
ExecStart=/usr/bin/echo rynit-after-torn-tail-recovery
UNIT
    rynctl daemon-reload
    rynctl start log-after-tail-recovery
    timeout 10 bash -c 'until grep -qh rynit-after-torn-tail-recovery "$1"/*.{rlog,open} 2>/dev/null; do sleep .05; done' _ "$log"
    [[ $(rynlog -b | grep -c 'rynit-after-torn-tail-recovery') == 1 ]]
    echo RYNIT_LOG_TORN_TAIL_RECOVERED
    rynlog --disk-usage | grep -E '^[1-9][0-9]* bytes of archived logs$'
    # A read-only archive must fail closed without blocking management. Stop
    # the writer before changing mount flags so no open file descriptor can
    # keep writing to the original writable mount.
    rynctl stop rynlogd
    readonly_view=/run/rynit-log-readonly
    mkdir -p "$readonly_view"
    mount --bind "$log" "$readonly_view"
    mount -o remount,bind,ro "$readonly_view"
    mount --bind "$readonly_view" "$log"
    findmnt -n -o OPTIONS "$log" | tr ',' '\n' | grep -qx ro
    rynctl start rynlogd >/run/rynit-log-readonly-start 2>&1 &
    readonly_start=$!
    timeout 15 bash -c 'until rynctl --quiet is-failed rynlogd; do rynctl --quiet list-units >/dev/null; sleep .05; done'
    if wait "$readonly_start"; then
        echo RYNIT_LOG_TEST_FAILED writer-started-on-readonly-archive
        exit 1
    fi
    umount "$log"
    umount "$readonly_view"
    rmdir "$readonly_view"
    rynctl reset-failed rynlogd
    rynctl start rynlogd
    timeout 10 bash -c 'until rynctl is-active --quiet rynlogd; do sleep .05; done'
    echo RYNIT_LOG_READONLY_RECOVERY_VERIFIED

    # Exercise real ENOSPC on a bounded tmpfs so the disposable VM root is
    # unaffected. Keep the persistent archive untouched for the next boot.
    rynctl stop rynlogd
    archive_backup=/var/lib/rynit/log-before-enospc
    [[ ! -e $archive_backup ]]
    mv "$log" "$archive_backup"
    mkdir -m 0755 "$log"
    mount -t tmpfs -o size=4M,nr_inodes=64,mode=0700 tmpfs "$log"
    log_unit=/etc/rynit/system/rynlogd.service
    saved_log_unit=/run/rynlogd.service.enospc-saved
    had_log_unit=0
    if [[ -e $log_unit ]]; then
        cp -a "$log_unit" "$saved_log_unit"
        had_log_unit=1
    fi
    cat > "$log_unit" <<'UNIT'
[Unit]
Description=Persistent Rynit log archive
Requires=local-fs.service

[Service]
Type=notify
ExecStart=/usr/bin/rynlogd
Restart=no
TimeoutStartSec=20s
TasksMax=8
UNIT
    rynctl daemon-reload
    rynctl reset-failed rynlogd
    if ! rynctl start rynlogd; then
        rynctl status rynlogd || true
        rynctl show rynlogd || true
        echo RYNIT_LOG_TEST_FAILED writer-did-not-start-on-tmpfs
        exit 1
    fi
    timeout 10 bash -c 'until rynctl is-active --quiet rynlogd; do sleep .05; done'
    if dd if=/dev/zero of="$log/full" bs=4096 status=none; then
        echo RYNIT_LOG_TEST_FAILED tmpfs-did-not-reach-ENOSPC
        exit 1
    fi
    [[ $(df -k --output=avail "$log" | tail -n1 | tr -d ' ') == 0 ]]
    for _ in {1..12}; do rynctl restart log-burst; done
    failed=0
    for _ in {1..300}; do
        if rynctl --quiet is-failed rynlogd; then
            failed=1
            break
        fi
        rynctl --quiet list-units >/dev/null
        sleep .1
    done
    [[ $failed == 1 ]]
    timeout 5 rynctl list-units >/dev/null
    failure_status=$(rynctl status rynlogd || true)
    printf '%s\n' "$failure_status" | tail -n 8
    [[ $failure_status == *"Active: failed"* && $failure_status == *"Result=exit status 1"* ]]
    echo RYNIT_LOG_ENOSPC_FAILURE_VERIFIED

    # Stop the failed writer before unmounting. Restore the archive and unit
    # configuration, then prove logging resumes on the original filesystem.
    rynctl stop rynlogd || true
    umount "$log"
    rmdir "$log"
    mv "$archive_backup" "$log"
    if (( had_log_unit )); then
        mv "$saved_log_unit" "$log_unit"
    else
        rm "$log_unit"
    fi
    rynctl daemon-reload
    rynctl reset-failed rynlogd
    rynctl start rynlogd
    timeout 10 bash -c 'until rynctl is-active --quiet rynlogd; do sleep .05; done'
    cat > /etc/rynit/system/log-after-enospc-recovery.service <<'UNIT'
[Unit]
Description=Verify persistent logging after ENOSPC recovery

[Service]
Type=oneshot
ExecStart=/usr/bin/echo rynit-after-enospc-recovery
UNIT
    rynctl daemon-reload
    rynctl start log-after-enospc-recovery
    timeout 10 bash -c 'until grep -qh rynit-after-enospc-recovery "$1"/*.{rlog,open} 2>/dev/null; do sleep .05; done' _ "$log"
    [[ $(rynlog -b -u log-after-enospc-recovery | grep -c rynit-after-enospc-recovery) == 1 ]]
    echo RYNIT_LOG_ENOSPC_RECOVERY_VERIFIED

    # Fill the actual guest root filesystem in this disposable overlay. Keep
    # the filler inside /var/tmp so cleanup only needs unlink, which works at
    # ENOSPC. The host harness keeps this disposable overlay on Games2.
    root_fill=/var/tmp/rynit-root-exhaustion-fill
    [[ ! -e $root_fill ]]
    cat > /etc/rynit/system/log-root-exhaustion.service <<'UNIT'
[Unit]
Description=Emit a record while the guest root filesystem is full

[Service]
Type=oneshot
RemainAfterExit=yes
ExecStart=/usr/bin/echo rynit-root-filesystem-full
UNIT
    rynctl daemon-reload
    root_available=$(df -B1 --output=avail / | tail -n1 | tr -d ' ')
    [[ $root_available =~ ^[0-9]+$ && $root_available -gt 0 && $root_available -le $((14 * 1024 * 1024 * 1024)) ]]
    root_fill_limit=$((root_available + 2 * 1024 * 1024 * 1024))
    root_fill_size=0
    root_enospc=0
    while (( root_fill_size + 64 * 1024 * 1024 <= root_fill_limit )); do
        root_fill_next=$((root_fill_size + 64 * 1024 * 1024))
        if ! fallocate -l "$root_fill_next" "$root_fill" 2>/dev/null; then
            root_enospc=1
            break
        fi
        root_fill_size=$root_fill_next
    done
    [[ $root_enospc == 1 ]]
    [[ $(df -B1 --output=avail / | tail -n1 | tr -d ' ') == 0 ]]
    timeout 5 rynctl list-units >/dev/null
    rynctl is-active --quiet default.target
    rynctl start log-root-exhaustion
    [[ $(rynctl is-active log-root-exhaustion) == active ]]
    rynctl status >/dev/null
    rynlog -b -u log-root-exhaustion | grep -q rynit-root-filesystem-full
    rm "$root_fill"
    [[ $(df -B1 --output=avail / | tail -n1 | tr -d ' ') -gt 0 ]]
    rynctl stop rynlogd || true
    rynctl reset-failed rynlogd || true
    rynctl start rynlogd
    timeout 10 bash -c 'until rynctl is-active --quiet rynlogd; do sleep .05; done'
    cat > /etc/rynit/system/log-root-exhaustion-recovery.service <<'UNIT'
[Unit]
Description=Verify persistent logging after full-root recovery

[Service]
Type=oneshot
ExecStart=/usr/bin/echo rynit-after-root-filesystem-recovery
UNIT
    rynctl daemon-reload
    rynctl start log-root-exhaustion-recovery
    timeout 10 bash -c 'until grep -qh rynit-after-root-filesystem-recovery "$1"/*.{rlog,open} 2>/dev/null; do sleep .05; done' _ "$log"
    [[ $(rynlog -b -u log-root-exhaustion-recovery | grep -c rynit-after-root-filesystem-recovery) == 1 ]]
    rynctl stop log-root-exhaustion
    rynctl stop log-root-exhaustion-recovery
    rm /etc/rynit/system/log-root-exhaustion{,-recovery}.service
    rynctl daemon-reload
    echo RYNIT_LOG_ROOT_FILESYSTEM_RECOVERY_VERIFIED

    printf '%s\n' "$current" > "$phase"
    printf '\n%s\n' RYNIT_LOG_TEST_FIRST_COMPLETE
else
    previous=$(<"$phase")
    [[ $previous != "$current" ]]
    previous_recovery_json=$(rynlog -b -1 -u log-root-exhaustion-recovery --json || true)
    if ! grep -q "\"boot_id\":\"$previous\"" <<<"$previous_recovery_json"; then
        echo "RYNIT_LOG_PREVIOUS_BOOT_MISMATCH expected=$previous current=$current unit=log-root-exhaustion-recovery"
        printf '%s\n' "$previous_recovery_json" | head -c 4096 || true
        rynlog --disk-usage || true
        for segment in "$log"/*.rlog "$log"/*.open; do
            [[ -f $segment ]] || continue
            echo "RYNIT_LOG_SEGMENT file=${segment##*/}"
            head -n1 "$segment" || true
            grep -h 'rynit-after-root-filesystem-recovery' "$segment" || true
        done
        echo RYNIT_LOG_TEST_FAILED previous-boot-history
        exit 1
    fi
    [[ $(rynlog -b -1 -u log-root-exhaustion-recovery | grep -c 'rynit-after-root-filesystem-recovery') == 1 ]]
    [[ -z $(rynlog -b -u log-root-exhaustion-recovery) ]]
    rynlog --vacuum-size=1
    [[ -z $(find "$log" -name '*.rlog' -print -quit) ]]
    # Check historical data was purged and the running writer can append again.
    rynctl start log-after-crash
    timeout 10 bash -c 'until grep -qh rynit-after-writer-crash "$1"/*.open 2>/dev/null; do sleep .05; done' _ "$log"
    rynctl stop rynlogd
    [[ -z $(find "$log" -name '*.open' -print -quit) ]]
    printf '\n%s\n' RYNIT_LOG_TEST_SECOND_COMPLETE
fi
rynctl poweroff
