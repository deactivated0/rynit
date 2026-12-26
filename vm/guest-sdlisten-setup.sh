#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_SDLISTEN_SETUP_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
pacman -Q rynit-compat
test -x /usr/lib/rynit/compat/rynit-sd-listen
if [[ ! -f /usr/lib/libelogind.so.0 ]]; then
    ip link set lo up
    nic=$(ip -o link show | awk -F ': ' '$2 != "lo" { print $2; exit }')
    dhcpcd -4 -w -t 20 "$nic"
    pacman -S --needed --noconfirm libelogind
    dhcpcd -4 -x "$nic"
fi
pacman -Qo /usr/lib/libelogind.so.0
install -m755 "$(dirname "$0")/guest-sdlisten-test.sh" /usr/lib/rynit/guest-sdlisten-test
cd /etc/rynit/system
cat > sdlisten-lab.target <<'UNIT'
[Unit]
Description=Verify the optional socket adapter in the VM
Requires=sdlisten-driver.service
UNIT
cat > sdlisten-driver.service <<'UNIT'
[Unit]
Description=Check the libelogind socket consumer
Requires=default.target sdlisten-tcp.socket sdlisten-udp.socket sdlisten-unix.socket sdlisten-native-tcp.socket sdlisten-native-udp.socket sdlisten-native-unix.socket
[Service]
Type=exec
ExecStart=/usr/lib/rynit/guest-sdlisten-test
Console=yes
UNIT
cat > sdlisten-echo.service <<'UNIT'
[Unit]
Description=Consume activated descriptors through sd_listen_fds_with_names
[Service]
Type=notify
User=65534
Group=65534
TimeoutStartSec=3s
Environment=LISTEN_PID=1 LISTEN_FDS=222 LISTEN_FDNAMES=stale LISTEN_PIDFDID=999
ExecStart=/usr/lib/rynit/compat/rynit-sd-listen -- /usr/lib/rynit/lab-fixture socket-serve-systemd
UNIT
cat > sdlisten-tcp.socket <<'UNIT'
[Socket]
ListenStream=127.0.0.1:49781
Service=sdlisten-echo.service
UNIT
cat > sdlisten-udp.socket <<'UNIT'
[Socket]
ListenDatagram=127.0.0.1:49781
Service=sdlisten-echo.service
UNIT
cat > sdlisten-unix.socket <<'UNIT'
[Socket]
ListenStream=/run/rynit/sockets/sdlisten-echo
SocketMode=0666
Service=sdlisten-echo.service
UNIT
sed -e '/^Environment=/d' \
    -e 's@/usr/lib/rynit/compat/rynit-sd-listen -- @@' \
    -e 's/socket-serve-systemd/socket-serve-native-notify/' \
    sdlisten-echo.service > sdlisten-native.service
for transport in tcp udp unix; do
    sed -e 's/49781/49782/' \
        -e 's/sdlisten-echo/sdlisten-native/' \
        "sdlisten-$transport.socket" > "sdlisten-native-$transport.socket"
done
rynalyze verify
sync
echo RYNIT_SDLISTEN_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
