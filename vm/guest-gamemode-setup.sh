#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_GAMEMODE_TEST_FAILED setup-line=$LINENO' ERR

[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
interface=$(ip -o link show | awk -F': ' '$2 != "lo" { sub(/@.*/, "", $2); print $2; exit }')
[[ -n $interface ]]
ip link set dev "$interface" up
ip address replace 10.0.2.15/24 dev "$interface"
ip route replace default via 10.0.2.2 dev "$interface"
rm -f /etc/resolv.conf
printf 'nameserver 10.0.2.3\n' > /etc/resolv.conf
printf 'RYNIT_GAMEMODE_TEST_NETWORK iface=%s address=%s gateway=%s dns=%s\n' \
    "$interface" "$(ip -4 -o addr show dev "$interface" | awk '{print $4}')" \
    "$(ip route show default)" "$(< /etc/resolv.conf)"
getent ahostsv4 mirror1.artixlinux.org
pacman -S --noconfirm --needed gamemode
pacman -Q gamemode
command -v gamemoded
command -v gamemoderun
command -v dbus-run-session

cat > /etc/gamemode.ini <<'INI'
[general]
softrealtime=off
renice=0
ioprio=7
inhibit_screensaver=0
disable_splitlock=0
igpu_power_threshold=-1

[cpu]
pin_cores=no
park_cores=no

[gpu]
apply_gpu_optimisations=0
INI

getent group gamemode >/dev/null || groupadd gamemode
useradd --system --create-home --home-dir /home/rynitgame --shell /bin/bash --groups gamemode rynitgame
install -d -o rynitgame -g rynitgame -m 0700 /home/rynitgame/.local/state/rynit
install -m 0755 "$(dirname "$0")/guest-gamemode-test.sh" /usr/lib/rynit/guest-gamemode-test
install -m 0755 "$(dirname "$0")/guest-gamemode-session.sh" /usr/lib/rynit/guest-gamemode-session
install -m 0755 "$(dirname "$0")/guest-gamemode-held-probe.sh" /usr/lib/rynit/guest-gamemode-held-probe

cat > /etc/rynit/system/gamemode-lab.target <<'UNIT'
[Unit]
Description=Real GameMode D-Bus integration test
Requires=gamemode-test.service
After=default.target
UNIT

cat > /etc/rynit/system/gamemode-test.service <<'UNIT'
[Unit]
Description=Validate real GameMode D-Bus with Rynit cgroups
Requires=default.target
After=default.target
[Service]
ExecStart=/usr/lib/rynit/guest-gamemode-test
Console=yes
UNIT

rynalyze verify
sync
echo RYNIT_GAMEMODE_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
