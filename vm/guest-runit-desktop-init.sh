#!/usr/bin/bash
set -u

runit_init_fail() {
    local stage=$1 pid1_exe cmdline
    pid1_exe=$(readlink /proc/1/exe 2>/dev/null || true)
    cmdline=$(</proc/cmdline)
    printf 'RYNIT_RUNIT_DESKTOP_INIT_FAILED stage=%s pid1_exe=%q cmdline=%q\n' \
        "$stage" "$pid1_exe" "$cmdline"
    if [[ -x /usr/bin/dinit-init ]]; then
        echo RYNIT_RUNIT_DESKTOP_INIT_FALLBACK=dinit
        exec /usr/bin/dinit-init
    fi
    exec /usr/bin/bash -i
}

[[ $EUID == 0 ]] || runit_init_fail euid
[[ $(</sys/class/dmi/id/product_name) == RynitLab ]] || runit_init_fail vm-identity
[[ $(readlink /proc/1/exe 2>/dev/null || true) == /usr/bin/bash ]] || runit_init_fail pid1-executable
cmdline=$(</proc/cmdline)
[[ $cmdline == *'rynit.desktop-supervisor=runit'* ]] || runit_init_fail selector
[[ -x /usr/bin/runit-init && -x /usr/bin/runit ]] || runit_init_fail runit-binaries
[[ -x /usr/lib/rynit/guest-interactive-account ]] || runit_init_fail account-helper

mount_if_missing() {
    local type=$1 target=$2 options=$3
    mkdir -p "$target"
    if ! mountpoint -q "$target"; then
        mount -t "$type" -o "$options" "$type" "$target" || return 1
    fi
}

mount_if_missing tmpfs /run nosuid,nodev,mode=0755 || runit_init_fail run-mount
mount_if_missing devpts /dev/pts nosuid,noexec,gid=5,mode=0620,ptmxmode=0666 || runit_init_fail devpts-mount
mount_if_missing tmpfs /dev/shm nosuid,nodev,mode=1777 || runit_init_fail shm-mount
mount_if_missing cgroup2 /sys/fs/cgroup nosuid,nodev,noexec || runit_init_fail cgroup-mount

install -d -m755 /run/runit
/usr/lib/rynit/guest-interactive-account || runit_init_fail account-setup
echo RYNIT_RUNIT_INTERACTIVE_ACCOUNT_READY
exec /usr/bin/runit-init
