#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_ISOLATION_SETUP_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
install -m755 "$(dirname "$0")/guest-isolation-test.sh" /usr/lib/rynit/guest-isolation-test
cat > /etc/rynit/system/isolation-lab.target <<'UNIT'
[Unit]
Description=Exercise transactional target isolation
Requires=default.target isolation-old.service isolation-extra.service isolation-driver.service isolation-arrival.path
After=default.target isolation-old.service isolation-extra.service isolation-driver.service isolation-arrival.path
UNIT
cat > /etc/rynit/system/isolation-destination.target <<'UNIT'
[Unit]
Description=Isolated destination workload
Requires=isolation-new.service isolation-driver.service isolation-arrival.path
After=isolation-new.service isolation-driver.service isolation-arrival.path
UNIT
cat > /etc/rynit/system/isolation-broken.target <<'UNIT'
[Unit]
Description=Destination target used to verify isolation failure recovery
Requires=isolation-driver.service isolation-fail.service
After=isolation-driver.service isolation-fail.service
UNIT
cat > /etc/rynit/system/isolation-recovery.target <<'UNIT'
[Unit]
Description=Recovery target after failed isolation
Requires=isolation-driver.service isolation-recovery.service
After=isolation-driver.service isolation-recovery.service
UNIT
cat > /etc/rynit/system/isolation-old.service <<'UNIT'
[Service]
Type=simple
ExecStart=/usr/bin/sleep 30
UNIT
cat > /etc/rynit/system/isolation-extra.service <<'UNIT'
[Service]
Type=simple
ExecStart=/usr/bin/sleep 30
ExecStopPost=/usr/bin/bash -c 'touch /run/rynit-isolation-stop-post-started; sleep 1'
UNIT
cat > /etc/rynit/system/isolation-new.service <<'UNIT'
[Service]
Type=oneshot
ExecStart=/usr/bin/touch /run/rynit-isolation-new-ready
RemainAfterExit=yes
UNIT
cat > /etc/rynit/system/isolation-arrival.path <<'UNIT'
[Unit]
Description=Observe a path event during target isolation
[Path]
PathExistsGlob=/run/rynit-isolation-arrival-*
Unit=isolation-arrival.service
UNIT
cat > /etc/rynit/system/isolation-arrival.service <<'UNIT'
[Unit]
Description=Record path-trigger activation
[Service]
Type=oneshot
ExecStart=/usr/bin/touch /run/rynit-isolation-arrival-triggered
UNIT
cat > /etc/rynit/system/isolation-fail.service <<'UNIT'
[Unit]
Description=Deliberately fail the first isolation destination
[Service]
Type=oneshot
ExecStart=/usr/bin/false
UNIT
cat > /etc/rynit/system/isolation-recovery.service <<'UNIT'
[Unit]
Description=Mark successful recovery after failed isolation
[Service]
Type=oneshot
ExecStart=/usr/bin/touch /run/rynit-isolation-recovery-ready
UNIT
cat > /etc/rynit/system/isolation-driver.service <<'UNIT'
[Service]
Type=simple
Console=yes
ExecStart=/usr/lib/rynit/guest-isolation-test
TimeoutStartSec=20s
UNIT
rynalyze verify
sync
echo RYNIT_ISOLATION_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
