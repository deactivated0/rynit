#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_RESTART_DELAY_SETUP_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
install -m644 /run/seed/restart-delay.service /etc/rynit/system/restart-delay.service
install -m644 /run/seed/restart-delay-lab.target /etc/rynit/system/restart-delay-lab.target
install -m644 /run/seed/restart-delay-driver.service /etc/rynit/system/restart-delay-driver.service
install -m644 /run/seed/restart-delay-driver.timer /etc/rynit/system/restart-delay-driver.timer
install -m755 /run/seed/guest-restart-delay-test.sh /usr/lib/rynit/guest-restart-delay-test
sync
echo RYNIT_RESTART_DELAY_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
