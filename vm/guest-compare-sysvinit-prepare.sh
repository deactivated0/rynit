#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_SYSVINIT_PREPARE_FAILED line=$LINENO >/dev/ttyS0' ERR

[[ $EUID == 0 && $(</sys/class/dmi/id/product_name) == RynitLab ]]
[[ $(</etc/os-release) == *'ID=arch'* ]]
[[ $(blkid -s LABEL -o value /dev/vdb) == RYNIT_SEED ]]
[[ $(findmnt -n -o SOURCE /run/rynit-seed) == /dev/vdb ]]

archive=/run/rynit-seed/sysvinit-3.18.tar.xz
printf '%s  %s\n' \
    793d7427e219f1ccf122e7c55655cef5f3419adc620ec2ee0ed557e8c94b438f \
    "$archive" | sha256sum -c -

if ! command -v gcc >/dev/null || ! command -v make >/dev/null; then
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
    pacman -S --needed --noconfirm base-devel
fi
command -v gcc >/dev/null
command -v make >/dev/null
cc1=$(gcc -print-prog-name=cc1)
if [[ $cc1 != /* ]]; then
    cc1=/usr/bin/$cc1
fi
compiler_dir=$(dirname "$(realpath "$cc1")")
export COMPILER_PATH="$compiler_dir${COMPILER_PATH:+:$COMPILER_PATH}"
# Some direct-init TCG guests report GCC's installation as a relative path.
# Anchor its runtime lookup to the resolved compiler backend in that case.
if [[ $(gcc -print-file-name=crtbeginS.o) != /* ]]; then
    export GCC_EXEC_PREFIX="$(dirname "$(dirname "$compiler_dir")")/"
fi

build=/var/tmp/rynit-sysvinit-3.18
source=$build/sysvinit-3.18
mkdir -p "$build"
tar -xJf "$archive" -C "$build"
make -B -C "$source/src" VERSION=3.18 CC='gcc -B/usr/bin/' -j2 init shutdown halt
[[ -x $source/src/init && -x $source/src/shutdown && -x $source/src/halt ]]

install -d /usr/lib/rynit/sysvinit /var/lib/rynit
rm -rf /usr/lib/rynit/compare
cp -a --no-preserve=ownership /run/rynit-seed/compare /usr/lib/rynit/compare
install -m755 /run/rynit-seed/compare-boot /usr/lib/rynit/compare-boot
install -m755 /run/rynit-seed/guest-compare-init.sh /usr/lib/rynit/guest-compare-init.sh
install -m755 "$source/src/init" /usr/lib/rynit/sysvinit/init
install -m755 "$source/src/shutdown" /usr/lib/rynit/sysvinit/shutdown
install -m755 "$source/src/halt" /usr/lib/rynit/sysvinit/halt
install -m755 -t /usr/lib/rynit/sysvinit /run/rynit-seed/compare/sysvinit/{sysinit,worker,ready,getty,shutdown-watch,shutdown-final}
install -m644 /run/rynit-seed/compare/sysvinit/inittab /etc/inittab
printf '%s\n' 'sysvinit 3.18' >/var/lib/rynit/benchmark-sysvinit-version
sync
printf '\nRYNIT_SYSVINIT_FIXTURE_PREPARED version=3.18\n' >/dev/ttyS0
exec /usr/bin/systemctl --force --force poweroff
