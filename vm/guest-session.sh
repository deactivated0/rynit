#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_SESSION_TEST_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]

if ! rynctl start artix-session.target; then
    for unit in artix-foundation.target dbus.service udevd.service elogind.service; do
        rynctl status "$unit" || true
        rynlog -u "$unit" || true
    done
    echo RYNIT_SESSION_TEST_FAILED startup
    exit 1
fi
rynctl --quiet is-active artix-session.target
[[ $(stat -c '%u %a' /run/rynit/notify) == '0 700' ]]
if runuser -u nobody -- test -x /run/rynit/notify; then
    echo RYNIT_SESSION_TEST_FAILED private-notification-directory
    exit 1
fi
manager_pid=$(rynctl show elogind.service | sed -n 's/^MainPID=//p')
bus_pid=$(dbus-send --system --print-reply --reply-timeout=3000 --dest=org.freedesktop.DBus \
    /org/freedesktop/DBus org.freedesktop.DBus.GetConnectionUnixProcessID \
    string:org.freedesktop.login1 | awk '$1 == "uint32" { print $2 }')
[[ $manager_pid =~ ^[1-9][0-9]*$ && $manager_pid == "$bus_pid" ]]
[[ $(readlink "/proc/$manager_pid/exe") == /usr/lib/elogind/elogind ]]
loginctl --no-legend list-seats | grep -w seat0
echo "RYNIT_SESSION_BUS_READY pid=$manager_pid"

useradd --create-home --shell /usr/bin/bash rynsession
if ! timeout 18s /usr/lib/rynit/pam-session "$(id -u rynsession)" "$(id -g rynsession)"; then
    loginctl list-sessions || true
    rynlog -u elogind.service || true
    for file in /etc/pam.d/login /etc/pam.d/system-local-login /etc/pam.d/system-login; do
        if [[ -f $file ]]; then
            printf 'PAM configuration %s\n' "$file"
            cat "$file"
        fi
    done
    echo RYNIT_SESSION_TEST_FAILED login
    exit 1
fi
echo RYNIT_SESSION_TEST_COMPLETE
rynctl poweroff
