#!/usr/bin/bash
set -u

s6_init_fail() {
    local stage=$1 pid1_exe cmdline
    pid1_exe=$(readlink /proc/1/exe 2>/dev/null || true)
    cmdline=$(</proc/cmdline)
    printf 'RYNIT_S6_DESKTOP_INIT_FAILED stage=%s pid1_exe=%q cmdline=%q\n' \
        "$stage" "$pid1_exe" "$cmdline"
    if [[ -x /usr/bin/dinit-init ]]; then
        echo RYNIT_S6_DESKTOP_INIT_FALLBACK=dinit
        exec /usr/bin/dinit-init
    fi
    echo RYNIT_S6_DESKTOP_INIT_FALLBACK=emergency-bash
    exec /usr/bin/bash -i
}

[[ $EUID == 0 ]] || s6_init_fail euid
[[ $(</sys/class/dmi/id/product_name) == RynitLab ]] || s6_init_fail vm-identity
[[ $(readlink /proc/1/exe 2>/dev/null || true) == /usr/bin/bash ]] || s6_init_fail pid1-executable
cmdline=$(</proc/cmdline)
[[ $cmdline == *'rynit.desktop-supervisor=s6'* ]] || s6_init_fail selector
init=/usr/lib/rynit/compare/s6-init/bin/init
[[ -x $init ]] || s6_init_fail s6-init-binary

mkdir -p /run
if ! mountpoint -q /run; then
    mount -t tmpfs -o nosuid,nodev,mode=0755 tmpfs /run || s6_init_fail run-mount
fi
/usr/lib/rynit/guest-interactive-account || s6_init_fail account-setup
echo RYNIT_S6_INTERACTIVE_ACCOUNT_READY
exec "$init"
