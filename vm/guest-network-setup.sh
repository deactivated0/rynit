#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_NETWORK_TEST_FAILED setup-line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
seed=$(dirname "$0")
ip link set lo up
nic=$(ip -o link show | awk -F ': ' '$2 != "lo" { print $2; exit }')
dhcpcd -4 -w -t 20 "$nic"
pacman -S --needed --noconfirm networkmanager
pacman -Q networkmanager rynit rynit-artix
for unit in networkmanager.service networkmanager-online.service network-online.target artix-network.target; do
    [[ $(pacman -Qqo "/usr/lib/rynit/system/$unit") == rynit-artix ]]
done
install -m755 "$seed/guest-network-test.sh" /usr/lib/rynit/guest-network-test
cat > /etc/rynit/system/network-lab.target <<'UNIT'
[Unit]
Description=Verify NetworkManager in the VM
Requires=network-driver.service
UNIT
cat > /etc/rynit/system/network-driver.service <<'UNIT'
[Unit]
Description=Run guest network assertions
Requires=default.target
[Service]
ExecStart=/usr/lib/rynit/guest-network-test
Console=yes
UNIT
# Make the required IPv4 DHCP behavior explicit without touching the host
# or relying on whatever autoconnect profiles were in the base image.
install -d -m700 /etc/NetworkManager/system-connections
profile=/etc/NetworkManager/system-connections/rynit-lab-virtio.nmconnection
umask 077
cat > "$profile" <<CONF
[connection]
id=rynit-lab-virtio
uuid=cc280c45-bf50-487d-a242-46ce39eda859
type=ethernet
interface-name=$nic
autoconnect=true
autoconnect-priority=999

[ethernet]

[ipv4]
method=auto
may-fail=false

[ipv6]
method=disabled
CONF
rynalyze verify
sync
echo RYNIT_NETWORK_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
