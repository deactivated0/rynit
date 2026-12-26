#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_SWAPFILE_TEST_FAILED setup-line=$LINENO' ERR
[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(pacman -Qqo /usr/lib/rynit/system/zram0.swap) == rynit-services ]]

install -m755 "$(dirname "$0")/guest-swapfile-test.sh" /usr/lib/rynit/guest-swapfile-test
cc -B/usr/bin -fuse-ld=bfd -O2 -Wall -Wextra -Werror \
    "$(dirname "$0")/guest-zram-pageout.c" -o /usr/lib/rynit/guest-swapfile-pageout

swapfile=/var/lib/rynit/reexec-swapfile
install -d -o root -g root -m755 /var/lib/rynit
(umask 077; dd if=/dev/zero of="$swapfile" bs=1M count=32 status=none)
chmod 600 "$swapfile"
mkswap -f "$swapfile"

cat > /etc/rynit/system/reexec-swapfile.swap <<'UNIT'
[Unit]
Description=Disposable swapfile for PID 1 handoff validation

[Swap]
What=/var/lib/rynit/reexec-swapfile
Priority=90
UNIT

cat > /etc/rynit/system/swapfile-lab.target <<'UNIT'
[Unit]
Description=Verify active swapfile state across PID 1 re-exec
Requires=swapfile-driver.service
UNIT

cat > /etc/rynit/system/swapfile-driver.service <<'UNIT'
[Unit]
Description=Run active swapfile re-exec checks
Requires=default.target

[Service]
ExecStart=/usr/lib/rynit/guest-swapfile-test
Console=yes
UNIT

rynalyze verify
sync
echo RYNIT_SWAPFILE_SETUP_COMPLETE
exec /usr/lib/initcpio/busybox poweroff -f
