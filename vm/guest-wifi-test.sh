#!/usr/bin/env bash
set -Eeuo pipefail
trap 'line=$LINENO; set +e; nmcli device show wlan1 2>&1; ip -6 addr show dev wlan1 2>&1; ip -6 route 2>&1; for key in all.forwarding all.disable_ipv6 wlan1.accept_ra wlan1.disable_ipv6; do printf "IPV6_SYSCTL %s=" "$key"; cat "/proc/sys/net/ipv6/conf/${key%.*}/${key#*.}" 2>/dev/null; done; rynlog -u networkmanager.service 2>&1; cat /etc/resolv.conf /run/rynit-wifi-hostapd.log /run/rynit-wifi-dnsmasq.log 2>/dev/null; kill "${dnsmasq_pid:-}" "${hostapd_pid:-}" 2>/dev/null; echo RYNIT_WIFI_TEST_FAILED line=$line' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(readlink /proc/1/exe) == /usr/bin/rynit ]]
rynctl --quiet is-active networkmanager.service
modprobe mac80211_hwsim radios=2
for attempt in {1..50}; do
    [[ -e /sys/class/net/wlan0 && -e /sys/class/net/wlan1 ]] && break
    sleep 0.1
done
[[ -e /sys/class/net/wlan0 && -e /sys/class/net/wlan1 ]]
nmcli device set wlan0 managed no
nmcli device set wlan1 managed yes
ip addr add 192.168.77.1/24 dev wlan0
ip -6 addr add fd42:77::1/64 dev wlan0
ip link set wlan0 up
cat > /run/rynit-wifi-hostapd.conf <<'CONF'
interface=wlan0
driver=nl80211
ssid=rynit-hwsim
country_code=US
hw_mode=g
channel=1
auth_algs=1
wpa=2
wpa_key_mgmt=WPA-PSK
rsn_pairwise=CCMP
wpa_passphrase=rynit-test-pass
CONF
start_hostapd() {
    /usr/bin/hostapd -dd /run/rynit-wifi-hostapd.conf >> /run/rynit-wifi-hostapd.log 2>&1 &
    hostapd_pid=$!
    for attempt in {1..50}; do
        grep -Fq 'AP-ENABLED' /run/rynit-wifi-hostapd.log && break
        kill -0 "$hostapd_pid"
        sleep 0.1
    done
    grep -Fq 'AP-ENABLED' /run/rynit-wifi-hostapd.log
}
: > /run/rynit-wifi-hostapd.log
start_hostapd
cat > /run/rynit-wifi-dnsmasq.conf <<'CONF'
interface=wlan0
bind-interfaces
dhcp-authoritative
dhcp-range=192.168.77.10,192.168.77.100,255.255.255.0,1h
dhcp-option=3,192.168.77.1
dhcp-range=fd42:77::,ra-stateless,64,12h
dhcp-option=option6:dns-server,[fd42:77::1]
dhcp-option=option:dns-server,192.168.77.1
host-record=rynit-ap.test,192.168.77.1,fd42:77::1
CONF
/usr/bin/dnsmasq --no-daemon --conf-file=/run/rynit-wifi-dnsmasq.conf > /run/rynit-wifi-dnsmasq.log 2>&1 &
dnsmasq_pid=$!
for attempt in {1..50}; do
    grep -Fq 'DHCP, IP range' /run/rynit-wifi-dnsmasq.log && break
    kill -0 "$dnsmasq_pid"
    sleep 0.1
done
grep -Fq 'DHCP, IP range' /run/rynit-wifi-dnsmasq.log
install -d -m700 /etc/NetworkManager/system-connections
cat > /etc/NetworkManager/system-connections/rynit-hwsim.nmconnection <<'CONF'
[connection]
id=rynit-hwsim
uuid=40be729f-4892-49b3-a33b-aea382b07fc3
type=wifi
interface-name=wlan1
autoconnect=true
autoconnect-priority=1000

[wifi]
mode=infrastructure
ssid=rynit-hwsim

[wifi-security]
key-mgmt=wpa-psk
psk=rynit-test-pass

[ipv4]
method=auto
may-fail=false
dns-priority=-50

[ipv6]
method=manual
address1=fd42:77::2/64
dns=fd42:77::1;
may-fail=true
dns-priority=-50
CONF
chmod 600 /etc/NetworkManager/system-connections/rynit-hwsim.nmconnection
nmcli connection reload
nmcli --wait 30 connection up rynit-hwsim
check_wifi() {
    [[ $(nmcli -g GENERAL.STATE device show wlan1 | awk '{print $1}') == 100 ]]
    [[ $(nmcli -g GENERAL.CONNECTION device show wlan1) == rynit-hwsim ]]
    ip -4 addr show dev wlan1 | grep -F 'inet 192.168.77.'
    ip -4 route show default dev wlan1 | grep -F 'default via 192.168.77.1'
    ip -6 addr show dev wlan1 scope global | grep -Fi 'inet6 fd42:77:'
    ip -6 route show fd42:77::/64 dev wlan1 | grep -F 'fd42:77::/64'
    getent ahostsv4 rynit-ap.test | grep -F '192.168.77.1'
    getent ahostsv6 rynit-ap.test | grep -Fi 'fd42:77::1'
    ping -n -c 1 -W 3 192.168.77.1
    ping -6 -n -c 1 -W 3 fd42:77::1
}
check_wifi
nm_pid=$(rynctl show networkmanager | sed -n 's/^MainPID=//p')
[[ $nm_pid =~ ^[1-9][0-9]*$ ]]
ip link set wlan1 down
state=
for attempt in {1..100}; do
    state=$(nmcli -g GENERAL.STATE device show wlan1 | awk '{print $1}')
    case $state in 20|30|110|120) break ;; esac
    sleep 0.1
done
link_state=$(</sys/class/net/wlan1/operstate)
echo RYNIT_WIFI_LINK_DOWN_STATE nm_state=$state link=$link_state
[[ $link_state == down ]]
echo RYNIT_WIFI_LINK_DOWN nm_state=$state
ip link set wlan1 up
for attempt in {1..200}; do
    state=$(nmcli -g GENERAL.STATE device show wlan1 | awk '{print $1}')
    connection=$(nmcli -g GENERAL.CONNECTION device show wlan1)
    [[ $state == 100 && $connection == rynit-hwsim ]] && break
    sleep 0.1
done
check_wifi
[[ $(rynctl show networkmanager | sed -n 's/^MainPID=//p') == "$nm_pid" ]]
echo RYNIT_WIFI_ASSOCIATION_RECOVERED ssid=rynit-hwsim pid=$nm_pid

# Remove the AP long enough for the station to detect beacon loss, then
# restore it and require a new association without an explicit nmcli reconnect.
connected_events=$(grep -c 'AP-STA-CONNECTED' /run/rynit-wifi-hostapd.log)
[[ $connected_events -ge 1 ]]
cp /run/rynit-wifi-hostapd.log /run/rynit-wifi-hostapd-before-loss.log
kill "$hostapd_pid"
wait "$hostapd_pid" || true
state=100
for attempt in {1..250}; do
    state=$(nmcli -g GENERAL.STATE device show wlan1 | awk '{print $1}')
    [[ $state != 100 ]] && break
    sleep 0.1
done
echo RYNIT_WIFI_AP_LOST nm_state=$state
[[ $state != 100 ]]
: > /run/rynit-wifi-hostapd.log
start_hostapd
for attempt in {1..300}; do
    state=$(nmcli -g GENERAL.STATE device show wlan1 | awk '{print $1}')
    connected_events=$(grep -c 'AP-STA-CONNECTED' /run/rynit-wifi-hostapd.log || true)
    [[ $state == 100 && $connected_events -ge 1 ]] && break
    sleep 0.1
done
[[ $state == 100 && $connected_events -ge 1 ]]
check_wifi
[[ $(rynctl show networkmanager | sed -n 's/^MainPID=//p') == "$nm_pid" ]]
echo RYNIT_WIFI_AP_REASSOCIATED ssid=rynit-hwsim pid=$nm_pid
echo RYNIT_WIFI_TEST_COMPLETE
kill "$dnsmasq_pid" "$hostapd_pid"
rm -f /etc/NetworkManager/system-connections/rynit-hwsim.nmconnection
rynctl poweroff
