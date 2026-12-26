#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_INTERACTIVE_TEST_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
desktop_supervisor=rynit
for argument in $(</proc/cmdline); do
    case $argument in
        rynit.desktop-supervisor=dinit|rynit.desktop-supervisor=openrc|rynit.desktop-supervisor=s6|rynit.desktop-supervisor=runit|rynit.desktop-supervisor=systemd)
            desktop_supervisor=${argument#*=}
            ;;
    esac
done
if [[ $desktop_supervisor == systemd ]]; then
    [[ $(readlink /proc/1/exe) == /usr/lib/systemd/systemd ]]
elif [[ $desktop_supervisor == dinit || $desktop_supervisor == openrc || $desktop_supervisor == s6 || $desktop_supervisor == runit ]]; then
    [[ $(readlink /proc/1/exe) == /usr/bin/bash ]]
else
    [[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]
fi
[[ $(blockdev --getro /dev/vdb) == 1 && $(blkid -s LABEL -o value /dev/vdb) == RYNIT_SEED ]]
seed=/run/rynit-interactive-seed
install -d -m700 "$seed"
mount -t ext4 -o ro,noload,nodev,nosuid,noexec /dev/vdb "$seed"
trap 'umount "$seed" || true' EXIT
IFS= read -r password < "$seed/login-password"
[[ $password =~ ^[0-9a-f]{32}$ ]]
if getent passwd ryninteractive >/dev/null; then
    [[ $(id -u ryninteractive) -ne 0 ]]
    [[ $(getent passwd ryninteractive | cut -d: -f6) == /home/ryninteractive ]]
    [[ -d /home/ryninteractive && ! -L /home/ryninteractive ]]
else
    useradd --create-home --shell /usr/bin/bash ryninteractive
fi
usermod --shell /usr/bin/bash ryninteractive
if [[ -f $seed/audio-probe.wav ]]; then
    usermod --append --groups audio ryninteractive
    install -o ryninteractive -g "$(id -gn ryninteractive)" -m400 \
        "$seed/audio-probe.wav" /home/ryninteractive/rynit-audio-probe.wav
fi
printf 'ryninteractive:%s\n' "$password" | chpasswd
if grep -qw 'rynit.desktop-gaming=1' /proc/cmdline; then
    [[ -x /usr/lib/rynit/rynit-gaming ]]
    rynctl --system start gaming-control.socket
    rynctl --system --quiet is-active gaming-control.socket
fi
cat > /home/ryninteractive/.bash_profile <<'PROFILE'
if [[ $- != *i* || ! -t 0 || ${XDG_RUNTIME_DIR-} != "/run/user/$EUID" || -z ${XDG_SESSION_ID-} ]] \
    || [[ $(id -un) != ryninteractive || $(tty) != /dev/ttyS0 ]] \
    || [[ $(stat -c '%u %a' "$XDG_RUNTIME_DIR") != "$EUID 700" ]] \
    || [[ $(loginctl show-session --property=Name --value "$XDG_SESSION_ID") != ryninteractive ]]; then
    echo RYNIT_INTERACTIVE_TEST_FAILED session-environment
    exit 1
fi
printf 'RYNIT_INTERACTIVE_AUTHENTICATED uid=%s session=%s\n' "$EUID" "$XDG_SESSION_ID"
PROFILE
chown ryninteractive:ryninteractive /home/ryninteractive/.bash_profile
