#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_ZRAM_TEST_FAILED setup-line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(pacman -Qqo /usr/lib/rynit/system/zram0.swap) == rynit-services ]]
install -m755 "$(dirname "$0")/guest-zram-test.sh" /usr/lib/rynit/guest-zram-test
cc -B/usr/bin -fuse-ld=bfd -O2 -Wall -Wextra -Werror \
    "$(dirname "$0")/guest-zram-pageout.c" -o /usr/lib/rynit/guest-zram-pageout
cat > /etc/rynit/system/zram-lab.target <<'UNIT'
[Unit]
Description=Verify managed ZRAM in the VM
Requires=zram-driver.service
UNIT
cat > /etc/rynit/system/zram-driver.service <<'UNIT'
[Unit]
Description=Run guest ZRAM lifecycle checks
Requires=default.target
[Service]
ExecStart=/usr/lib/rynit/guest-zram-test
Console=yes
UNIT
rynalyze verify
sync
echo RYNIT_ZRAM_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
