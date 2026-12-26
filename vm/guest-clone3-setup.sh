#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_CLONE3_SETUP_FAILED line=$LINENO' ERR

[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
install -m 0755 /run/rynit-clone3 /usr/bin/rynit
install -m 0755 /run/guest-clone3-verify.sh /usr/lib/rynit/guest-clone3-verify
install -m 0755 /run/clone3-primitive /usr/lib/rynit/clone3-primitive

cat > /etc/rynit/system/clone3-simple.service <<'UNIT'
[Unit]
Description=clone3 Type=simple launch probe
Requires=default.target
After=default.target
[Service]
Type=simple
ExecStart=/usr/bin/sleep 30
UNIT

cat > /etc/rynit/system/clone3-exec.service <<'UNIT'
[Unit]
Description=clone3 Type=exec launch probe
Requires=default.target
After=default.target
[Service]
Type=exec
ExecStart=/usr/bin/sleep 30
UNIT

cat > /etc/rynit/system/clone3-verify.service <<'UNIT'
[Unit]
Description=Verify clone3 service launch identities
Requires=clone3-simple.service clone3-exec.service
After=clone3-simple.service clone3-exec.service
[Service]
Type=oneshot
Console=yes
ExecStart=/usr/lib/rynit/guest-clone3-verify
UNIT

cat > /etc/rynit/system/clone3-poweroff.service <<'UNIT'
[Unit]
Description=Power off after clone3 target readiness
After=clone3-lab.target
[Service]
Type=oneshot
ExecStart=/usr/bin/rynctl --system poweroff
UNIT

cat > /etc/rynit/system/clone3-poweroff.timer <<'UNIT'
[Unit]
Description=Delay clone3 test shutdown until target readiness
[Timer]
OnActiveSec=100ms
Unit=clone3-poweroff.service
UNIT

cat > /etc/rynit/system/clone3-lab.target <<'UNIT'
[Unit]
Description=clone3 pidfd launch validation
Requires=default.target clone3-simple.service clone3-exec.service clone3-verify.service
Wants=clone3-poweroff.timer
After=default.target clone3-simple.service clone3-exec.service clone3-verify.service clone3-poweroff.timer
UNIT

/usr/bin/rynalyze verify
umount /run/seed
sync
exec /usr/bin/rynit
