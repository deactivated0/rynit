#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_SEATD_TEST_FAILED setup-line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
seed=$(dirname "$0")
ip link set lo up
nic=$(ip -o link show | awk -F ': ' '$2 != "lo" { print $2; exit }')
dhcpcd -4 -w -t 20 "$nic"
pacman -S --needed --noconfirm seatd
pacman -Q seatd rynit-artix
[[ $(pacman -Qqo /usr/lib/rynit/system/seatd.service) == rynit-artix ]]
getent group seat
useradd --no-create-home --groups seat rynit-seat-client
useradd --no-create-home rynit-seat-denied
install -m755 "$seed/guest-seatd-test.sh" /usr/lib/rynit/guest-seatd-test
cc -B/usr/bin -fuse-ld=bfd -O2 -Wall -Wextra -Werror "$seed/guest-seatd-client.c" -lseat -o /usr/lib/rynit/guest-seatd-client
cat > /etc/rynit/system/seatd-lab.target <<'UNIT'
[Unit]
Description=Verify seatd in the VM
Requires=seatd-driver.service
UNIT
cat > /etc/rynit/system/seatd-driver.service <<'UNIT'
[Unit]
Description=Run guest seat assertions
Requires=default.target
[Service]
ExecStart=/usr/lib/rynit/guest-seatd-test
Console=yes
UNIT
rynalyze verify
sync
echo RYNIT_SEATD_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
