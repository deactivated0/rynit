#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_SDNOTIFY_SETUP_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
pacman -Q rynit rynit-compat
pacman -Qo /usr/lib/libelogind.so.0 /usr/lib/rynit/compat/rynit-sd-notify
install -m755 "$(dirname "$0")/guest-sdnotify-test.sh" /usr/lib/rynit/guest-sdnotify-test
cd /etc/rynit/system
cat > sdnotify-lab.target <<'UNIT'
[Unit]
Description=Run guest assertions for the opt-in service notification protocol
Requires=sdnotify-driver.service
UNIT
cat > sdnotify-driver.service <<'UNIT'
[Unit]
Description=Guest notification checks
Requires=default.target sdnotify-combined-unix.socket sdnotify-combined-tcp.socket sdnotify-combined-udp.socket
[Service]
Type=exec
ExecStart=/usr/lib/rynit/guest-sdnotify-test
Console=yes
UNIT
for mode in ready reject watchdog; do
    cat > "sdnotify-$mode.service" <<UNIT
[Service]
Type=notify
User=65534
Group=65534
TimeoutStartSec=1s
Environment=WATCHDOG_USEC=222 WATCHDOG_PID=1 NOTIFY_SOCKET=@stale
ExecStart=/usr/lib/rynit/compat/rynit-sd-notify -- /usr/lib/rynit/lab-fixture sd-notify $mode
UNIT
done
printf 'WatchdogSec=600ms\n' >> sdnotify-watchdog.service
cat > sdnotify-combined.service <<'UNIT'
[Service]
Type=notify
User=65534
Group=65534
TimeoutStartSec=2s
ExecStart=/usr/lib/rynit/compat/rynit-sd-notify -- /usr/lib/rynit/compat/rynit-sd-listen -- /usr/lib/rynit/lab-fixture socket-serve-systemd
UNIT
cat > sdnotify-combined-unix.socket <<'UNIT'
[Socket]
ListenStream=/run/rynit/sockets/sdnotify-combined
SocketMode=0666
Service=sdnotify-combined.service
UNIT
cat > sdnotify-combined-tcp.socket <<'UNIT'
[Socket]
ListenStream=127.0.0.1:49783
Service=sdnotify-combined.service
UNIT
cat > sdnotify-combined-udp.socket <<'UNIT'
[Socket]
ListenDatagram=127.0.0.1:49783
Service=sdnotify-combined.service
UNIT
rynalyze verify
sync
echo RYNIT_SDNOTIFY_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
