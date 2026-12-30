#!/usr/bin/bash
set -Eeuo pipefail
trap 'echo RYNIT_COMPARE_TEST_FAILED bootstrap-line=$LINENO' ERR
[[ $EUID == 0 && $$ == 1 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
profile=/usr/lib/rynit/compare
runtime=/run/rynit-compare
manager=
shutdown=0
trace=0
trace_paths=0
profile_dump=0
perf_counters=0
for token in $(</proc/cmdline); do
    case "$token" in
        rynit.compare=rynit|rynit.compare=dinit|rynit.compare=s6|rynit.compare=openrc|rynit.compare=runit|rynit.compare=systemd|rynit.compare=busybox|rynit.compare=sysvinit|rynit.compare=shepherd|rynit.compare=finit) manager=${token#*=} ;;
        rynit.compare_shutdown=1) shutdown=1 ;;
        rynit.compare_trace=1) trace=1 ;;
        rynit.compare_path_trace=1) trace_paths=1 ;;
        rynit.compare_profile_dump=1) profile_dump=1 ;;
        rynit.compare_perf=1) perf_counters=1 ;;
    esac
done
[[ -n $manager ]]

ensure_mount() {
    local type=$1 target=$2 options=$3
    mkdir -p "$target"
    if ! mountpoint -q "$target"; then
        mount -t "$type" -o "$options" "$type" "$target"
    fi
}
ensure_mount tmpfs /run nosuid,nodev,mode=0755
ensure_mount devpts /dev/pts nosuid,noexec,gid=5,mode=0620,ptmxmode=0666
ensure_mount tmpfs /dev/shm nosuid,nodev,mode=1777
ensure_mount cgroup2 /sys/fs/cgroup nosuid,nodev,noexec
install -d -m700 "$runtime"
mount --bind "$profile/rynit" /etc/rynit/system
mount --bind "$profile/empty" /usr/lib/rynit/system
if [[ $manager == sysvinit ]]; then
    # SysVinit shutdown invokes /sbin/init to request its runlevel change.
    mount --bind /usr/lib/rynit/sysvinit/init /sbin/init
fi
if (( profile_dump )); then
    [[ $manager == rynit && $shutdown == 1 ]]
    [[ $(blkid -s LABEL -o value /dev/vdb) == RYNIT_PGO ]]
    install -d -m755 /run/rynit-pgo
    mount -t ext4 -o nodev,nosuid,noexec /dev/vdb /run/rynit-pgo
    export LLVM_PROFILE_FILE=/run/rynit-pgo/rynit-%p.profraw
fi
if (( shutdown )); then
    stty -F /dev/ttyS1 raw -echo clocal
    if [[ $manager == shepherd ]]; then
        export RYNIT_COMPARE_SHUTDOWN=1
    fi
    if [[ $manager == finit ]]; then
        # The request reader is needed only during shutdown comparisons. Bind
        # a temporary configuration so ordinary boots start no extra service.
        cp /etc/finit.conf "$runtime/finit-shutdown.conf"
        printf '%s\n' 'service [2] name:compare-shutdown /usr/lib/rynit/compare-boot shutdown -- Shutdown request' >> "$runtime/finit-shutdown.conf"
        mount --bind "$runtime/finit-shutdown.conf" /etc/finit.conf
    fi
fi
if (( trace )); then
    stty -F /dev/ttyS1 115200 raw -echo clocal
    mount -t tracefs tracefs /sys/kernel/tracing
    trace_dir=/sys/kernel/tracing
    if [[ $manager == rynit ]]; then
        # The trace is streamed through a serial chardev and can take longer
        # than an ordinary service start. Keep this diagnostic-only oneshot
        # deadline above the export time so tracing does not look like a boot
        # readiness failure.
        sed -i 's/^TimeoutStartSec=30s$/TimeoutStartSec=300s/' \
            /etc/rynit/system/ready.service
    fi
    echo 0 > "$trace_dir/tracing_on"
    # Trace-only runs can generate hundreds of thousands of PID 1 syscall
    # events while starting the guest workload. Reserve 64 MiB per vCPU so
    # the diagnostic can report a complete trace instead of failing on loss.
    echo 65536 > "$trace_dir/buffer_size_kb"
    echo mono > "$trace_dir/trace_clock"
    echo 1 > "$trace_dir/set_event_pid"
    echo 1 > "$trace_dir/events/raw_syscalls/sys_enter/enable"
    echo 1 > "$trace_dir/events/raw_syscalls/sys_exit/enable"
    echo > "$trace_dir/trace"
    echo 1 > "$trace_dir/tracing_on"
fi
if (( trace_paths )); then
    tracer=/usr/local/lib/rynit-compare-trace/strace
    trace_tty=/dev/ttyS2
    (( shutdown )) && trace_tty=/dev/ttyS3
    [[ -x $tracer ]] || { echo RYNIT_COMPARE_PATH_TRACE_ERROR=missing-strace; exit 1; }
    LD_LIBRARY_PATH=/usr/local/lib/rynit-compare-trace/lib "$tracer" -p 1 -qq -yy -s 256 \
        --color=never -e trace=%file,read,pread64,close -o "$trace_tty" &
    for attempt in {1..100}; do
        tracer_pid=
        while IFS=$' \t:' read -r key value; do
            if [[ $key == TracerPid ]]; then tracer_pid=$value; break; fi
        done < /proc/1/status
        [[ $tracer_pid != 0 ]] && break
        /usr/bin/sleep 0.01
    done
    [[ ${tracer_pid:-0} =~ ^[1-9][0-9]*$ ]] || { echo RYNIT_COMPARE_PATH_TRACE_ERROR=attach-failed; exit 1; }
    echo RYNIT_COMPARE_PATH_TRACE_ATTACHED pid=$tracer_pid > "$trace_tty"
fi
if (( perf_counters )); then
    [[ -x /usr/bin/perf ]] || { echo RYNIT_COMPARE_PERF_ERROR=missing-perf; exit 1; }
    rm -f "$runtime/perf.reader"
    mkfifo "$runtime/perf.stop"
    /usr/bin/perf stat --inherit -a \
        -e cycles,instructions,cache-misses,context-switches,page-faults \
        -o "$runtime/perf.stat" -- \
        /usr/bin/bash -c 'exec 3<> /run/rynit-compare/perf.stop; : > /run/rynit-compare/perf.reader; IFS= read -r _ <&3' \
        >/dev/null 2>"$runtime/perf.stderr" &
    echo $! > "$runtime/perf.pid"
fi
exec /usr/lib/rynit/compare-boot handoff "$manager"
