#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_GRAPH_TEST_FAILED setup-line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
install -m755 "$(dirname "$0")/guest-graph-test.sh" /usr/lib/rynit/guest-graph-test
mkdir -p /var/lib/rynit/graph-lab
cat > /etc/fstab <<'FSTAB'
/dev/vda1 / ext4 defaults 0 1
tmpfs /var/lib/rynit/graph-lab tmpfs nodev,nosuid,noexec,mode=0700 0 0
FSTAB
cat > /etc/rynit/system/graph-lab.target <<'UNIT'
[Unit]
Requires=graph-driver.service
UNIT
cat > /etc/rynit/system/graph-driver.service <<'UNIT'
[Unit]
Requires=default.target local-fs.service
[Service]
ExecStart=/usr/lib/rynit/guest-graph-test
Console=yes
UNIT
cat > /etc/rynit/system/graph-optional.service <<'UNIT'
[Service]
Type=oneshot
ExecStart=/usr/bin/touch /run/graph-original
UNIT
cat > /etc/rynit/system/graph-enabled.service <<'UNIT'
[Unit]
Before=graph-driver.service
[Service]
Type=oneshot
ExecStart=/usr/bin/touch /run/graph-enabled
RemainAfterExit=yes
UNIT
install -m600 /dev/null /var/lib/rynit/boot.conf
cat > /var/lib/rynit/boot.conf <<'BOOT'
rynit-boot-v1
default graph-lab.target
enable graph-enabled.service
BOOT
cat > /etc/rynit/system/graph-before-early.service <<'UNIT'
[Unit]
Before=graph-before-late.service
[Service]
Type=oneshot
ExecStart=/usr/bin/bash -c 'sleep 0.20; echo early >> /run/graph-before-events'
UNIT
cat > /etc/rynit/system/graph-before-late.service <<'UNIT'
[Service]
Type=oneshot
ExecStart=/usr/bin/bash -c 'echo late >> /run/graph-before-events'
UNIT
cat > /etc/rynit/system/graph-before.target <<'UNIT'
[Unit]
Requires=graph-before-early.service graph-before-late.service
UNIT
rynalyze compile --fstab /etc/fstab
stat -c 'RYNIT_GRAPH_CACHE_BYTES %s' /etc/rynit/graph.cache
sync
echo RYNIT_GRAPH_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
