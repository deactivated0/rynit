#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_SYSLOG_TEST_FAILED setup-line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
seed=$(dirname "$0")
ip link set lo up
nic=$(ip -o link show | awk -F ': ' '$2 != "lo" { print $2; exit }')
dhcpcd -4 -w -t 20 "$nic"
# Keep the installed kernel and package state fixed. The signed repositories
# must have a syslog-ng package compatible with this provisioned image.
pacman -S --needed --noconfirm syslog-ng
pacman -Q syslog-ng rynit-tools
syslog-ng --version
install -m755 "$seed/guest-syslog-test.sh" /usr/lib/rynit/guest-logging
sed -i 's/^Wants=rynlogd.service$/Requires=rynlogd.service/' /etc/rynit/system/logging-driver.service
cat > /etc/rynit/lab-syslog-ng.conf <<'CONF'
@version: 4.2
source s_rynit {
    unix-dgram("/run/rynit-lab-syslog" flags(syslog-protocol) perm(0600));
};
destination d_test {
    file("/run/rynit-syslog.received" template("${FACILITY}|${LEVEL}|${PROGRAM}|${MESSAGE}\n"));
};
log { source(s_rynit); destination(d_test); };
CONF
syslog-ng --syntax-only -f /etc/rynit/lab-syslog-ng.conf
cat > /etc/rynit/system/lab-syslog.service <<'UNIT'
[Unit]
Description=Packaged syslog-ng integration receiver
[Service]
Type=exec
ExecStart=/usr/bin/syslog-ng --foreground --no-caps --cfgfile=/etc/rynit/lab-syslog-ng.conf --pidfile=/run/rynit-lab-syslog.pid --persist-file=/run/rynit-lab-syslog.persist --control=/run/rynit-lab-syslog.ctl
UNIT
cat > /etc/rynit/system/lab-syslog-message.service <<'UNIT'
[Service]
Type=oneshot
ExecStart=/usr/bin/bash -c 'cat /run/rynit-syslog.payload; cat /run/rynit-syslog.payload >&2'
UNIT
rynalyze verify
sync
echo RYNIT_SYSLOG_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
