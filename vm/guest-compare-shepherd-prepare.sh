#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_SHEPHERD_PREPARE_FAILED line=$LINENO >/dev/ttyS0' ERR

[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(</etc/os-release) == *'ID=arch'* ]]
[[ $(blkid -s LABEL -o value /dev/vdb) == RYNIT_SEED ]]
[[ $(findmnt -n -o SOURCE /run/rynit-seed) == /dev/vdb ]]

seed=/run/rynit-seed
printf '%s  %s\n' \
    e488c585c8418df6e8f476dca81b72910f337c9cd3608fb467de5260004000d6 \
    "$seed/shepherd-1.0.9.tar.gz" | sha256sum -c -
printf '%s  %s\n' \
    a06698a3a41b608d5b3d3b46561cb4607d0f228d5c6c7fa12b2e420a751a1fd3 \
    "$seed/fibers-1.1.0.tar.gz" | sha256sum -c -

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
if [[ ! -s /etc/pacman.d/gnupg/pubring.kbx ]]; then
    pacman-key --init
    pacman-key --populate archlinux
fi
pacman -Sy --noconfirm
pacman -S --needed --noconfirm base-devel guile
cc1=$(gcc -print-prog-name=cc1)
if [[ $cc1 != /* ]]; then
    cc1=/usr/bin/$cc1
fi
compiler_dir=$(dirname "$(realpath "$cc1")")
export COMPILER_PATH="$compiler_dir:/usr/bin${COMPILER_PATH:+:$COMPILER_PATH}"

build=/var/tmp/rynit-shepherd-build
mkdir -p "$build"
tar -xzf "$seed/fibers-1.1.0.tar.gz" -C "$build"
tar -xzf "$seed/shepherd-1.0.9.tar.gz" -C "$build"
(
    cd "$build/fibers-1.1.0"
    ./configure --prefix=/usr
    make -j2
    make install
)
(
    cd "$build/shepherd-1.0.9"
    ./configure --prefix=/usr --disable-nls
    make -j2
    make install
)
[[ $(/usr/bin/shepherd --version | head -n 1) == *'1.0.9'* ]]

install -d /usr/lib/rynit/shepherd /var/lib/rynit /run/shepherd
install -m755 -t /usr/lib/rynit/shepherd \
    "$seed/compare/shepherd/worker" "$seed/compare/shepherd/init.sh"
install -m644 "$seed/compare/shepherd/init.scm" /etc/shepherd.scm
install -m755 "$seed/compare/shepherd/init.sh" /usr/lib/rynit/guest-compare-shepherd-init.sh
printf '%s\n' 'GNU Shepherd 1.0.9' >/var/lib/rynit/benchmark-shepherd-version
printf '%s\n' 'Guile Fibers 1.1.0' >/var/lib/rynit/benchmark-shepherd-fibers-version
sync
printf '\nRYNIT_SHEPHERD_FIXTURE_PREPARED shepherd=1.0.9 fibers=1.1.0\n' >/dev/ttyS0
exec /usr/bin/systemctl --force --force poweroff
