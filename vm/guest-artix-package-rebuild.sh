#!/usr/bin/env bash
set -Eeuo pipefail
trap 'echo RYNIT_ARTIX_PACKAGE_REBUILD_FAILED line=$LINENO' ERR
[[ $EUID == 0 && $(cat /sys/class/dmi/id/product_name) == RynitLab ]]
seed=${1:?expected mounted seed}
[[ -x /usr/lib/rynit/rynit-service-ready ]]
pkgver=$(sed -n 's/^pkgver=//p' "$seed/artix-source/PKGBUILD")
pkgrel=$(sed -n 's/^pkgrel=//p' "$seed/artix-source/PKGBUILD")
[[ $pkgver =~ ^[A-Za-z0-9._+-]+$ && $pkgrel =~ ^[1-9][0-9]*$ && $pkgrel -gt 1 ]]
target_version="$pkgver-$pkgrel"
previous_version="$pkgver-$((pkgrel - 1))"
[[ $(pacman -Q rynit-artix) == "rynit-artix $previous_version" ]]
ip link set lo up
nic=$(ip -o link show | awk -F ': ' '$2 != "lo" { print $2; exit }')
[[ -n $nic ]]
dhcpcd -4 -w -t 20 "$nic"
build=
cleanup() {
    if [[ -n ${build:-} ]]; then
        rm -rf -- "$build"
    fi
    dhcpcd -4 -x "$nic" || true
}
trap cleanup EXIT

# This path rebuilds only the Artix integration package after service files
# change. It reuses the installed helper from the immediately preceding
# package; ordinary release builds continue to compile that helper from source.
pacman -S --needed --noconfirm fakeroot desktop-file-utils
getent passwd rynbuilder >/dev/null || useradd -m rynbuilder
build=$(mktemp -d /home/rynbuilder/artix-package.XXXXXXXX)
cp -a "$seed/artix-source/." "$build/"
chown -R rynbuilder:rynbuilder "$build"
runuser -u rynbuilder -- env \
    RYNIT_LAB_REUSE_ARTIX_READY_BINARY=1 \
    bash -c 'cd -- "$1" && makepkg --nodeps --noconfirm --force --clean' _ "$build"

packages=("$build"/rynit-artix-*.pkg.tar.zst)
((${#packages[@]} == 1))
[[ $(pacman -Qp "${packages[0]}") == "rynit-artix $target_version" ]]
install -d -m700 /var/lib/rynit /var/lib/rynit/packages
install -m644 "${packages[0]}" /var/lib/rynit/packages/
pacman -U --noconfirm "${packages[0]}"
[[ $(pacman -Q rynit-artix) == "rynit-artix $target_version" ]]
[[ -x /usr/lib/rynit/rynit-service-ready ]]
[[ ! -e /usr/lib/tmpfiles.d/rynit-sddm.conf ]]
grep -Fqx 'ExecStartPre=/usr/bin/install -d -m0755 -o sddm -g sddm /run/sddm' \
    /usr/lib/rynit/system/sddm.service
rynalyze verify
printf 'RYNIT_ARTIX_PACKAGE_REBUILD_COMPLETE package=rynit-artix-%s prebuilt_helper_reused=true\n' \
    "$target_version"
