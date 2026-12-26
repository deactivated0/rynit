#!/usr/bin/bash
set -Eeuo pipefail

openrc_init_fail() {
    local stage=$1 pid1_exe cmdline
    pid1_exe=$(readlink /proc/1/exe 2>/dev/null || true)
    cmdline=$(</proc/cmdline)
    printf 'RYNIT_OPENRC_DESKTOP_INIT_FAILED stage=%s pid1_exe=%q cmdline=%q\n' \
        "$stage" "$pid1_exe" "$cmdline"
    if [[ -x /usr/bin/dinit-init ]]; then
        echo RYNIT_OPENRC_DESKTOP_INIT_FALLBACK=dinit
        exec /usr/bin/dinit-init
    fi
    exec /usr/bin/bash -i
}

[[ $EUID == 0 ]] || openrc_init_fail euid
[[ $(</sys/class/dmi/id/product_name) == RynitLab ]] || openrc_init_fail vm-identity
[[ $(readlink /proc/1/exe 2>/dev/null || true) == /usr/bin/bash ]] || openrc_init_fail pid1-executable
cmdline=$(</proc/cmdline)
[[ $cmdline == *'rynit.desktop-supervisor=openrc'* ]] || openrc_init_fail selector
[[ -x /usr/bin/openrc-init ]] || openrc_init_fail openrc-binary

mount_if_missing() {
    local type=$1 target=$2 options=$3
    mkdir -p "$target"
    if ! mountpoint -q "$target"; then
        mount -t "$type" -o "$options" "$type" "$target"
    fi
}

mount_if_missing tmpfs /run nosuid,nodev,mode=0755 || openrc_init_fail run-mount
mount_if_missing devpts /dev/pts nosuid,noexec,gid=5,mode=0620,ptmxmode=0666 || openrc_init_fail devpts-mount
mount_if_missing tmpfs /dev/shm nosuid,nodev,mode=1777 || openrc_init_fail shm-mount
mount_if_missing cgroup2 /sys/fs/cgroup nosuid,nodev,noexec || openrc_init_fail cgroup-mount

/usr/lib/rynit/guest-interactive-account || openrc_init_fail account-setup
echo RYNIT_OPENRC_INTERACTIVE_ACCOUNT_READY
exec /usr/bin/openrc-init default
