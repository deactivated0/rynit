#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_WIFI_SETUP_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
seed=$(dirname "$0")
ip link set lo up
nic=$(ip -o link show | awk -F ': ' '$2 != "lo" { print $2; exit }')
dhcpcd -4 -w -t 20 "$nic"
pacman -S --needed --noconfirm networkmanager wpa_supplicant iw hostapd dnsmasq
pacman -Q networkmanager wpa_supplicant iw hostapd dnsmasq rynit rynit-artix
for unit in networkmanager.service networkmanager-online.service artix-network.target; do
    [[ $(pacman -Qqo "/usr/lib/rynit/system/$unit") == rynit-artix ]]
done
install -m755 "$seed/guest-wifi-test.sh" /usr/lib/rynit/guest-wifi-test
cat > /etc/rynit/system/wifi-lab.target <<'UNIT'
[Unit]
Description=Verify NetworkManager Wi-Fi with mac80211_hwsim
Requires=wifi-driver.service
UNIT
cat > /etc/rynit/system/wifi-driver.service <<'UNIT'
[Unit]
Description=Exercise NetworkManager Wi-Fi using a virtual radio
Requires=default.target artix-network.target
After=default.target artix-network.target
[Service]
ExecStart=/usr/bin/bash /usr/lib/rynit/guest-wifi-test
TimeoutStartSec=90s
TimeoutStopSec=8s
Console=yes
UNIT
rynalyze verify
sync
echo RYNIT_WIFI_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
