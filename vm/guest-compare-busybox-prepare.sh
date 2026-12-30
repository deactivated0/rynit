#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_BUSYBOX_PREPARE_FAILED line=$LINENO >/dev/ttyS0' ERR

[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(</etc/os-release) == *'ID=arch'* ]]
[[ $(blkid -s LABEL -o value /dev/vdb) == RYNIT_SEED ]]

seed=/run/rynit-seed
[[ $(findmnt -n -o SOURCE "$seed") == /dev/vdb ]]

if [[ $(pacman -Q busybox 2>/dev/null || true) != 'busybox 1.36.1-4' ]]; then
    install -d /etc/pacman.d
    printf '%s\n' 'Server = https://geo.mirror.pkgbuild.com/$repo/os/$arch' >/etc/pacman.d/mirrorlist
    interface=
    for path in /sys/class/net/*; do
        candidate=${path##*/}
        if [[ $candidate != lo ]]; then
            interface=$candidate
            break
        fi
    done
    [[ -n $interface ]]
    ip link set "$interface" up
    ip address replace 10.0.2.15/24 dev "$interface"
    ip route replace default via 10.0.2.2 dev "$interface"
    printf '%s\n' 'nameserver 10.0.2.3' 'options timeout:2 attempts:2' >/etc/resolv.conf.rynit
    mv -f /etc/resolv.conf.rynit /etc/resolv.conf
    pacman -Sy --noconfirm
    if [[ ! -s /etc/pacman.d/gnupg/pubring.kbx ]]; then
        pacman-key --init
        pacman-key --populate archlinux
    fi
    pacman -S --needed --noconfirm 'busybox=1.36.1-4'
fi
[[ $(pacman -Q busybox) == 'busybox 1.36.1-4' ]]
/usr/bin/busybox --list | grep -qx init

install -d /usr/lib/rynit/busybox /usr/local/sbin
install -d /var/lib/rynit
rm -rf /usr/lib/rynit/compare
cp -a --no-preserve=ownership "$seed/compare" /usr/lib/rynit/compare
install -m755 "$seed/compare-boot" /usr/lib/rynit/compare-boot
install -m755 "$seed/guest-compare-init.sh" /usr/lib/rynit/guest-compare-init.sh
install -m755 -t /usr/lib/rynit/busybox "$seed/compare/busybox"/{sysinit,ready,worker,getty,shutdown-watch,shutdown-final}
install -m644 "$seed/compare/busybox/inittab" /etc/inittab
if [[ -e /usr/local/sbin/init || -L /usr/local/sbin/init ]]; then
    [[ $(readlink -f /usr/local/sbin/init) == /usr/bin/busybox ]]
else
    ln -s /usr/bin/busybox /usr/local/sbin/init
fi
printf '%s\n' 'busybox 1.36.1-4' >/var/lib/rynit/benchmark-busybox-version
sync
printf '\nRYNIT_BUSYBOX_FIXTURE_PREPARED version=1.36.1-4\n' >/dev/ttyS0
exec /usr/bin/systemctl --force --force poweroff
