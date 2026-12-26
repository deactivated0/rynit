#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_NETWORK_TEST_FAILED line=$LINENO' ERR
[[ $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]
nic=$(ip -o link show | awk -F ': ' '$2 != "lo" { print $2; exit }')
[[ $(basename "$(readlink -f "/sys/class/net/$nic/device/driver")") == virtio_net ]]

check_network() {
    rynctl --quiet is-active artix-network.target
    rynctl --quiet is-active networkmanager-online
    [[ $(nmcli -g GENERAL.CONNECTION device show "$nic") == rynit-lab-virtio ]]
    local gateway
    gateway=$(nmcli -g IP4.GATEWAY device show "$nic")
    [[ $gateway =~ ^[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+$ ]]
    ip -4 addr show dev "$nic" scope global | grep -F 'inet '
    ip -4 route show default dev "$nic" | grep -F "default via $gateway"
    ping -n -c 1 -W 3 "$gateway"
}

if ! rynctl start artix-network.target; then
    for unit in networkmanager.service networkmanager-online.service network-online.target artix-network.target; do
        rynctl status "$unit" || true
        rynlog -u "$unit" || true
    done
    exit 1
fi
check_network
nm_pid=$(rynctl show networkmanager | sed -n 's/^MainPID=//p')
[[ $nm_pid =~ ^[1-9][0-9]*$ && $(readlink "/proc/$nm_pid/exe") == /usr/bin/NetworkManager ]]
rynctl stop networkmanager
! kill -0 "$nm_pid" 2>/dev/null
! rynctl --quiet is-active artix-network.target
rynctl start artix-network.target
check_network
next_pid=$(rynctl show networkmanager | sed -n 's/^MainPID=//p')
[[ $next_pid =~ ^[1-9][0-9]*$ && $next_pid != "$nm_pid" ]]

# A live link transition must not require restarting PID 1 or NetworkManager.
ip link set dev "$nic" down
state=
for attempt in {1..100}; do
    state=$(nmcli -g GENERAL.STATE device show "$nic" | awk '{print $1}')
    case $state in
        20|30|110|120) break ;;
    esac
    sleep 0.1
done
[[ $state == 20 || $state == 30 || $state == 110 || $state == 120 ]]
down_state=$state
echo RYNIT_NETWORK_DISCONNECTED state=$down_state
ip link set dev "$nic" up
for attempt in {1..150}; do
    state=$(nmcli -g GENERAL.STATE device show "$nic" | awk '{print $1}')
    connection=$(nmcli -g GENERAL.CONNECTION device show "$nic")
    gateway=$(nmcli -g IP4.GATEWAY device show "$nic")
    [[ $state == 100 && $connection == rynit-lab-virtio && -n $gateway ]] && break
    sleep 0.1
done
check_network
[[ $(rynctl show networkmanager | sed -n 's/^MainPID=//p') == "$next_pid" ]]
echo RYNIT_NETWORK_LINK_RECOVERY_VERIFIED down_state=$down_state pid=$next_pid
echo RYNIT_NETWORK_TEST_COMPLETE
rynctl poweroff
