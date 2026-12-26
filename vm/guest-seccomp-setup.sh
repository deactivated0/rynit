#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_SECCOMP_TEST_FAILED setup-line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
install -m755 "$(dirname "$0")/guest-seccomp-test.sh" /usr/lib/rynit/guest-seccomp-test
cat > /etc/rynit/system/seccomp-lab.target <<'UNIT'
[Unit]
Description=Verify seccomp service profiles in the KVM guest
Requires=seccomp-driver.service
UNIT
cat > /etc/rynit/system/seccomp-driver.service <<'UNIT'
[Unit]
Description=Check kernel syscall filtering through service exec and descendants
Requires=default.target
[Service]
ExecStart=/usr/lib/rynit/guest-seccomp-test
Console=yes
UNIT
for mode in control filtered mount-control mount-filtered; do
    unit=/etc/rynit/system/seccomp-$mode.service
    cat > "$unit" <<UNIT
[Service]
Type=oneshot
ExecStart=/usr/lib/rynit/lab-fixture seccomp $mode
LimitCORE=0
Console=yes
UNIT
    if [[ $mode != mount-* ]]; then
        printf '%s\n' 'User=65200' 'Group=65200' >> "$unit"
    fi
    if [[ $mode == *filtered ]]; then
        echo 'SeccompProfile=hardened' >> "$unit"
    fi
done
rynalyze verify
sync
echo RYNIT_SECCOMP_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
