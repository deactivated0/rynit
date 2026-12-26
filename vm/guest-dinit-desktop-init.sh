#!/usr/bin/bash
set -u
dinit_init_fail() {
    local stage=$1 pid1_exe cmdline init_path
    pid1_exe=$(readlink /proc/1/exe 2>/dev/null || true)
    cmdline=$(</proc/cmdline)
    init_path=$(readlink -f /sbin/init 2>/dev/null || true)
    printf 'RYNIT_DINIT_DESKTOP_INIT_FAILED stage=%s pid1_exe=%q init_path=%q cmdline=%q\n' \
        "$stage" "$pid1_exe" "$init_path" "$cmdline"
    if [[ -x /usr/bin/dinit-init ]]; then
        echo RYNIT_DINIT_DESKTOP_INIT_FALLBACK=usr-bin-dinit-init
        exec /usr/bin/dinit-init
    fi
    echo RYNIT_DINIT_DESKTOP_INIT_FALLBACK=emergency-bash
    exec /usr/bin/bash -i
}
[[ $EUID == 0 ]] || dinit_init_fail euid
[[ $(</sys/class/dmi/id/product_name) == RynitLab ]] || dinit_init_fail vm-identity
[[ $(readlink /proc/1/exe 2>/dev/null || true) == /usr/bin/bash ]] || dinit_init_fail pid1-executable
cmdline=$(</proc/cmdline)
[[ $cmdline == *'rynit.desktop-supervisor=dinit'* ]] || dinit_init_fail selector
[[ -x /usr/bin/dinit ]] || dinit_init_fail dinit-binary
[[ -x /usr/bin/dinit-init ]] || dinit_init_fail dinit-init-binary
[[ $(readlink -f /sbin/init 2>/dev/null || true) == /usr/bin/dinit-init ]] || dinit_init_fail init-link
/usr/lib/rynit/guest-interactive-account || dinit_init_fail account-setup
echo RYNIT_DINIT_INTERACTIVE_ACCOUNT_READY
exec /sbin/init
