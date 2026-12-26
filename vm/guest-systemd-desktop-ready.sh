#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_SYSTEMD_DESKTOP_READINESS_FAILED line=$LINENO >/dev/ttyS0' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
for unit in dbus.service systemd-logind.service polkit.service rynit-interactive-account.service; do
    systemctl is-active --quiet "$unit"
done
udevadm settle --timeout=30
dbus-send --system --print-reply --reply-timeout=3000 \
    --dest=org.freedesktop.login1 /org/freedesktop/login1 \
    org.freedesktop.DBus.Peer.Ping >/dev/null
[[ -x /usr/bin/labwc && -x /usr/bin/wayland-info && -x /usr/bin/qs ]]
[[ -x /usr/lib/rynit/rynit-desktop-session && -f /usr/share/rynit/user/labwc.service ]]
printf '%s\n' RYNIT_SYSTEMD_DESKTOP_SYSTEM_READY >/dev/ttyS0
